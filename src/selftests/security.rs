//! 错误与日志的“防漏”单元测试：
//! 任何 Debug/Display/序列化/脱敏路径都不允许出现敏感值。

use crate::bilibili::CookieJar;
use crate::error::{AppError, Secret};
use crate::redact;

const CANARY_COOKIE: &str =
    "SESSDATA=canary-sessdata-value; bili_jct=canary-jct-value; DedeUserID=1; buvid3=canary-buvid3";

fn jar() -> CookieJar {
    CookieJar::parse_cookie_header(CANARY_COOKIE)
}

#[test]
fn cookie_jar_debug_has_no_secret() {
    let debug = format!("{:?}", jar());
    assert!(!debug.contains("canary-sessdata-value"));
    assert!(!debug.contains("canary-jct-value"));
    assert!(!debug.contains("canary-buvid3"));
}

#[test]
fn cookie_jar_json_has_no_secret() {
    let json = serde_json::to_string(&jar()).expect("serde");
    assert!(!json.contains("canary-sessdata-value"));
    assert!(!json.contains("canary-jct-value"));
}

#[test]
fn secret_wrapper_redacts() {
    let secret = Secret::new("canary-secret");
    assert!(!format!("{secret:?}").contains("canary-secret"));
    assert!(!format!("{secret}").contains("canary-secret"));
    assert!(!serde_json::to_string(&secret)
        .expect("serde")
        .contains("canary-secret"));
}

#[test]
fn scrub_removes_cookie_pairs() {
    let scrubbed = redact::scrub(CANARY_COOKIE);
    assert!(!scrubbed.contains("canary-sessdata-value"));
    assert!(!scrubbed.contains("canary-jct-value"));
}

#[test]
fn scrub_removes_long_hex() {
    let key = "ab".repeat(32);
    assert!(!redact::scrub(&format!("ENCRYPTION_KEY={key}")).contains(&key));
}

#[test]
fn error_display_is_safe() {
    let errors = [
        AppError::Unauthorized("令牌错误".into()),
        AppError::Relogin("登录态失效".into()),
        AppError::Upstream("/x 返回 HTTP 500".into()),
    ];
    for err in errors {
        let text = format!("{err}");
        assert!(!text.contains("canary"));
    }
}

#[test]
fn cookie_header_roundtrip() {
    let header = jar().header_value().expect("header");
    assert!(header.contains("DedeUserID=1"));
    assert_eq!(jar().csrf().expect("csrf"), "canary-jct-value");
}
