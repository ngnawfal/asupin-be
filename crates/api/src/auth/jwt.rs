use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Debug, Serialize, Deserialize)]
struct Claims {
    sub: Uuid,
    iat: i64,
    exp: i64,
}

/// HS256 keys plus access-token lifetime.
pub struct JwtKeys {
    enc: EncodingKey,
    dec: DecodingKey,
    access_ttl_secs: i64,
}

impl JwtKeys {
    pub fn new(secret: &str, access_ttl_min: i64) -> Self {
        Self {
            enc: EncodingKey::from_secret(secret.as_bytes()),
            dec: DecodingKey::from_secret(secret.as_bytes()),
            access_ttl_secs: access_ttl_min * 60,
        }
    }

    pub fn access_ttl_secs(&self) -> i64 {
        self.access_ttl_secs
    }

    pub fn issue_access(&self, user_id: Uuid) -> Result<String, AppError> {
        let now = chrono::Utc::now().timestamp();
        let claims = Claims {
            sub: user_id,
            iat: now,
            exp: now + self.access_ttl_secs,
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.enc)
            .map_err(|e| AppError::Internal(e.into()))
    }

    pub fn verify(&self, token: &str) -> Result<Uuid, AppError> {
        let mut v = Validation::new(Algorithm::HS256);
        v.leeway = 5;
        v.set_required_spec_claims(&["exp", "sub"]);
        decode::<Claims>(token, &self.dec, &v)
            .map(|d| d.claims.sub)
            .map_err(|_| AppError::Unauthorized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_tamper() {
        let keys = JwtKeys::new("a-very-long-test-secret-0123456789abcdef", 15);
        let id = Uuid::now_v7();
        let t = keys.issue_access(id).unwrap();
        assert_eq!(keys.verify(&t).unwrap(), id);
        let other = JwtKeys::new("another-very-long-secret-0123456789abcd", 15);
        assert!(matches!(other.verify(&t), Err(AppError::Unauthorized)));
        assert!(matches!(
            keys.verify("garbage"),
            Err(AppError::Unauthorized)
        ));
    }

    #[test]
    fn expired_token_is_rejected() {
        let keys = JwtKeys::new("a-very-long-test-secret-0123456789abcdef", -10);
        let t = keys.issue_access(Uuid::now_v7()).unwrap();
        assert!(matches!(keys.verify(&t), Err(AppError::Unauthorized)));
    }
}
