//! Web Push meal reminders (RFC 8030 / 8291 / 8292, pure-Rust crypto).
//!
//! The browser registers a `PushSubscription` through `POST /push/subscribe`; a background task
//! checks the saved meal reminders every minute and sends a short notification to the user's
//! devices. A reminder is skipped when the user has just logged a meal. Subscriptions the push
//! service reports as gone (404/410) are removed.

use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{NaiveTime, Utc};
use serde_json::json;
use web_push_native::{
    jwt_simple::algorithms::{ECDSAP256PublicKeyLike, ES256KeyPair},
    p256::PublicKey,
    Auth, WebPushBuilder,
};

use crate::{ctx::DEFAULT_TZ, state::AppState};

/// Do not remind someone who logged a meal this recently.
const RECENTLY_ATE: chrono::Duration = chrono::Duration::minutes(90);
const PUSH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum PushError {
    #[error("push belum dikonfigurasi")]
    Disabled,
    #[error("langganan tidak valid: {0}")]
    BadSubscription(String),
    #[error("gagal mengirim: {0}")]
    Send(String),
    /// The push service says this subscription no longer exists.
    #[error("langganan sudah tidak berlaku")]
    Gone,
}

fn key_pair(state: &AppState) -> Result<ES256KeyPair, PushError> {
    let raw = state
        .config
        .vapid_private_key
        .as_deref()
        .ok_or(PushError::Disabled)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(raw.trim())
        .map_err(|e| PushError::BadSubscription(format!("VAPID_PRIVATE_KEY: {e}")))?;
    ES256KeyPair::from_bytes(&bytes)
        .map_err(|e| PushError::BadSubscription(format!("VAPID_PRIVATE_KEY: {e}")))
}

/// Public key the browser passes to `pushManager.subscribe({ applicationServerKey })`
/// (base64url, uncompressed P-256 point). `None` when push is off.
pub fn public_key(state: &AppState) -> Option<String> {
    let kp = key_pair(state).ok()?;
    Some(URL_SAFE_NO_PAD.encode(kp.public_key().public_key().to_bytes_uncompressed()))
}

/// Checks that a subscription's endpoint is a public HTTPS host (SSRF guard) and keys decode.
pub fn validate_subscription(endpoint: &str, p256dh: &str, auth: &str) -> Result<(), PushError> {
    if !endpoint.starts_with("https://") || endpoint.len() > 2048 {
        return Err(PushError::BadSubscription("endpoint harus https".into()));
    }
    let parsed = reqwest::Url::parse(endpoint)
        .map_err(|_| PushError::BadSubscription("endpoint tidak valid".into()))?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(PushError::BadSubscription("endpoint harus https publik".into()));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| PushError::BadSubscription("endpoint tidak memiliki host".into()))?
        .to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || !host.contains('.')
    {
        return Err(PushError::BadSubscription("host endpoint tidak diizinkan".into()));
    }
    decode_keys(p256dh, auth).map(|_| ())
}

fn decode_keys(p256dh: &str, auth: &str) -> Result<(PublicKey, Auth), PushError> {
    let bad = |what: &str| PushError::BadSubscription(what.to_string());
    let pk = URL_SAFE_NO_PAD
        .decode(p256dh.trim_end_matches('='))
        .map_err(|_| bad("p256dh bukan base64url"))?;
    let pk = PublicKey::from_sec1_bytes(&pk).map_err(|_| bad("p256dh bukan kunci P-256"))?;
    let auth = URL_SAFE_NO_PAD
        .decode(auth.trim_end_matches('='))
        .map_err(|_| bad("auth bukan base64url"))?;
    let auth: Auth = auth
        .as_slice()
        .try_into()
        .map_err(|_| bad("auth harus 16 byte"))?;
    Ok((pk, auth))
}

/// Sends one notification to one subscription.
pub async fn send(
    state: &AppState,
    sub: &db::push::Subscription,
    title: &str,
    body: &str,
    url: &str,
) -> Result<(), PushError> {
    let kp = key_pair(state)?;
    let (pk, auth) = decode_keys(&sub.p256dh, &sub.auth)?;
    let endpoint = sub
        .endpoint
        .parse()
        .map_err(|_| PushError::BadSubscription("endpoint".into()))?;
    let payload = json!({ "title": title, "body": body, "url": url }).to_string();
    let req = WebPushBuilder::new(endpoint, pk, auth)
        .with_vapid(&kp, &state.config.vapid_subject)
        .build(payload)
        .map_err(|e| PushError::Send(e.to_string()))?;

    let (parts, body) = req.into_parts();
    let res = state
        .http
        .post(parts.uri.to_string())
        .headers(parts.headers)
        .body(body)
        .timeout(PUSH_TIMEOUT)
        .send()
        .await
        .map_err(|e| PushError::Send(e.to_string()))?;
    match res.status().as_u16() {
        200..=299 => Ok(()),
        404 | 410 => Err(PushError::Gone),
        code => Err(PushError::Send(format!("push service HTTP {code}"))),
    }
}

/// Sends to every device of a user and prunes dead subscriptions; returns how many succeeded.
pub async fn send_to_user(
    state: &AppState,
    user_id: uuid::Uuid,
    title: &str,
    body: &str,
    url: &str,
) -> usize {
    let subs = db::push::for_user(&state.db, user_id)
        .await
        .unwrap_or_default();
    let mut sent = 0;
    for sub in subs {
        match send(state, &sub, title, body, url).await {
            Ok(()) => sent += 1,
            Err(PushError::Gone) => {
                let _ = db::push::remove_endpoint(&state.db, &sub.endpoint).await;
            }
            Err(e) => tracing::warn!(error = %e, user_id = %user_id, "push send failed"),
        }
    }
    sent
}

/// Title and body per meal slot. Plain wording, no medical claims.
pub fn reminder_text(slot: &str) -> (&'static str, &'static str) {
    match slot {
        "Pagi" => (
            "Sarapan dulu yuk",
            "Perut kosong terlalu lama bisa memicu maag. Buka Asupin untuk pilihan yang aman.",
        ),
        "Siang" => (
            "Waktunya makan siang",
            "Jangan ditunda ya. Asupin sudah siapkan pilihan sesuai budget dan kondisimu.",
        ),
        _ => (
            "Waktunya makan malam",
            "Isi perut sebelum larut. Lihat pilihan yang aman di sekitarmu.",
        ),
    }
}

/// Once a minute: send reminders whose time fell inside the last minute window.
pub fn spawn_reminders(state: &AppState) {
    if public_key(state).is_none() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let local_now = || Utc::now().with_timezone(&DEFAULT_TZ).time();
        let mut last = local_now();
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let now = local_now();
            // across midnight the window restarts at 00:00
            let from = if now < last { NaiveTime::MIN } else { last };
            last = now;
            let due = match db::push::due_reminders(&state.db, from, now).await {
                Ok(d) => d,
                Err(e) => {
                    tracing::warn!(error = %e, "reminders: lookup failed");
                    continue;
                }
            };
            for (user_id, slot) in due {
                if ate_recently(&state, user_id).await {
                    continue;
                }
                let (title, body) = reminder_text(&slot);
                let n = send_to_user(&state, user_id, title, body, "/beranda").await;
                tracing::info!(%user_id, %slot, sent = n, "meal reminder");
            }
        }
    });
}

async fn ate_recently(state: &AppState, user_id: uuid::Uuid) -> bool {
    let today = Utc::now().with_timezone(&DEFAULT_TZ).date_naive();
    db::tracker::list_logs(&state.db, user_id, today)
        .await
        .map(|logs| logs.iter().any(|l| Utc::now() - l.eaten_at < RECENTLY_ATE))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a real browser-shaped keypair from the web-push-native docs
    const P256DH: &str =
        "BLn9b-VR0ca83knDNZ32dCHGyjJp-1riX9ZTN40MqV8K_LpQmLqxC_DoHvqvFXO_nGdAB4W9dogZb_sM-uV4JbY";
    const AUTH: &str = "_ordMnz7uTCmrpBTeUV4Bw";

    #[test]
    fn accepts_a_browser_subscription_and_rejects_junk() {
        assert!(validate_subscription("https://push.example/abc", P256DH, AUTH).is_ok());
        assert!(validate_subscription("http://push.example/abc", P256DH, AUTH).is_err());
        assert!(validate_subscription("https://push.example/abc", "not-a-key", AUTH).is_err());
        assert!(validate_subscription("https://push.example/abc", P256DH, "c2hvcnQ").is_err());
    }

    #[test]
    fn every_slot_has_reminder_text() {
        for s in ["Pagi", "Siang", "Malam"] {
            let (t, b) = reminder_text(s);
            assert!(!t.is_empty() && !b.is_empty());
        }
    }
}
