//! B 币充电（打赏 UP 主）。
//!
//! 文档：`POST https://api.bilibili.com/x/ugcpay/web/v2/trade/elec/pay/quick`
//! 表单：`bp_num`(2..9999) / `is_bp_remains_prior` / `up_mid` / `otype` / `oid` / `csrf`
//!
//! 响应里 `code=0` **不代表充电成功**，要看 `data.status`：
//! * `4` 成功
//! * `-2` 低于 20 电池下限（bp_num 太小）
//! * `-4` B 币不足（**不会扣款**）
//!
//! 安全策略（本项目特有）：只有确认本月 **B 币券可用** 才发起请求，
//! 否则整个任务跳过——避免在没有券的情况下动用真实 B 币余额。

use crate::error::{AppError, AppResult};

use super::model::ApiEnvelope;
use super::{BiliClient, CookieJar};

/// 充电成功。
pub const CHARGE_STATUS_OK: i64 = 4;
/// 低于下限。
pub const CHARGE_STATUS_TOO_SMALL: i64 = -2;
/// B 币不足（未扣款）。
pub const CHARGE_STATUS_NO_BP: i64 = -4;

/// `data` 字段。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ChargeOutcome {
    #[serde(default)]
    pub mid: u64,
    #[serde(default)]
    pub up_mid: u64,
    #[serde(default)]
    pub order_no: String,
    #[serde(default)]
    pub bp_num: String,
    #[serde(default)]
    pub exp: i64,
    #[serde(default)]
    pub status: i64,
    #[serde(default)]
    pub msg: String,
}

impl ChargeOutcome {
    pub fn succeeded(&self) -> bool {
        self.status == CHARGE_STATUS_OK
    }

    /// 是否属于“余额/下限不足”，这类情况不应重试。
    pub fn insufficient(&self) -> bool {
        matches!(self.status, CHARGE_STATUS_TOO_SMALL | CHARGE_STATUS_NO_BP)
    }
}

impl BiliClient {
    /// 向指定 UP 主充电。调用方必须先确认券可用。
    pub async fn charge_up(
        &self,
        cookie: &CookieJar,
        up_mid: u64,
        bp_num: u32,
    ) -> AppResult<ChargeOutcome> {
        if up_mid == 0 {
            return Err(AppError::BadRequest("充电对象 up_mid 不能为 0".into()));
        }
        if !(2..=9999).contains(&bp_num) {
            return Err(AppError::BadRequest("充电贝壳数必须在 2..=9999".into()));
        }
        let csrf = cookie.csrf()?;
        let form = vec![
            ("bp_num", bp_num.to_string()),
            // 文档建议 B 币充电选 true（优先扣 B 币余额，券会在结算时抵扣）
            ("is_bp_remains_prior", "true".to_string()),
            ("up_mid", up_mid.to_string()),
            ("otype", "up".to_string()),
            ("oid", up_mid.to_string()),
            ("csrf", csrf.to_string()),
        ];
        let env: ApiEnvelope<ChargeOutcome> = self
            .post_form("/x/ugcpay/web/v2/trade/elec/pay/quick", &form, Some(cookie))
            .await?;
        if env.code != 0 {
            return Err(super::map_api_error(
                "/x/ugcpay/web/v2/trade/elec/pay/quick",
                env.code,
                &env.message,
            ));
        }
        Ok(env.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_semantics() {
        let ok = ChargeOutcome {
            status: CHARGE_STATUS_OK,
            ..Default::default()
        };
        assert!(ok.succeeded());
        assert!(!ok.insufficient());

        let poor = ChargeOutcome {
            status: CHARGE_STATUS_NO_BP,
            ..Default::default()
        };
        assert!(!poor.succeeded());
        assert!(poor.insufficient());

        let small = ChargeOutcome {
            status: CHARGE_STATUS_TOO_SMALL,
            ..Default::default()
        };
        assert!(small.insufficient());
    }

    #[test]
    fn parses_documented_response() {
        let raw = r#"{"code":0,"message":"0","ttl":1,"data":{"mid":1,"up_mid":293793435,"order_no":"BPRG5CEC3VUPOOANA540","bp_num":"2","exp":2,"status":4,"msg":""}}"#;
        let env: ApiEnvelope<ChargeOutcome> = serde_json::from_str(raw).expect("parse");
        assert_eq!(env.code, 0);
        assert!(env.data.succeeded());
        assert_eq!(env.data.exp, 2);
    }
}
