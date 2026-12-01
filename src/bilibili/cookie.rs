//! 敏感字段的序列化护栏：任何带敏感信息的结构体字段都用它，
//! 即使误用 `{:?}` 或 `serde_json::to_string` 也不会泄露明文。

use serde::Serialize;
use serde::Serializer;

use crate::error::Secret;

/// 序列化时一律输出 `"<redacted>"`。
pub fn redacted<S: Serializer>(_: &Secret, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str("<redacted>")
}

/// 已解析的 Cookie 集合。`Debug` 只输出键是否存在（`true/false`），不输出任何值。
/// 序列化时所有敏感字段都被 `redacted()` 替换成占位符。
#[derive(Clone, Default, Serialize)]
pub struct CookieJar {
    #[serde(serialize_with = "redacted")]
    pub sessdata: Secret,
    #[serde(serialize_with = "redacted")]
    pub bili_jct: Secret,
    pub dede_user_id: String,
    #[serde(serialize_with = "redacted")]
    pub buvid3: Secret,
    #[serde(serialize_with = "redacted")]
    pub buvid4: Secret,
    #[serde(serialize_with = "redacted")]
    pub dede_user_id_ckmd5: Secret,
    #[serde(serialize_with = "redacted")]
    pub refresh_token: Secret,
}

impl std::fmt::Debug for CookieJar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CookieJar")
            .field("has_sessdata", &!self.sessdata.expose().is_empty())
            .field("has_bili_jct", &!self.bili_jct.expose().is_empty())
            .field("dede_user_id", &self.dede_user_id)
            .field("has_buvid3", &!self.buvid3.expose().is_empty())
            .finish()
    }
}

impl CookieJar {
    /// 生成 `Cookie` 请求头。缺少关键字段时返回错误，不发送半套凭据。
    pub fn header_value(&self) -> Result<String, crate::error::AppError> {
        if self.sessdata.expose().is_empty() {
            return Err(crate::error::AppError::Relogin(
                "Cookie 缺少 SESSDATA".into(),
            ));
        }
        if self.dede_user_id.trim().is_empty() {
            return Err(crate::error::AppError::Relogin(
                "Cookie 缺少 DedeUserID".into(),
            ));
        }
        let mut parts = vec![
            format!("SESSDATA={}", self.sessdata.expose()),
            format!("DedeUserID={}", self.dede_user_id),
        ];
        if !self.buvid3.expose().is_empty() {
            parts.push(format!("buvid3={}", self.buvid3.expose()));
        }
        if !self.bili_jct.expose().is_empty() {
            parts.push(format!("bili_jct={}", self.bili_jct.expose()));
        }
        if !self.dede_user_id_ckmd5.expose().is_empty() {
            parts.push(format!(
                "DedeUserID__ckMd5={}",
                self.dede_user_id_ckmd5.expose()
            ));
        }
        if !self.buvid4.expose().is_empty() {
            parts.push(format!("buvid4={}", self.buvid4.expose()));
        }
        Ok(parts.join("; "))
    }

    /// CSRF 校验值：只从 Cookie 的 bili_jct 取，绝不打印。
    pub fn csrf(&self) -> Result<&str, crate::error::AppError> {
        if self.bili_jct.expose().is_empty() {
            return Err(crate::error::AppError::Relogin(
                "Cookie 缺少 bili_jct".into(),
            ));
        }
        Ok(self.bili_jct.expose())
    }

    /// 从 `Set-Cookie` / 扫码返回的 cookie_info 组装。
    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut jar = CookieJar::default();
        for (k, v) in pairs {
            let key = k.into();
            let value = v.into();
            match key.to_ascii_lowercase().as_str() {
                "sessdata" => jar.sessdata = Secret::new(value),
                "bili_jct" => jar.bili_jct = Secret::new(value),
                "dedeuserid" => jar.dede_user_id = value,
                "buvid3" => jar.buvid3 = Secret::new(value),
                "buvid4" => jar.buvid4 = Secret::new(value),
                "dedeuserid__ckmd5" => jar.dede_user_id_ckmd5 = Secret::new(value),
                "ac_time_value" => jar.refresh_token = Secret::new(value),
                _ => {}
            }
        }
        jar
    }

    /// 解析 `Cookie: a=1; b=2` 形式的字符串（用于兼容用户粘贴 Cookie）。
    pub fn parse_cookie_header(raw: &str) -> Self {
        let pairs = raw
            .split(';')
            .filter_map(|pair| pair.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()));
        Self::from_pairs(pairs)
    }
}

/// 生成未登录访问 B 站接口时使用的 buvid3（37 位十六进制 + `infoc`）。
pub fn random_buvid3() -> String {
    use rand::Rng;
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut rng = rand::thread_rng();
    let mut out = String::with_capacity(42);
    for _ in 0..37 {
        out.push(HEX[rng.gen_range(0..HEX.len())] as char);
    }
    out.push_str("infoc");
    out
}

/// 扫码/粘贴的 Cookie 若缺少 buvid3，补一个随机值，避免请求缺少浏览器指纹字段。
impl CookieJar {
    pub fn ensure_buvid3(&mut self) {
        if self.buvid3.expose().is_empty() {
            self.buvid3 = Secret::new(random_buvid3());
        }
    }
}

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jar() -> CookieJar {
        CookieJar::parse_cookie_header(
            "SESSDATA=test-sessdata-placeholder; bili_jct=test-jct-placeholder; DedeUserID=10086; buvid3=TEST-BUVID3",
        )
    }

    #[test]
    fn debug_and_json_never_contain_values() {
        let jar = jar();
        let debug = format!("{jar:?}");
        assert!(!debug.contains("test-sessdata-placeholder"));
        assert!(!debug.contains("test-jct-placeholder"));

        let json = serde_json::to_string(&jar).expect("serialize");
        assert!(!json.contains("test-sessdata-placeholder"));
        assert!(!json.contains("test-jct-placeholder"));
        assert!(json.contains("10086"));
    }

    #[test]
    fn builds_cookie_header() {
        let header = jar().header_value().expect("header");
        assert!(header.contains("DedeUserID=10086"));
        assert!(header.contains("buvid3=TEST-BUVID3"));
    }

    #[test]
    fn missing_sessdata_is_relogin_error() {
        let jar = CookieJar::parse_cookie_header("DedeUserID=1");
        assert!(jar.header_value().is_err());
        assert!(jar.csrf().is_err());
    }

    #[test]
    fn random_buvid3_shape() {
        let b = random_buvid3();
        assert_eq!(b.len(), 42);
        assert!(b.ends_with("infoc"));
    }
}
