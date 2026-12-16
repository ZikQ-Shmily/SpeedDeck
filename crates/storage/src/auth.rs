use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rand::RngCore;
use sha2::{Digest, Sha256};

const WEAK_PASSWORDS: &[&str] = &[
    "password",
    "12345678",
    "123456789",
    "1234567890",
    "admin123",
    "admin1234",
    "speeddeck",
    "qwerty123",
    "letmein1",
    "welcome1",
    "changeme",
    "root1234",
];

pub fn validate_password_strength(password: &str) -> Result<(), String> {
    if password.len() < 8 {
        return Err("密码长度不能少于 8 个字符".into());
    }
    if password.len() > 128 {
        return Err("密码长度不能超过 128 个字符".into());
    }
    let lower = password.to_ascii_lowercase();
    if WEAK_PASSWORDS.contains(&lower.as_str()) {
        return Err("密码过于常见或过弱，请使用更安全的组合密码".into());
    }
    let has_alpha = password.chars().any(|c| c.is_ascii_alphabetic());
    let has_digit_or_sym = password
        .chars()
        .any(|c| c.is_ascii_digit() || !c.is_alphanumeric());
    if !has_alpha || !has_digit_or_sym {
        return Err("密码需至少包含字母与数字（或特殊字符）的组合".into());
    }
    Ok(())
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("密码哈希失败: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn generate_secure_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn sha256_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}
