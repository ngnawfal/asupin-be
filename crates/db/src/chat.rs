//! Persistent AI chat history and evolving companion memory per user.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{types::Json, FromRow, PgExecutor};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow)]
pub struct ChatMessageRow {
    pub id: Uuid,
    pub role: String,
    pub content: String,
    pub response: Option<Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct UserMemoryRow {
    pub user_id: Uuid,
    pub preferred_name: Option<String>,
    pub communication_tone: Option<String>,
    pub personality_notes: String,
    pub food_preferences: Json<Vec<String>>,
    pub food_dislikes: Json<Vec<String>>,
    pub lifestyle_notes: Json<Vec<String>>,
    pub emotional_context: String,
    pub summary: String,
    pub turn_count: i32,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct UserMemoryWrite {
    pub preferred_name: Option<String>,
    pub communication_tone: Option<String>,
    pub personality_notes: String,
    pub food_preferences: Vec<String>,
    pub food_dislikes: Vec<String>,
    pub lifestyle_notes: Vec<String>,
    pub emotional_context: String,
    pub summary: String,
    pub turn_count: i32,
}

/// Inserts one chat turn (`role` must be `"user"` or `"assistant"`).
pub async fn insert_message<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    role: &str,
    content: &str,
    response: Option<&Value>,
) -> Result<Uuid, sqlx::Error> {
    let id = crate::new_id();
    sqlx::query(
        "INSERT INTO ai_chat_messages (id, user_id, role, content, response)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(user_id)
    .bind(role)
    .bind(content)
    .bind(response)
    .execute(db)
    .await?;
    Ok(id)
}

/// Returns the most recent `limit` messages for a user, ordered oldest-first for display/context.
pub async fn recent_messages<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    limit: i64,
) -> Result<Vec<ChatMessageRow>, sqlx::Error> {
    let mut rows: Vec<ChatMessageRow> = sqlx::query_as(
        "SELECT id, role, content, response, created_at
         FROM ai_chat_messages
         WHERE user_id = $1
         ORDER BY created_at DESC, id DESC
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(db)
    .await?;
    rows.reverse();
    Ok(rows)
}

/// Deletes all chat messages for a user.
pub async fn clear_messages<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let res = sqlx::query("DELETE FROM ai_chat_messages WHERE user_id = $1")
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}

/// Loads the user's evolving AI companion memory, if any exists.
pub async fn get_memory<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<UserMemoryRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT user_id, preferred_name, communication_tone, personality_notes,
                food_preferences, food_dislikes, lifestyle_notes,
                emotional_context, summary, turn_count, updated_at
         FROM ai_user_memory
         WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
}

/// Inserts or updates the user's evolving AI companion memory.
pub async fn upsert_memory<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    m: &UserMemoryWrite,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ai_user_memory (
            user_id, preferred_name, communication_tone, personality_notes,
            food_preferences, food_dislikes, lifestyle_notes,
            emotional_context, summary, turn_count, updated_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())
         ON CONFLICT (user_id) DO UPDATE SET
            preferred_name     = EXCLUDED.preferred_name,
            communication_tone = EXCLUDED.communication_tone,
            personality_notes  = EXCLUDED.personality_notes,
            food_preferences   = EXCLUDED.food_preferences,
            food_dislikes      = EXCLUDED.food_dislikes,
            lifestyle_notes    = EXCLUDED.lifestyle_notes,
            emotional_context  = EXCLUDED.emotional_context,
            summary            = EXCLUDED.summary,
            turn_count         = EXCLUDED.turn_count,
            updated_at         = now()",
    )
    .bind(user_id)
    .bind(&m.preferred_name)
    .bind(&m.communication_tone)
    .bind(&m.personality_notes)
    .bind(Json(&m.food_preferences))
    .bind(Json(&m.food_dislikes))
    .bind(Json(&m.lifestyle_notes))
    .bind(&m.emotional_context)
    .bind(&m.summary)
    .bind(m.turn_count)
    .execute(db)
    .await?;
    Ok(())
}

/// Deletes the user's learned AI companion memory.
pub async fn clear_memory<'e>(db: impl PgExecutor<'e>, user_id: Uuid) -> Result<u64, sqlx::Error> {
    let res = sqlx::query("DELETE FROM ai_user_memory WHERE user_id = $1")
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(res.rows_affected())
}
