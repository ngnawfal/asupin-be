//! Micro-nutrition education (SCR-08).

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    ctx,
    error::AppError,
    response::{ok, ApiResponse, ApiResult},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_tips))
        .routes(routes!(add_bookmark, remove_bookmark))
        .routes(routes!(list_bookmarks))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct TipsQuery {
    /// e.g. `warteg_hacks`, `maag_gerd`, `diet_hemat`.
    pub category: Option<String>,
    /// 1–50, default 10.
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TipDto {
    pub id: Uuid,
    pub category: String,
    pub title: String,
    /// Markdown.
    pub body_md: String,
    pub read_seconds: i32,
    pub bookmarked: bool,
    /// Higher = more relevant to the caller's conditions/goal.
    pub relevance: i32,
}

impl From<db::education::TipRow> for TipDto {
    fn from(t: db::education::TipRow) -> Self {
        Self {
            id: t.id,
            category: t.category,
            title: t.title,
            body_md: t.body_md,
            read_seconds: t.read_seconds,
            bookmarked: t.bookmarked,
            relevance: t.relevance,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TipsData {
    pub items: Vec<TipDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BookmarksData {
    pub items: Vec<TipDto>,
}

/// Personalised tips (conditions +2, goal +1, newest first).
#[utoipa::path(
    get, path = "/education/tips", tag = "education", security(("bearer" = [])),
    params(TipsQuery),
    responses((status = 200, description = "Tips", body = ApiResponse<TipsData>))
)]
async fn list_tips(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<TipsQuery>,
) -> ApiResult<TipsData> {
    let limit = q.limit.unwrap_or(10);
    if !(1..=50).contains(&limit) {
        return Err(AppError::field("limit", "harus 1–50"));
    }
    let offset: i64 = match q.cursor.as_deref() {
        None => 0,
        Some(c) => URL_SAFE_NO_PAD
            .decode(c)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .and_then(|s| s.parse().ok())
            .filter(|o: &i64| *o >= 0)
            .ok_or_else(|| AppError::field("cursor", "tidak valid"))?,
    };
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let mut rows = db::education::list_tips(
        &state.db,
        user.id,
        &uctx.medical.conditions,
        uctx.profile.goal.as_str(),
        q.category.as_deref(),
        limit + 1,
        offset,
    )
    .await?;
    let next_cursor =
        (rows.len() as i64 > limit).then(|| URL_SAFE_NO_PAD.encode((offset + limit).to_string()));
    rows.truncate(limit as usize);
    ok(TipsData {
        items: rows.into_iter().map(TipDto::from).collect(),
        next_cursor,
    })
}

/// Bookmark a tip (idempotent).
#[utoipa::path(
    post, path = "/education/tips/{id}/bookmark", tag = "education", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Tip id")),
    responses((status = 204, description = "Bookmarked"), (status = 404, description = "Unknown tip", body = crate::error::ErrorBody))
)]
async fn add_bookmark(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if !db::education::tip_exists(&state.db, id).await? {
        return Err(AppError::NotFound("Tips"));
    }
    db::education::add_bookmark(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Remove a bookmark (idempotent).
#[utoipa::path(
    delete, path = "/education/tips/{id}/bookmark", tag = "education", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Tip id")),
    responses((status = 204, description = "Removed"))
)]
async fn remove_bookmark(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    db::education::remove_bookmark(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Bookmarked tips, newest bookmark first.
#[utoipa::path(
    get, path = "/education/bookmarks", tag = "education", security(("bearer" = [])),
    responses((status = 200, description = "Bookmarks", body = ApiResponse<BookmarksData>))
)]
async fn list_bookmarks(State(state): State<AppState>, user: AuthUser) -> ApiResult<BookmarksData> {
    let uctx = ctx::load_user_ctx(&state, user.id).await?;
    let rows = db::education::bookmarked_tips(
        &state.db,
        user.id,
        &uctx.medical.conditions,
        uctx.profile.goal.as_str(),
    )
    .await?;
    ok(BookmarksData {
        items: rows.into_iter().map(TipDto::from).collect(),
    })
}
