//! 请求签名与浏览器指纹参数。
//!
//! Web 端接口要求 `w_rid`/`wts`（`wbi` 签名）以及 `dm_*` 指纹参数。
//! 这些值只用于让请求形态与官方网页一致，**不构成**规避风控的承诺。

use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// `nav` 接口返回的 `wbi_img` 里 `img_url`/`sub_url` 的文件名（不含扩展名）拼接后取前 32 位。
const MIXIN_KEY_ENC_TAB: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25,
    54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

/// 从 `img_url` 与 `sub_url` 推导 `mixin_key`。
pub fn mixin_key(img_url: &str, sub_url: &str) -> String {
    let img_key = file_stem(img_url);
    let sub_key = file_stem(sub_url);
    let raw = format!("{img_key}{sub_key}");
    let raw_bytes = raw.as_bytes();
    MIXIN_KEY_ENC_TAB
        .iter()
        .filter_map(|idx| raw_bytes.get(*idx).map(|b| *b as char))
        .take(32)
        .collect()
}

fn file_stem(url: &str) -> String {
    url.rsplit('/')
        .next()
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// WBI 签名结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WbiSignature {
    pub w_rid: String,
    pub wts: u64,
}

/// 计算 `w_rid`/`wts`。参数值中的 `!'()*` 会被剔除（与官方前端一致），
/// `wts` 本身也参与签名。
pub fn sign(params: &[(&str, String)], mixin_key: &str, wts: u64) -> WbiSignature {
    let mut sorted: BTreeMap<&str, String> = BTreeMap::new();
    for (k, v) in params {
        let cleaned: String = v
            .chars()
            .filter(|c| !matches!(c, '!' | '\'' | '(' | ')' | '*'))
            .collect();
        sorted.insert(k, cleaned);
    }
    sorted.insert("wts", wts.to_string());
    let query: String = sorted
        .iter()
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let to_hash = format!("{query}{mixin_key}");
    let digest = Sha256::digest(to_hash.as_bytes());
    WbiSignature {
        w_rid: hex::encode(digest),
        wts,
    }
}

pub fn now_wts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// 生成一组 `dm_*` 指纹参数（每次请求重新随机，模拟浏览器页面上下文）。
pub fn fingerprint_params() -> Vec<(&'static str, String)> {
    let mut rng = rand::thread_rng();
    let dm_img_list: String = "[]".to_string();
    let dm_img_str: String = random_base64(&mut rng, 16);
    let dm_cover_img_str: String = random_base64(&mut rng, 40);
    vec![
        ("dm_img_list", dm_img_list),
        ("dm_img_str", dm_img_str),
        ("dm_cover_img_str", dm_cover_img_str),
        (
            "dm_img_inter",
            r#"{"ds":[],"wh":[0,0,0],"of":[0,0,0]}"#.to_string(),
        ),
    ]
}

fn random_base64<R: Rng>(rng: &mut R, len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    (0..len)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixin_key_takes_32_chars() {
        let key = mixin_key(
            "https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png",
            "https://i0.hdslb.com/bfs/wbi/4932caff0ff746eab6f01bf08b70ac45.png",
        );
        assert_eq!(key.len(), 32);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn signature_is_stable_and_url_safe() {
        let owned: Vec<(&str, String)> = vec![
            ("foo", "114".to_string()),
            ("bar", "514".to_string()),
            ("zab", "1919810".to_string()),
        ];
        let a = sign(&owned, "test-mixin-key-placeholder-32chars", 1_700_000_000);
        let b = sign(&owned, "test-mixin-key-placeholder-32chars", 1_700_000_000);
        assert_eq!(a, b);
        assert_eq!(a.w_rid.len(), 64);
        assert_ne!(
            a.w_rid,
            sign(&owned, "test-mixin-key-placeholder-32chars", 1_700_000_001).w_rid
        );
    }

    #[test]
    fn strip_special_chars_before_signing() {
        let a = sign(&[("a", "x!y()z'*".to_string())], "k", 1);
        let b = sign(&[("a", "xyz".to_string())], "k", 1);
        assert_eq!(a.w_rid, b.w_rid);
    }

    #[test]
    fn fingerprint_params_are_complete() {
        let params = fingerprint_params();
        let keys: Vec<_> = params.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            keys,
            vec![
                "dm_img_list",
                "dm_img_str",
                "dm_cover_img_str",
                "dm_img_inter"
            ]
        );
    }
}
