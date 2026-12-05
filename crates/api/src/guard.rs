//! Medical Guard glue: resolves menu tags from the DB and assesses menus for a user.

use std::collections::{HashMap, HashSet};

use domain::medical::{assess_menu, MenuAssessment, RuleSet, UserMedical};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

/// Tags per menu (menus without components are absent ⇒ unverified).
pub struct MenuTags(HashMap<Uuid, HashSet<String>>);

impl MenuTags {
    pub async fn load(state: &AppState, menu_ids: &[Uuid]) -> Result<Self, AppError> {
        Ok(Self(db::lokamakan::menu_tags(&state.db, menu_ids).await?))
    }

    pub fn assess(&self, rules: &RuleSet, user: &UserMedical, menu_id: Uuid) -> MenuAssessment {
        assess_menu(rules, user, self.0.get(&menu_id))
    }
}
