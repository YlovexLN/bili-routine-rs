//! Cookie 的 AEAD 加密。密钥是 64 位十六进制（32 字节）：默认在首次启动时
//! 自动生成到数据目录的 `data/encryption.key`，也可用环境变量 `ENCRYPTION_KEY` 覆盖。
//!
//! 存储格式（Base64 编码）：`0x01 || nonce(12) || ciphertext+tag`。
//! 首字节是版本号，为将来轮换算法留出扩展位；未知版本一律拒绝解密。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;

use crate::error::{AppError, AppResult};

const VERSION: u8 = 0x01;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;
/// 附加认证数据：把密文与用途绑定，防止把别处的密文挪来冒用。
const AAD: &[u8] = b"bili-routine-rs/cookie/v1";

/// 生成一份新的 64 位十六进制密钥（32 字节随机数），用于首次启动自动创建密钥文件。
pub fn generate_hex_key() -> String {
    let mut bytes = [0u8; KEY_LEN];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// 32 字节的 Cookie 加密密钥。
#[derive(Clone)]
pub struct CryptoKey {
    cipher: ChaCha20Poly1305,
}

impl std::fmt::Debug for CryptoKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CryptoKey(<redacted>)")
    }
}

impl CryptoKey {
    /// 解析 64 位十六进制密钥。错误信息中不回显密钥内容。
    pub fn from_hex(hex: &str) -> AppResult<Self> {
        let bytes = hex::decode(hex.trim())
            .map_err(|_| AppError::Config("ENCRYPTION_KEY 必须是十六进制字符串".into()))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> AppResult<Self> {
        if bytes.len() != KEY_LEN {
            return Err(AppError::Config(format!(
                "ENCRYPTION_KEY 长度必须为 {KEY_LEN} 字节（当前 {} 字节）",
                bytes.len()
            )));
        }
        Ok(Self {
            cipher: ChaCha20Poly1305::new(Key::from_slice(bytes)),
        })
    }

    pub fn encrypt(&self, plaintext: &[u8]) -> AppResult<String> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: AAD,
                },
            )
            .map_err(|_| AppError::Crypto("加密失败".into()))?;

        let mut framed = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        framed.push(VERSION);
        framed.extend_from_slice(&nonce_bytes);
        framed.extend_from_slice(&ciphertext);
        Ok(B64.encode(framed))
    }

    /// 解密失败统一返回 [`AppError::Crypto`]，不区分“格式错、密钥错、被篡改”，
    /// 避免给攻击者提供提示。
    pub fn decrypt(&self, encoded: &str) -> AppResult<Vec<u8>> {
        let raw = B64
            .decode(encoded.trim())
            .map_err(|_| AppError::Crypto("密文格式无效".into()))?;
        if raw.len() < 1 + NONCE_LEN + TAG_LEN {
            return Err(AppError::Crypto("密文长度无效".into()));
        }
        if raw[0] != VERSION {
            return Err(AppError::Crypto(
                "不支持的密文版本，请确认加密密钥与应用版本".into(),
            ));
        }
        let nonce = Nonce::from_slice(&raw[1..1 + NONCE_LEN]);
        let ciphertext = &raw[1 + NONCE_LEN..];
        self.cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: AAD,
                },
            )
            .map_err(|_| AppError::Crypto("解密失败，请确认加密密钥未变更".into()))
    }

    pub fn encrypt_str(&self, plaintext: &str) -> AppResult<String> {
        self.encrypt(plaintext.as_bytes())
    }

    pub fn decrypt_str(&self, encoded: &str) -> AppResult<String> {
        let bytes = self.decrypt(encoded)?;
        String::from_utf8(bytes).map_err(|_| AppError::Crypto("明文不是合法 UTF-8".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CryptoKey {
        CryptoKey::from_bytes(&[7u8; KEY_LEN]).expect("test key")
    }

    #[test]
    fn roundtrip() {
        let k = key();
        let plaintext = "SESSDATA=test-placeholder; bili_jct=test-placeholder-jct";
        let encrypted = k.encrypt_str(plaintext).expect("encrypt");
        assert!(!encrypted.contains("SESSDATA"));
        assert_eq!(k.decrypt_str(&encrypted).expect("decrypt"), plaintext);
    }

    #[test]
    fn ciphertext_is_randomized() {
        let k = key();
        let a = k.encrypt_str("same-plaintext").expect("a");
        let b = k.encrypt_str("same-plaintext").expect("b");
        assert_ne!(a, b, "nonce 必须每次随机，同一明文不得产生同一密文");
    }

    #[test]
    fn wrong_key_fails() {
        let encrypted = key().encrypt_str("data").expect("encrypt");
        let other = CryptoKey::from_bytes(&[9u8; KEY_LEN]).expect("other key");
        assert!(other.decrypt_str(&encrypted).is_err());
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let k = key();
        let encrypted = k.encrypt_str("data").expect("encrypt");
        let mut raw = B64.decode(encrypted).expect("b64");
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        assert!(k.decrypt_str(&B64.encode(raw)).is_err());
    }

    #[test]
    fn rejects_bad_hex_and_length() {
        assert!(CryptoKey::from_hex("not-hex").is_err());
        assert!(CryptoKey::from_hex("0011").is_err());
        assert!(CryptoKey::from_hex(&"ab".repeat(32)).is_ok());
    }
}
