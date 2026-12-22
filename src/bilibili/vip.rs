//! 大会员相关：大积分签到。
//!
//! 流程：先 `GET /x/vip/vip_center/sign_in/three_days_sign` 查今日状态，
//! 未签到再 `POST /pgc/activity/score/task/sign2`（旧 `sign` 接口已废弃）。
//! 需要大会员资格；非大会员会返回业务错误码，由调用方转成「跳过」。
//!
//! 未实现：大积分「浏览任务」——它要求在站内实际浏览指定页面并上报，属于模拟用户行为，
//! 本项目不做。

use crate::error::{AppError, AppResult};

use super::model::{ApiEnvelope, VipPrivilegeData, VipPrivilegeItem, VipSignInfoData};
use super::{BiliClient, CookieJar};

const VIP_TASK_REFERER: &str = "https://big.bilibili.com/mobile/bigPoint/task";
const VIP_SIGN_REFERER: &str = "https://big.bilibili.com/mobile/index";
const VIP_ORIGIN: &str = "https://big.bilibili.com";

impl BiliClient {
    /// 大积分签到。返回 `Ok(true)` 表示成功，`Ok(false)` 表示今日已签到或非大会员。
    pub async fn vip_score_sign(&self, cookie: &CookieJar) -> AppResult<bool> {
        let csrf = cookie.csrf()?;
        // 先查今日是否已签到，避免重复请求 sign2
        let info_query = vec![
            ("csrf", csrf.to_string()),
            ("mobi_app", "android".to_string()),
            ("platform", "android".to_string()),
        ];
        let info: ApiEnvelope<VipSignInfoData> = self
            .get_json_with_origin(
                "/x/vip/vip_center/sign_in/three_days_sign",
                &info_query,
                VIP_TASK_REFERER,
                VIP_ORIGIN,
                Some(cookie),
            )
            .await?;
        if info.code != 0 {
            // 非大会员等业务码按“无需执行”处理
            if is_already_done(info.code, &info.message) {
                return Ok(false);
            }
            return Err(super::map_api_error(
                "/x/vip/vip_center/sign_in/three_days_sign",
                info.code,
                &info.message,
            ));
        }
        if info.data.three_day_sign.signed {
            return Ok(false);
        }

        // 未签到：调用 sign2。请求体字段与社区实现一致（毫秒/秒时间戳 + device=phone）
        let now_ms = chrono::Utc::now().timestamp_millis();
        let body = serde_json::json!({
            "device": "phone",
            "t": now_ms,
            "ts": now_ms / 1000,
        });
        let sign_query = vec![
            ("mobi_app", "android".to_string()),
            ("csrf", csrf.to_string()),
            ("platform", "android".to_string()),
        ];
        let env: ApiEnvelope<serde_json::Value> = self
            .post_json_with_origin(
                "/pgc/activity/score/task/sign2",
                &sign_query,
                &body,
                VIP_SIGN_REFERER,
                VIP_ORIGIN,
                Some(cookie),
            )
            .await?;
        if env.code == 0 {
            return Ok(true);
        }
        if is_already_done(env.code, &env.message) {
            return Ok(false);
        }
        Err(super::map_api_error(
            "/pgc/activity/score/task/sign2",
            env.code,
            &env.message,
        ))
    }

    /// `GET /x/vip/privilege/my` —— 本月可领取的大会员权益。
    pub async fn vip_privileges(&self, cookie: &CookieJar) -> AppResult<VipPrivilegeData> {
        let env: ApiEnvelope<VipPrivilegeData> = self
            .get_json("/x/vip/privilege/my", &[], Some(cookie))
            .await?;
        BiliClient::unwrap_data("/x/vip/privilege/my", env)
    }

    /// `POST /x/vip/privilege/receive` —— 领取一项权益。
    ///
    /// 返回 `Ok(true)` 表示本次领取成功；`Ok(false)` 表示已领取过（69801）。
    pub async fn vip_privilege_receive(&self, cookie: &CookieJar, kind: i64) -> AppResult<bool> {
        if !(1..=7).contains(&kind) {
            return Err(AppError::BadRequest(format!(
                "大会员权益 type 必须在 1..=7，收到 {kind}"
            )));
        }
        let csrf = cookie.csrf()?;
        let form = vec![("type", kind.to_string()), ("csrf", csrf.to_string())];
        let env: ApiEnvelope<serde_json::Value> = self
            .post_form("/x/vip/privilege/receive", &form, Some(cookie))
            .await?;
        match env.code {
            0 => Ok(true),
            69801 => Ok(false),
            69800 => Err(AppError::Upstream(
                "大会员权益领取：网络繁忙，请稍后再试".into(),
            )),
            other => Err(super::map_api_error(
                "/x/vip/privilege/receive",
                other,
                &env.message,
            )),
        }
    }
}

/// 从权益列表里挑出本次要领取的 `type`，按 type 升序、去重。
///
/// 只处理 `state == 0`（未兑换）且 `type` 在 1..=7 之间的；
/// type 8/9 是每日任务型（可能要求先看视频），不自动领。
pub fn privileges_to_claim(list: &[VipPrivilegeItem]) -> Vec<i64> {
    let mut kinds: Vec<i64> = list
        .iter()
        .filter(|item| item.claimable() && (1..=7).contains(&item.kind))
        .map(|item| item.kind)
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// 这些业务码表示“今天不用再签了”，不是失败。
fn is_already_done(code: i64, message: &str) -> bool {
    const DONE_CODES: &[i64] = &[
        -1014, // 已签到
        69005, // 已签到
        -400,  // 参数/权限类，通常是非大会员
    ];
    if DONE_CODES.contains(&code) {
        return true;
    }
    let msg = message.to_ascii_lowercase();
    msg.contains("已签到") || msg.contains("already") || msg.contains("大会员")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: i64, state: i64) -> VipPrivilegeItem {
        VipPrivilegeItem {
            kind,
            state,
            next_receive_days: 0,
        }
    }

    #[test]
    fn picks_unclaimed_monthly_privileges() {
        let list = vec![item(1, 0), item(3, 0), item(2, 1), item(9, 0)];
        // type 9（每日经验）不自动领；type 2 已兑换
        assert_eq!(privileges_to_claim(&list), vec![1, 3]);
    }

    #[test]
    fn sorts_and_dedups() {
        let list = vec![item(3, 0), item(1, 0), item(1, 0), item(2, 0)];
        assert_eq!(privileges_to_claim(&list), vec![1, 2, 3]);
    }

    #[test]
    fn ignores_out_of_range_types() {
        let list = vec![item(0, 0), item(8, 0), item(20, 0), item(5, 0)];
        assert_eq!(privileges_to_claim(&list), vec![5]);
    }

    #[test]
    fn labels_cover_known_types() {
        assert_eq!(item(1, 0).label(), "B币券");
        assert_eq!(item(3, 0).label(), "漫画福利券（漫读券）");
        assert_eq!(item(99, 0).label(), "其他权益");
    }

    #[test]
    fn already_done_codes() {
        assert!(is_already_done(-1014, ""));
        assert!(is_already_done(69005, "今日已签到"));
        assert!(is_already_done(0, "大会员专属"));
        assert!(!is_already_done(0, "success"));
        assert!(!is_already_done(-500, "服务器错误"));
    }
}
