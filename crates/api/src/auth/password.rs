use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};

use crate::error::AppError;

/// Argon2id hash, computed off the async runtime.
pub async fn hash(password: String) -> Result<String, AppError> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("argon2: {e}"))
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?
    .map_err(AppError::Internal)
}

/// Constant-ish-time verification; invalid stored hash counts as mismatch.
pub async fn verify(password: String, hash: String) -> Result<bool, AppError> {
    tokio::task::spawn_blocking(move || match PasswordHash::new(&hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))
}

/// Burns roughly one verification so unknown emails take as long as wrong passwords.
pub async fn dummy_verify(password: String) {
    // A syntactically valid argon2id hash of a random string.
    const DUMMY: &str = "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHRzb21lc2FsdA$Zs2rXJ3E0QJm0o3j3t1m1c3dQy0m8jZr2m3m8m1vQ5I";
    let _ = verify(password, DUMMY.to_string()).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn hash_and_verify() {
        let h = hash("rahasia123".into()).await.unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify("rahasia123".into(), h.clone()).await.unwrap());
        assert!(!verify("salah".into(), h).await.unwrap());
        assert!(!verify("x".into(), "bukan-hash".into()).await.unwrap());
    }
}
