//! 用户关系操作：批量取关。
//!
//! 文档：`POST /x/relation/modify`（form: `fid`, `act`, `re_src`, `csrf`）。
//! `act` 取值：1 关注 / 2 取关 / 5 拉黑 / 6 取消拉黑 / 7 踢出粉丝。
//!
//! 本项目**只**使用 `act=2`（取关），且必须满足三个前提：
//! * `ENABLE_UNFOLLOW=true`（默认关闭）；
//! * 只在**手动运行**时执行（定时任务永不执行）；
//! * 只对 `UNFOLLOW_UIDS` 里显式列出的 mid 生效——绝不“取关全部”。

use crate::error::{AppError, AppResult};

use super::model::ApiEnvelope;
use super::{BiliClient, CookieJar};

/// 取关操作码。
pub const ACT_UNFOLLOW: i64 = 2;

impl BiliClient {
    /// 取消关注某个用户。
    pub async fn unfollow(&self, cookie: &CookieJar, fid: u64) -> AppResult<()> {
        if fid == 0 {
            return Err(AppError::BadRequest("取关目标 mid 不能为 0".into()));
        }
        let csrf = cookie.csrf()?;
        let form = vec![
            ("fid", fid.to_string()),
            ("act", ACT_UNFOLLOW.to_string()),
            // 来源代码：11 = 个人空间，尽量贴近真实操作
            ("re_src", "11".to_string()),
            ("csrf", csrf.to_string()),
        ];
        let env: ApiEnvelope<serde_json::Value> = self
            .post_form("/x/relation/modify", &form, Some(cookie))
            .await?;
        BiliClient::unwrap_data("/x/relation/modify", env)?;
        Ok(())
    }
}

/// 解析 `UNFOLLOW_UIDS="1,2,3"` 形式的目标列表。
///
/// * 只接受正整数；
/// * 去重并排序；
/// * 最多 200 个，避免一次跑太久；
/// * 非法项直接报错，不做“猜用户意图”的静默丢弃。
pub fn parse_unfollow_uids(raw: &str) -> AppResult<Vec<u64>> {
    let mut ids = Vec::new();
    for part in raw.split([',', ' ', '\n', '\r']) {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        let value: u64 = token.parse().map_err(|_| {
            AppError::BadRequest(format!("UNFOLLOW_UIDS 里有非法的 mid：`{token}`"))
        })?;
        if value == 0 {
            return Err(AppError::BadRequest("UNFOLLOW_UIDS 里不能包含 0".into()));
        }
        ids.push(value);
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > 200 {
        return Err(AppError::BadRequest(
            "UNFOLLOW_UIDS 单次最多 200 个，请分批处理".into(),
        ));
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_dedups() {
        let ids = parse_unfollow_uids(" 3, 1 ,2,2, 1 ").expect("parse");
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn accepts_newlines() {
        let ids = parse_unfollow_uids("10\n20\r\n30").expect("parse");
        assert_eq!(ids, vec![10, 20, 30]);
    }

    #[test]
    fn empty_input_yields_empty() {
        assert!(parse_unfollow_uids("").expect("parse").is_empty());
        assert!(parse_unfollow_uids("  ,  ").expect("parse").is_empty());
    }

    #[test]
    fn rejects_zero_and_garbage() {
        assert!(parse_unfollow_uids("0").is_err());
        assert!(parse_unfollow_uids("abc").is_err());
        assert!(parse_unfollow_uids("1,-2").is_err());
    }

    #[test]
    fn rejects_too_many() {
        let many = (1..=201)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_unfollow_uids(&many).is_err());
    }
}
