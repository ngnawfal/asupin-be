//! Google ID-token verification against Google's JWKS (SCR-01 "Masuk dengan Google").

use std::time::{Duration, Instant};

use jsonwebtoken::{
    decode, decode_header,
    jwk::{Jwk, JwkSet},
    Algorithm, DecodingKey, Validation,
};
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::error::AppError;

const JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
const JWKS_TTL: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Deserialize)]
pub struct GoogleClaims {
    pub sub: String,
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    pub name: Option<String>,
}

pub struct GoogleVerifier {
    http: reqwest::Client,
    client_ids: Vec<String>,
    cache: RwLock<Option<(Instant, JwkSet)>>,
}

impl GoogleVerifier {
    pub fn new(http: reqwest::Client, client_ids: Vec<String>) -> Self {
        Self {
            http,
            client_ids,
            cache: RwLock::new(None),
        }
    }

    async fn find_key(&self, kid: &str, force_refresh: bool) -> Result<Option<Jwk>, AppError> {
        if !force_refresh {
            if let Some((at, set)) = &*self.cache.read().await {
                if at.elapsed() < JWKS_TTL {
                    if let Some(k) = set.find(kid) {
                        return Ok(Some(k.clone()));
                    }
                }
            }
        }
        let set: JwkSet = self
            .http
            .get(JWKS_URL)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| AppError::Unavailable(format!("gagal mengambil kunci Google: {e}")))?
            .json()
            .await
            .map_err(|e| AppError::Unavailable(format!("respons kunci Google tidak valid: {e}")))?;
        let key = set.find(kid).cloned();
        *self.cache.write().await = Some((Instant::now(), set));
        Ok(key)
    }

    pub async fn verify(&self, id_token: &str) -> Result<GoogleClaims, AppError> {
        if self.client_ids.is_empty() {
            return Err(AppError::Unavailable(
                "Login Google belum dikonfigurasi".into(),
            ));
        }
        let header = decode_header(id_token).map_err(|_| AppError::Unauthorized)?;
        let kid = header.kid.ok_or(AppError::Unauthorized)?;
        // A rotated key may be missing from a fresh-enough cache: refetch once.
        let jwk = match self.find_key(&kid, false).await? {
            Some(k) => k,
            None => self
                .find_key(&kid, true)
                .await?
                .ok_or(AppError::Unauthorized)?,
        };
        let key = DecodingKey::from_jwk(&jwk).map_err(|_| AppError::Unauthorized)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_audience(&self.client_ids);
        v.set_issuer(&["accounts.google.com", "https://accounts.google.com"]);
        let claims = decode::<GoogleClaims>(id_token, &key, &v)
            .map_err(|_| AppError::Unauthorized)?
            .claims;
        if claims.email.is_none() || !claims.email_verified {
            return Err(AppError::Unauthorized);
        }
        Ok(claims)
    }
}
