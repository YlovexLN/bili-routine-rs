//! 日志脱敏：任何要写入日志或返回给前端的自由文本都先过这里。

use crate::error::Secret;

/// 需要整体抹掉的敏感键名（小写比较）。
pub const SENSITIVE_KEYS: &[&str] = &[
    "sessdata",
    "bili_jct",
    "buvid3",
    "buvid4",
    "dedeuserid",
    "dedeuserid__ckmd5",
    "ac_time_value",
    "cookie",
    "set-cookie",
    "csrf",
    "csrf_token",
    "encryption_key",
    "webui_token",
    "token",
    "password",
    "qrcode_key",
];

/// 对自由文本做兜底脱敏：
/// - `Cookie: ...` / `key=value` 形式的敏感键值对，值替换为 `***`；
/// - 形如 `SESSDATA=xxxx`、`qrcode_key=xxxx` 的片段；
/// - 长度 ≥ 32 的十六进制串（大概率是密钥或 CSRF）。
///
/// 这是兜底而非主要手段：正常代码路径应当根本不把这些值放进日志。
pub fn scrub(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for token in input.split_inclusive(|c: char| c.is_whitespace() || c == ';') {
        out.push_str(&scrub_token(token));
    }
    out
}

fn scrub_token(token: &str) -> String {
    let trimmed = token.trim_end_matches(|c: char| c.is_whitespace() || c == ';');
    let suffix = &token[trimmed.len()..];

    if let Some((key, _value)) = trimmed.split_once('=') {
        let key_lc = key.trim().to_ascii_lowercase();
        if SENSITIVE_KEYS.iter().any(|k| *k == key_lc) {
            return format!("{key}=***{suffix}");
        }
    }

    if is_probably_secret(trimmed) {
        return format!("***{suffix}");
    }

    token.to_owned()
}

fn is_probably_secret(token: &str) -> bool {
    token.len() >= 32 && token.len() % 2 == 0 && token.chars().all(|c| c.is_ascii_hexdigit())
}

/// 给日志用的安全摘要：只保留长度与是否为空，绝不返回内容。
pub fn describe(secret: &Secret) -> String {
    if secret.expose().is_empty() {
        "<empty>".to_owned()
    } else {
        format!("<redacted len={}>", secret.expose().len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_sensitive_pairs() {
        let input = "SESSDATA=abc123; bili_jct=zzz789; bili_ticket=keepme";
        let out = scrub(input);
        assert!(!out.contains("abc123"));
        assert!(!out.contains("zzz789"));
        assert!(out.contains("bili_ticket=keepme"));
    }

    #[test]
    fn scrubs_long_hex() {
        let input = "key is 0123456789abcdef0123456789abcdef and that is all";
        let out = scrub(input);
        assert!(!out.contains("0123456789abcdef0123456789abcdef"));
    }

    #[test]
    fn keeps_normal_text() {
        assert_eq!(scrub("账号 测试 运行成功"), "账号 测试 运行成功");
    }
}
