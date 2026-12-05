//! Master/reference data: medical conditions, allergens and Medical Guard rules.

use domain::medical::{GuardAction, GuardRule, RuleSet};
use serde::Serialize;
use sqlx::{FromRow, PgExecutor};

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct CodeLabel {
    pub code: String,
    pub label: String,
}

pub async fn medical_conditions<'e>(
    db: impl PgExecutor<'e>,
) -> Result<Vec<CodeLabel>, sqlx::Error> {
    sqlx::query_as("SELECT code, label FROM medical_conditions ORDER BY sort_order, code")
        .fetch_all(db)
        .await
}

pub async fn allergens<'e>(db: impl PgExecutor<'e>) -> Result<Vec<CodeLabel>, sqlx::Error> {
    sqlx::query_as("SELECT code, label FROM allergens ORDER BY sort_order, code")
        .fetch_all(db)
        .await
}

/// Codes from `codes` that do not exist in `medical_conditions`.
pub async fn unknown_conditions<'e>(
    db: impl PgExecutor<'e>,
    codes: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT c FROM unnest($1::text[]) AS c WHERE c NOT IN (SELECT code FROM medical_conditions)",
    )
    .bind(codes)
    .fetch_all(db)
    .await
}

/// Codes from `codes` that do not exist in `allergens`.
pub async fn unknown_allergens<'e>(
    db: impl PgExecutor<'e>,
    codes: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT c FROM unnest($1::text[]) AS c WHERE c NOT IN (SELECT code FROM allergens)",
    )
    .bind(codes)
    .fetch_all(db)
    .await
}

#[derive(FromRow)]
struct RuleRow {
    condition_code: Option<String>,
    allergen_code: Option<String>,
    tag_code: String,
    action: String,
    penalty: f32,
    rule_key: String,
    message_id: String,
}

/// Loads every Medical Guard rule (deterministic order by id).
pub async fn load_rules<'e>(db: impl PgExecutor<'e>) -> Result<RuleSet, sqlx::Error> {
    let rows: Vec<RuleRow> = sqlx::query_as(
        "SELECT condition_code, allergen_code, tag_code, action::text AS action, penalty,
                rule_key, message_id
         FROM guard_rules ORDER BY id",
    )
    .fetch_all(db)
    .await?;
    let rules = rows
        .into_iter()
        .filter_map(|r| {
            Some(GuardRule {
                condition: r.condition_code,
                allergen: r.allergen_code,
                tag: r.tag_code,
                action: r.action.parse::<GuardAction>().ok()?,
                penalty: r.penalty,
                rule_key: r.rule_key,
                message: r.message_id,
            })
        })
        .collect();
    Ok(RuleSet::new(rules))
}
