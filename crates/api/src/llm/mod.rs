//! Optional LLM layer (plan §8.2). It may only rewrite the `reason` text and re-order items that
//! already passed Medical Guard and scoring; it can never add menus or change prices/nutrition.
//! Any failure or timeout falls back to template reasons.

use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::config::{Config, LlmProvider};

/// Recommendation text must never slow the dashboard down.
pub const REASON_TIMEOUT: Duration = Duration::from_secs(4);
/// User-initiated assistant calls (chat, food text) can wait longer.
pub const ASSISTANT_TIMEOUT: Duration = Duration::from_secs(15);

pub struct Llm {
    http: reqwest::Client,
    provider: LlmProvider,
    api_key: String,
    model: String,
    base_url: String,
}

/// What the LLM sees about one candidate (no identity data).
#[derive(Debug, Clone, Serialize)]
pub struct LlmCandidate {
    pub menu_id: Uuid,
    pub menu_name: String,
    pub price_idr: i64,
    pub calories: i32,
    pub protein_g: f32,
    pub distance_m: u32,
    pub medical_warnings: Vec<String>,
    pub template_reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LlmContext {
    pub budget_idr: i64,
    pub meal_slot: String,
    pub conditions: Vec<String>,
    pub allergens: Vec<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct LlmResult {
    pub reasons: HashMap<Uuid, String>,
    /// Re-ordered ids (subset/permutation of the input).
    pub order: Vec<Uuid>,
}

#[derive(Deserialize)]
struct RawResult {
    #[serde(default)]
    reasons: HashMap<String, String>,
    #[serde(default)]
    order: Vec<String>,
}

impl Llm {
    pub fn from_config(cfg: &Config, http: reqwest::Client) -> Option<Llm> {
        if !cfg.llm_enabled {
            return None;
        }
        let Some(key) = cfg.llm_api_key.clone() else {
            tracing::warn!("LLM_ENABLED=true tetapi LLM_API_KEY kosong; LLM dimatikan");
            return None;
        };
        Some(Llm {
            http,
            provider: cfg.llm_provider,
            api_key: key,
            model: cfg.llm_model.clone(),
            base_url: cfg.llm_base_url.trim_end_matches('/').to_string(),
        })
    }

    /// Returns `None` on any error/timeout/invalid output.
    pub async fn refine(&self, ctx: &LlmContext, items: &[LlmCandidate]) -> Option<LlmResult> {
        if items.is_empty() {
            return None;
        }
        let user = json!({ "context": ctx, "candidates": items }).to_string();
        let text = self
            .complete(SYSTEM_PROMPT, &user, 700, REASON_TIMEOUT)
            .await?;
        let ids: Vec<Uuid> = items.iter().map(|i| i.menu_id).collect();
        parse_result(&text, &ids)
    }

    /// One system+user completion; `None` on any transport/HTTP/shape error or timeout.
    /// Callers must treat the text as untrusted and validate it.
    pub async fn complete(
        &self,
        system: &str,
        user: &str,
        max_tokens: u32,
        timeout: Duration,
    ) -> Option<String> {
        self.complete_with_temperature(system, user, max_tokens, 0.3, timeout)
            .await
    }

    /// One system+user completion with a custom temperature.
    pub async fn complete_with_temperature(
        &self,
        system: &str,
        user: &str,
        max_tokens: u32,
        temperature: f32,
        timeout: Duration,
    ) -> Option<String> {
        let (path, body) = build_request_with_temp(
            self.provider,
            &self.model,
            system,
            user,
            max_tokens,
            temperature,
        );
        let req = self
            .http
            .post(format!("{}{path}", self.base_url))
            .timeout(timeout)
            .json(&body);
        let req = match self.provider {
            LlmProvider::OpenAi => req.bearer_auth(&self.api_key),
            LlmProvider::Anthropic => req
                .header("x-api-key", &self.api_key)
                .header("anthropic-version", "2023-06-01"),
        };
        let resp = req
            .send()
            .await
            .map_err(|e| tracing::warn!(error = %e, "LLM request gagal"))
            .ok()?;
        if !resp.status().is_success() {
            tracing::warn!(status = %resp.status(), "LLM non-2xx");
            return None;
        }
        let v: Value = resp.json().await.ok()?;
        extract_text(self.provider, &v).map(str::to_string)
    }
}

const SYSTEM_PROMPT: &str =
    "Kamu menulis alasan singkat dan ramah (Bahasa Indonesia, maks 140 karakter) \
mengapa tiap menu cocok untuk mahasiswa dengan budget terbatas. Hanya gunakan data pada input; \
jangan menambah menu, mengubah harga/gizi, atau memberi saran medis baru. Balas HANYA JSON: \
{\"order\":[menu_id,...],\"reasons\":{menu_id:\"alasan\"}}.";

/// Request path (relative to the base URL) and JSON body for the provider's wire format.
pub fn build_request(
    provider: LlmProvider,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> (&'static str, Value) {
    build_request_with_temp(provider, model, system, user, max_tokens, 0.3)
}

pub fn build_request_with_temp(
    provider: LlmProvider,
    model: &str,
    system: &str,
    user: &str,
    max_tokens: u32,
    temperature: f32,
) -> (&'static str, Value) {
    match provider {
        LlmProvider::OpenAi => (
            "/chat/completions",
            json!({
                "model": model,
                "temperature": temperature,
                "max_tokens": max_tokens,
                "response_format": { "type": "json_object" },
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user },
                ],
            }),
        ),
        LlmProvider::Anthropic => (
            "/v1/messages",
            json!({
                "model": model,
                "temperature": temperature,
                "max_tokens": max_tokens,
                "system": system,
                "messages": [{ "role": "user", "content": user }],
            }),
        ),
    }
}

/// The assistant text inside a provider response.
pub fn extract_text(provider: LlmProvider, v: &Value) -> Option<&str> {
    match provider {
        LlmProvider::OpenAi => v.pointer("/choices/0/message/content")?.as_str(),
        LlmProvider::Anthropic => v.pointer("/content/0/text")?.as_str(),
    }
}

/// The outermost `{ ... }` slice of a model reply (models sometimes wrap JSON in prose).
pub fn json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    text.get(start..=end)
}

/// Parses and validates model output: unknown ids are dropped; empty output is `None`.
pub fn parse_result(text: &str, allowed: &[Uuid]) -> Option<LlmResult> {
    let raw: RawResult = serde_json::from_str(json_object(text)?).ok()?;
    let mut out = LlmResult::default();
    for (id, reason) in raw.reasons {
        if let Ok(id) = id.parse::<Uuid>() {
            let reason = reason.trim();
            if allowed.contains(&id) && !reason.is_empty() && reason.chars().count() <= 240 {
                out.reasons.insert(id, reason.to_string());
            }
        }
    }
    for id in raw.order {
        if let Ok(id) = id.parse::<Uuid>() {
            if allowed.contains(&id) && !out.order.contains(&id) {
                out.order.push(id);
            }
        }
    }
    (!out.reasons.is_empty() || !out.order.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_ids_not_in_input() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let rogue = Uuid::now_v7();
        let text = format!(
            "Berikut: {{\"order\":[\"{b}\",\"{rogue}\",\"{b}\"],\"reasons\":{{\"{a}\":\"Enak dan murah\",\"{rogue}\":\"x\"}}}}"
        );
        let r = parse_result(&text, &[a, b]).unwrap();
        assert_eq!(r.order, [b]);
        assert_eq!(r.reasons.len(), 1);
        assert_eq!(r.reasons[&a], "Enak dan murah");
    }

    #[test]
    fn openai_compatible_request_and_response_shapes() {
        let (path, body) = build_request(
            LlmProvider::OpenAi,
            "llama-3.3-70b-versatile",
            "sys",
            "usr",
            100,
        );
        assert_eq!(path, "/chat/completions");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "usr");
        assert_eq!(body["response_format"]["type"], "json_object");
        let resp =
            json!({"choices": [{"message": {"role": "assistant", "content": "{\"order\":[]}"}}]});
        assert_eq!(
            extract_text(LlmProvider::OpenAi, &resp),
            Some("{\"order\":[]}")
        );
        assert_eq!(extract_text(LlmProvider::Anthropic, &resp), None);
    }

    #[test]
    fn anthropic_request_and_response_shapes() {
        let (path, body) = build_request(LlmProvider::Anthropic, "m", "sys", "usr", 100);
        assert_eq!(path, "/v1/messages");
        assert_eq!(body["system"], "sys");
        let resp = json!({"content": [{"type": "text", "text": "hai"}]});
        assert_eq!(extract_text(LlmProvider::Anthropic, &resp), Some("hai"));
    }

    #[test]
    fn garbage_is_none() {
        assert!(parse_result("maaf tidak bisa", &[Uuid::now_v7()]).is_none());
        assert!(parse_result("{\"order\":[],\"reasons\":{}}", &[Uuid::now_v7()]).is_none());
    }
}
