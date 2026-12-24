//! B 站 BV 号格式校验。只做格式检查，不做 AV↔BV 转换。

/// BV 号使用的 Base58 字母表。
const BV_ALPHABET: &str = "FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";

/// 校验 BV 号：长度 12、以 `BV` 开头、其余字符都在字母表内。
pub fn is_valid_bvid(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("BV") else {
        return false;
    };
    value.len() == 12 && rest.chars().all(|c| BV_ALPHABET.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_real_bv_ids() {
        for id in ["BV1bT421e7zF", "BV17x411w7KC", "BV1oA411776z"] {
            assert!(is_valid_bvid(id), "{id} 应合法");
        }
    }

    #[test]
    fn rejects_bad_inputs() {
        for id in [
            "",
            "BV",
            "BV1bT421e7z",
            "BV1bT421e7zFF",
            "av170001",
            "bv1bT421e7zF",
            "BV1bT421e7z!",
            "BV1bT421e70zF",
        ] {
            assert!(!is_valid_bvid(id), "{id:?} 应被拒绝");
        }
    }
}
