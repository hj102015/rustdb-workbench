//! AES-256-GCM 加密：连接配置的口令加密导出，以及本地可选的凭据加密存储。
//!
//! 口令加密导出使用 Argon2id 派生密钥并带随机盐与随机 nonce；本地存储使用
//! 仅本机可见的随机密钥文件（权限 600）。两者都不能替代数据库账号权限与系统凭据库。

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::Argon2;
use base64::Engine;

pub const ENCRYPTED_HEADER: &str = "RDBW-ENC-v1:";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;

fn b64() -> impl base64::Engine {
    base64::engine::general_purpose::STANDARD
}

fn random_bytes<const N: usize>() -> [u8; N] {
    use rand::RngCore;
    let mut buf = [0u8; N];
    rand::rng().fill_bytes(&mut buf);
    buf
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    if passphrase.is_empty() {
        return Err(crate::i18n::tr("s0111"));
    }
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| format!("密钥派生失败: {e}"))?;
    Ok(key)
}

fn encrypt_raw(plaintext: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!(" cipher 初始化失败: {e}"))?;
    let nonce_bytes = random_bytes::<NONCE_LEN>();
    let ciphertext = cipher
        .encrypt(
            &Nonce::try_from(&nonce_bytes[..]).map_err(|_| crate::i18n::tr("s0112").to_string())?,
            plaintext,
        )
        .map_err(|_| crate::i18n::tr("s0113").to_string())?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt_raw(blob: &[u8], key: &[u8; 32]) -> Result<Vec<u8>, String> {
    if blob.len() < NONCE_LEN {
        return Err(crate::i18n::tr("s0114"));
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("cipher 初始化失败: {e}"))?;
    cipher
        .decrypt(
            &Nonce::try_from(&blob[..NONCE_LEN])
                .map_err(|_| crate::i18n::tr("s0112").to_string())?,
            &blob[NONCE_LEN..],
        )
        .map_err(|_| crate::i18n::tr("s0115"))
}

/// 用口令加密一段文本，输出带算法标识与随机盐的单行字符串（可直接保存为文件）。
pub fn encrypt_with_passphrase(plaintext: &str, passphrase: &str) -> Result<String, String> {
    let salt = random_bytes::<SALT_LEN>();
    let key = derive_key(passphrase, &salt)?;
    let blob = encrypt_raw(plaintext.as_bytes(), &key)?;
    Ok(format!(
        "{ENCRYPTED_HEADER}{}:{}",
        b64().encode(salt),
        b64().encode(blob)
    ))
}

/// 解密 `encrypt_with_passphrase` 的输出。
pub fn decrypt_with_passphrase(text: &str, passphrase: &str) -> Result<String, String> {
    let body = text
        .trim()
        .strip_prefix(ENCRYPTED_HEADER)
        .ok_or_else(|| crate::i18n::tr("s0116").to_string())?;
    let (salt_b64, blob_b64) = body
        .split_once(':')
        .ok_or_else(|| crate::i18n::tr("s0117").to_string())?;
    let salt = b64()
        .decode(salt_b64)
        .map_err(|_| crate::i18n::tr("s0118").to_string())?;
    let blob = b64()
        .decode(blob_b64)
        .map_err(|_| crate::i18n::tr("s0119").to_string())?;
    let key = derive_key(passphrase, &salt)?;
    String::from_utf8(decrypt_raw(&blob, &key)?).map_err(|_| crate::i18n::tr("s0120"))
}

/// 读取或创建本机 32 字节密钥文件（权限 600）。
pub fn local_key_path() -> std::path::PathBuf {
    crate::config::config_dir().join(".secret.key")
}

pub fn load_or_create_local_key() -> std::io::Result<[u8; 32]> {
    // 进程内只加载/创建一次：多个线程同时首次加密时会竞争同一个密钥文件，
    // 若在加密与解密之间被另一个线程重新生成，就会用不同密钥解密而失败。
    static KEY_CACHE: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
    static KEY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(key) = KEY_CACHE.get() {
        return Ok(*key);
    }
    let _guard = KEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(key) = KEY_CACHE.get() {
        return Ok(*key);
    }
    let key = read_or_create_local_key()?;
    let _ = KEY_CACHE.set(key);
    Ok(key)
}

fn read_or_create_local_key() -> std::io::Result<[u8; 32]> {
    let path = local_key_path();
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(bytes) = b64().decode(text.trim())
        && bytes.len() == 32
    {
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        return Ok(key);
    }
    std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))?;
    let key = random_bytes::<32>();
    let tmp = path.with_extension("key.tmp");
    std::fs::write(&tmp, b64().encode(key))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &path)?;
    Ok(key)
}

/// 用本机密钥加密单个密码字段（格式 `ENC1:<base64>`）。
pub fn encrypt_local(plaintext: &str) -> Result<String, String> {
    let key = load_or_create_local_key().map_err(|e| format!("读取本机密钥失败: {e}"))?;
    Ok(format!(
        "ENC1:{}",
        b64().encode(encrypt_raw(plaintext.as_bytes(), &key)?)
    ))
}

/// 解密 `ENC1:` 开头的密码字段；其他值原样返回（兼容明文旧配置）。
pub fn decrypt_local(value: &str) -> Result<String, String> {
    let Some(blob_b64) = value.strip_prefix("ENC1:") else {
        return Ok(value.to_string());
    };
    let key = load_or_create_local_key().map_err(|e| format!("读取本机密钥失败: {e}"))?;
    let blob = b64()
        .decode(blob_b64)
        .map_err(|_| crate::i18n::tr("s0121").to_string())?;
    String::from_utf8(decrypt_raw(&blob, &key)?).map_err(|_| crate::i18n::tr("s0122"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrase_roundtrip_and_wrong_password() {
        let enc = encrypt_with_passphrase("{\"password\":\"s3cret\"}", "正确口令").unwrap();
        assert!(enc.starts_with(ENCRYPTED_HEADER));
        assert!(!enc.contains("s3cret"));
        assert_eq!(
            decrypt_with_passphrase(&enc, "正确口令").unwrap(),
            "{\"password\":\"s3cret\"}"
        );
        assert!(decrypt_with_passphrase(&enc, "错误口令").is_err());
        assert!(decrypt_with_passphrase("plain json", "任意").is_err());
    }

    #[test]
    fn local_secret_roundtrip() {
        let key = load_or_create_local_key().unwrap();
        assert_eq!(key.len(), 32);
        let enc = encrypt_local("数据库密码-中文").unwrap();
        assert!(!enc.contains("数据库密码"));
        assert_eq!(decrypt_local(&enc).unwrap(), "数据库密码-中文");
        assert_eq!(decrypt_local("明文密码").unwrap(), "明文密码");
    }
}
