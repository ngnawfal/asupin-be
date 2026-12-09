//! Lightweight HTTP client for the standalone external catalogue API (`https://grab.nawf.dev`).
//!
//! This backend delegates external restaurant, menu, and place lookups to `grab.nawf.dev`
//! using `GRAB_API_URL` and `GRAB_API_TOKEN`.

use std::sync::Arc;

use domain::coverage::{classify, default_hours, valid_coordinates, Place};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

/// Attribution shown wherever GrabFood menu/price data is rendered.
pub const ATTRIBUTION: &str = "Data menu & harga dari GrabFood.";

pub type GrabHandle = Arc<GrabClient>;

#[derive(Debug, thiserror::Error)]
pub enum GrabError {
    #[error("layanan grab.nawf.dev gagal dihubungi: {0}")]
    Transport(String),
    #[error("layanan grab.nawf.dev mengembalikan status {status}: {message}")]
    Upstream { status: u16, message: String },
    #[error("respons grab.nawf.dev tidak sesuai format: {0}")]
    Decode(String),
}

/// Authenticated client for `https://grab.nawf.dev`.
#[derive(Debug, Clone)]
pub struct GrabClient {
    http: reqwest::Client,
    base_url: String,
    api_token: Option<String>,
}

impl GrabClient {
    pub fn new(
        http: reqwest::Client,
        base_url: impl Into<String>,
        api_token: Option<String>,
    ) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        Self {
            http,
            base_url,
            api_token,
        }
    }

    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.api_token.as_deref() {
            Some(token) if !token.is_empty() => req.bearer_auth(token),
            _ => req,
        }
    }

    async fn parse_envelope<T: for<'de> Deserialize<'de>>(
        resp: reqwest::Response,
    ) -> Result<T, GrabError> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| GrabError::Transport(e.to_string()))?;
        if !status.is_success() {
            let message = serde_json::from_str::<ErrorEnvelope>(&text)
                .ok()
                .and_then(|e| e.error.map(|inner| inner.message))
                .unwrap_or_else(|| text.chars().take(200).collect());
            return Err(GrabError::Upstream {
                status: status.as_u16(),
                message,
            });
        }
        let env: SuccessEnvelope<T> =
            serde_json::from_str(&text).map_err(|e| GrabError::Decode(e.to_string()))?;
        Ok(env.data)
    }

    /// `GET /v1/search?lat=&lng=&q=&page=&page_size=`
    pub async fn search(
        &self,
        lat: f64,
        lng: f64,
        keyword: &str,
        page: u32,
        page_size: u32,
    ) -> Result<GrabSearchData, GrabError> {
        let url = format!("{}/v1/search", self.base_url);
        let resp = self
            .apply_auth(self.http.get(&url).query(&[
                ("lat", lat.to_string()),
                ("lng", lng.to_string()),
                ("q", keyword.to_string()),
                ("page", page.to_string()),
                ("page_size", page_size.to_string()),
            ]))
            .send()
            .await
            .map_err(|e| GrabError::Transport(e.to_string()))?;
        Self::parse_envelope(resp).await
    }

    /// `GET /v1/menu/{merchant_id}?lat=&lng=`
    pub async fn menu(&self, merchant_id: &str, lat: f64, lng: f64) -> Result<GrabMenu, GrabError> {
        let url = format!("{}/v1/menu/{merchant_id}", self.base_url);
        let resp = self
            .apply_auth(
                self.http
                    .get(&url)
                    .query(&[("lat", lat.to_string()), ("lng", lng.to_string())]),
            )
            .send()
            .await
            .map_err(|e| GrabError::Transport(e.to_string()))?;
        Self::parse_envelope(resp).await
    }

    /// `POST /v1/maps/discover` — fast-mode Google Maps place discovery hosted on `grab.nawf.dev`.
    pub async fn maps_discover(
        &self,
        lat: f64,
        lng: f64,
        radius_m: u32,
        queries: &[&str],
    ) -> Result<Vec<Place>, GrabError> {
        let url = format!("{}/v1/maps/discover", self.base_url);
        let body = DiscoverBody {
            lat,
            lng,
            radius_m,
            queries: queries.iter().map(|q| (*q).to_string()).collect(),
        };
        let resp = self
            .apply_auth(self.http.post(&url).json(&body))
            .send()
            .await
            .map_err(|e| GrabError::Transport(e.to_string()))?;
        let data: MapsDiscoverData = Self::parse_envelope(resp).await?;
        Ok(data
            .items
            .into_iter()
            .filter_map(RemoteMapPlace::into_place)
            .collect())
    }
}

// ---- envelopes ---------------------------------------------------------------------------------

#[derive(Deserialize)]
struct SuccessEnvelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: Option<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: String,
}

#[derive(Serialize)]
struct DiscoverBody {
    lat: f64,
    lng: f64,
    radius_m: u32,
    queries: Vec<String>,
}

// ---- shared DTOs -------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GrabDish {
    /// Grab item id (`IDITE...`).
    #[schema(example = "IDITE2020101616303183112")]
    pub id: String,
    #[schema(example = "Village Fried Rice")]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub available: bool,
    /// Regular price in whole Rupiah.
    #[schema(example = 29000)]
    pub price_idr: i64,
    #[schema(example = "Rp29.000")]
    pub price_display: String,
    /// Present when a campaign applies.
    #[serde(default)]
    #[schema(example = 23200)]
    pub discounted_price_idr: Option<i64>,
    #[serde(default)]
    #[schema(example = "Rp23.200")]
    pub discounted_price_display: Option<String>,
    /// Campaign label, e.g. `"20% off"`.
    #[serde(default)]
    pub promo: Option<String>,
    #[serde(default)]
    pub photo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GrabMerchant {
    /// Grab merchant id, e.g. `6-C2BHLXT3AKKXVX`.
    #[schema(example = "6-C2BHLXT3AKKXVX")]
    pub id: String,
    #[schema(example = "Nasi Goreng Mama Putri - Kampung Bali")]
    pub name: String,
    #[serde(default)]
    pub chain_name: String,
    #[serde(default)]
    pub branch_name: String,
    #[serde(default)]
    #[schema(example = "[\"Fried Rice\", \"Grilled Chicken\"]")]
    pub cuisine: Vec<String>,
    #[serde(default)]
    pub photo_url: Option<String>,
    #[serde(default)]
    #[schema(example = 4.8)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub reviews_count: Option<i64>,
    #[serde(default)]
    #[schema(example = 2.183)]
    pub distance_km: Option<f64>,
    #[serde(default)]
    pub is_open_now: bool,
    #[serde(default)]
    pub open_hours: Option<String>,
    #[serde(default)]
    pub eta_minutes: Option<i64>,
    #[serde(default)]
    pub eta_display: Option<String>,
    #[serde(default)]
    pub delivery_fee_idr: Option<i64>,
    #[serde(default)]
    #[schema(example = "Rp15.000")]
    pub delivery_fee_display: Option<String>,
    #[serde(default)]
    pub has_promo: bool,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lng: Option<f64>,
    #[serde(default)]
    pub dishes: Vec<GrabDish>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GrabSearchData {
    #[serde(default)]
    pub items: Vec<GrabMerchant>,
    #[serde(default)]
    #[schema(example = 974)]
    pub total_count: i64,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub attribution: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GrabMenuCategory {
    #[schema(example = "Recommended")]
    pub name: String,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub items: Vec<GrabDish>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GrabMenu {
    pub merchant_id: String,
    #[schema(example = "Nasi Goreng Dan Ayam Geprek Mama Putri - Kampung Bali")]
    pub name: String,
    #[serde(default)]
    pub cuisine: Vec<String>,
    #[serde(default)]
    pub photo_url: Option<String>,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lng: Option<f64>,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default)]
    pub reviews_count: Option<i64>,
    #[serde(default)]
    #[schema(example = "IDR")]
    pub currency: String,
    #[serde(default)]
    pub categories: Vec<GrabMenuCategory>,
    #[serde(default)]
    pub item_count: usize,
    #[serde(default)]
    pub attribution: String,
}

#[derive(Debug, Deserialize)]
struct MapsDiscoverData {
    #[serde(default)]
    items: Vec<RemoteMapPlace>,
}

#[derive(Debug, Deserialize)]
struct RemoteMapPlace {
    id: String,
    name: String,
    lat: f64,
    lng: f64,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    rating: Option<f64>,
    #[serde(default)]
    reviews_count: Option<u32>,
    #[serde(default)]
    price_range: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    photo_url: Option<String>,
    #[serde(default)]
    open_hours: Option<Value>,
    #[serde(default)]
    maps_url: Option<String>,
}

impl RemoteMapPlace {
    fn into_place(self) -> Option<Place> {
        if !valid_coordinates(self.lat, self.lng) || self.name.trim().is_empty() {
            return None;
        }
        let mut hints = self.categories.clone();
        if let Some(c) = &self.category {
            if !hints.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                hints.insert(0, c.clone());
            }
        }
        let archetype = classify(&self.name, &hints.join(", "))?;
        let mut place = Place::new(self.name, self.lat, self.lng, archetype, self.id);
        place.address = self.address;
        place.open_hours = self.open_hours.unwrap_or_else(default_hours);
        place.maps_url = self.maps_url;
        place.photo_url = self.photo_url;
        place.rating = self
            .rating
            .map(|r| r as f32)
            .filter(|r| *r > 0.0 && *r <= 5.0);
        place.reviews_count = self
            .reviews_count
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0);
        place.price_range = self.price_range;
        place.category = self.category;
        place.description = self.description;
        Some(place)
    }
}

/// Groups digits with `.` the way Indonesian prices are written: `29000` → `29.000`.
pub fn group_thousands(v: i64) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    if v < 0 {
        format!("-{out}")
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_rupiah_thousands() {
        assert_eq!(group_thousands(29000), "29.000");
        assert_eq!(group_thousands(500), "500");
        assert_eq!(group_thousands(1250000), "1.250.000");
    }

    #[test]
    fn client_trims_trailing_slash() {
        let c = GrabClient::new(reqwest::Client::new(), "https://grab.nawf.dev/", None);
        assert_eq!(c.base_url, "https://grab.nawf.dev");
    }
}
