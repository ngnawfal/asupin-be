//! Medical Guard glue: resolves menu tags from the DB and assesses menus for a user.

use std::collections::{HashMap, HashSet};

use domain::medical::{
    apply_avoid_foods, assess_estimated_menu, assess_menu, food_haystack, MenuAssessment, RuleSet,
    UserMedical,
};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

/// Tags per menu (menus without components are absent ⇒ unverified), plus the searchable text of
/// each menu when the user avoids specific foods.
pub struct MenuTags {
    tags: HashMap<Uuid, HashSet<String>>,
    /// Only loaded when `user.avoid_foods` is non-empty.
    texts: HashMap<Uuid, String>,
}

impl MenuTags {
    pub async fn load(
        state: &AppState,
        menu_ids: &[Uuid],
        user: &UserMedical,
    ) -> Result<Self, AppError> {
        let tags = db::lokamakan::menu_tags(&state.db, menu_ids).await?;
        let texts = if user.avoid_foods.is_empty() {
            HashMap::new()
        } else {
            db::lokamakan::menu_texts(&state.db, menu_ids)
                .await?
                .into_iter()
                .map(|(id, parts)| (id, food_haystack(parts.iter().map(String::as_str))))
                .collect()
        };
        Ok(Self { tags, texts })
    }

    /// `true` when the menu has component rows in `menu_components` (even if those components carry
    /// no medical warning tags).
    pub fn has_components(&self, menu_id: Uuid) -> bool {
        self.tags.contains_key(&menu_id)
    }

    /// `is_estimate` menus (auto-discovered vendors) are never reported as verified-safe.
    pub fn assess(
        &self,
        rules: &RuleSet,
        user: &UserMedical,
        menu_id: Uuid,
        is_estimate: bool,
    ) -> MenuAssessment {
        let tags = self.tags.get(&menu_id);
        let a = if is_estimate {
            assess_estimated_menu(rules, user, tags)
        } else {
            assess_menu(rules, user, tags)
        };
        match self.texts.get(&menu_id) {
            Some(text) => apply_avoid_foods(a, user, text),
            None => a,
        }
    }
}
