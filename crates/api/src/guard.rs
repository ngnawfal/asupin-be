//! Medical Guard glue: resolves menu tags from the DB and assesses menus for a user.

use std::collections::{HashMap, HashSet};

use domain::medical::{assess_estimated_menu, assess_menu, MenuAssessment, RuleSet, UserMedical};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

/// Tags per menu (menus without components are absent ⇒ unverified).
pub struct MenuTags(HashMap<Uuid, HashSet<String>>);

impl MenuTags {
    pub async fn load(state: &AppState, menu_ids: &[Uuid]) -> Result<Self, AppError> {
        Ok(Self(db::lokamakan::menu_tags(&state.db, menu_ids).await?))
    }

    /// `true` when the menu has component rows in `menu_components` (even if those components carry
    /// no medical warning tags).
    pub fn has_components(&self, menu_id: Uuid) -> bool {
        self.0.contains_key(&menu_id)
    }

    /// `is_estimate` menus (auto-discovered vendors) are never reported as verified-safe.
    pub fn assess(
        &self,
        rules: &RuleSet,
        user: &UserMedical,
        menu_id: Uuid,
        is_estimate: bool,
    ) -> MenuAssessment {
        let tags = self.0.get(&menu_id);
        if is_estimate {
            assess_estimated_menu(rules, user, tags)
        } else {
            assess_menu(rules, user, tags)
        }
    }
}
