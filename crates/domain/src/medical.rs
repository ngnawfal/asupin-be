//! Medical Guard: deterministic, auditable rule engine (plan §6).
//!
//! Rules map a user condition/allergen plus a food tag to an action. The engine is pure; the
//! caller loads [`RuleSet`] from the database and resolves the tags of each food/menu.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const DISCLAIMER: &str = "Informasi ini bukan pengganti saran dokter atau ahli gizi.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardAction {
    /// Hard filter: the item is unsafe for this user.
    Exclude,
    /// Lower the recommendation score and show a warning.
    Penalize,
    /// Show a warning only.
    Warn,
}

impl std::str::FromStr for GuardAction {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "exclude" => Ok(Self::Exclude),
            "penalize" => Ok(Self::Penalize),
            "warn" => Ok(Self::Warn),
            other => Err(format!("guard_action tidak dikenal: {other}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GuardRule {
    /// Medical condition code (`gerd`, ...). Exactly one of `condition`/`allergen` is set.
    pub condition: Option<String>,
    /// Allergen code (`peanut`, ...). Allergen rules are always [`GuardAction::Exclude`].
    pub allergen: Option<String>,
    pub tag: String,
    pub action: GuardAction,
    pub penalty: f32,
    pub rule_key: String,
    pub message: String,
}

impl GuardRule {
    /// The condition or allergen code this rule belongs to.
    pub fn source(&self) -> &str {
        self.condition
            .as_deref()
            .or(self.allergen.as_deref())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuleSet {
    rules: Vec<GuardRule>,
}

impl RuleSet {
    pub fn new(rules: Vec<GuardRule>) -> Self {
        Self { rules }
    }
    pub fn rules(&self) -> &[GuardRule] {
        &self.rules
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserMedical {
    pub conditions: Vec<String>,
    pub allergens: Vec<String>,
    /// Foods/ingredients the user typed in themselves ("udang", "santan"), already normalised by
    /// [`normalize_food_keyword`]. Matched by whole words against the menu name and its components.
    pub avoid_foods: Vec<String>,
}

/// Most free-text foods a user may list.
pub const MAX_AVOID_FOODS: usize = 15;

/// Normalises one user-typed food/ingredient: lowercase, letters/digits/spaces only, single
/// spaces, 2–30 characters. `None` when nothing usable is left.
pub fn normalize_food_keyword(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase();
    let word = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let len = word.chars().count();
    (2..=30).contains(&len).then_some(word)
}

/// Lowercased text of a menu (name plus ingredient names) padded for whole-word matching.
pub fn food_haystack<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::from(" ");
    for part in parts {
        for c in part.chars() {
            out.extend(if c.is_alphanumeric() {
                c.to_lowercase().collect::<Vec<_>>()
            } else {
                vec![' ']
            });
        }
        out.push(' ');
    }
    let words = out.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(" {words} ")
}

/// Marks a menu as excluded when its text (see [`food_haystack`]) contains a food the user avoids.
pub fn apply_avoid_foods(
    mut a: MenuAssessment,
    user: &UserMedical,
    haystack: &str,
) -> MenuAssessment {
    let hit = user
        .avoid_foods
        .iter()
        .find(|kw| haystack.contains(&format!(" {kw} ")));
    if let Some(kw) = hit {
        a.medical_safe = Some(false);
        a.warnings.push(GuardWarning {
            condition: "avoid_food".into(),
            rule_key: "avoid_food".into(),
            message: format!("Mengandung {kw}, yang kamu tandai untuk dihindari."),
            action: GuardAction::Exclude,
        });
    }
    a
}

impl UserMedical {
    fn applies(&self, rule: &GuardRule) -> bool {
        match (&rule.condition, &rule.allergen) {
            (Some(c), _) => self.conditions.iter().any(|x| x == c),
            (None, Some(a)) => self.allergens.iter().any(|x| x == a),
            (None, None) => false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.conditions.is_empty() && self.allergens.is_empty() && self.avoid_foods.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardWarning {
    /// Condition or allergen code that triggered the rule.
    pub condition: String,
    pub rule_key: String,
    pub message: String,
    pub action: GuardAction,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuardVerdict {
    /// `false` when any `exclude` rule matched.
    pub safe: bool,
    /// Total penalty from `penalize` rules, clamped to `0..=1`.
    pub penalty: f32,
    pub warnings: Vec<GuardWarning>,
}

/// Evaluates a food whose tags are known.
pub fn evaluate(rules: &RuleSet, user: &UserMedical, item_tags: &HashSet<String>) -> GuardVerdict {
    let mut safe = true;
    let mut penalty = 0.0_f32;
    let mut warnings = Vec::new();
    for rule in rules.rules() {
        if !user.applies(rule) || !item_tags.contains(&rule.tag) {
            continue;
        }
        match rule.action {
            GuardAction::Exclude => safe = false,
            GuardAction::Penalize => penalty += rule.penalty,
            GuardAction::Warn => {}
        }
        warnings.push(GuardWarning {
            condition: rule.source().to_string(),
            rule_key: rule.rule_key.clone(),
            message: rule.message.clone(),
            action: rule.action,
        });
    }
    GuardVerdict {
        safe,
        penalty: penalty.clamp(0.0, 1.0),
        warnings,
    }
}

/// Medical assessment for a menu. `medical_safe` is tri-state: `None` means *unverified*.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MenuAssessment {
    pub medical_safe: Option<bool>,
    pub penalty: f32,
    pub warnings: Vec<GuardWarning>,
}

impl MenuAssessment {
    /// Hard-excluded for this user.
    pub fn is_excluded(&self) -> bool {
        self.medical_safe == Some(false)
    }
}

/// Evaluates a menu. `tags` is `None` when the menu has no components (data incomplete); the
/// result is then unverified (`medical_safe: None`) unless the user has no medical profile, in
/// which case there is nothing to verify.
pub fn assess_menu(
    rules: &RuleSet,
    user: &UserMedical,
    tags: Option<&HashSet<String>>,
) -> MenuAssessment {
    match tags {
        Some(tags) => {
            let v = evaluate(rules, user, tags);
            MenuAssessment {
                medical_safe: Some(v.safe),
                penalty: v.penalty,
                warnings: v.warnings,
            }
        }
        None if user.is_empty() => MenuAssessment {
            medical_safe: Some(true),
            penalty: 0.0,
            warnings: Vec::new(),
        },
        None => MenuAssessment {
            medical_safe: None,
            penalty: 0.0,
            warnings: Vec::new(),
        },
    }
}

/// Assessment for an **estimated** menu (composition and price are a guess for the vendor type).
///
/// Never `medical_safe: true`: tag rules still apply (an excluded tag stays excluded, penalties and
/// warnings are kept), but the result is `None` (unverified). Users with allergies additionally get
/// a warning to confirm with the seller, because the real dish may contain the allergen.
pub fn assess_estimated_menu(
    rules: &RuleSet,
    user: &UserMedical,
    tags: Option<&HashSet<String>>,
) -> MenuAssessment {
    let base = assess_menu(rules, user, tags);
    if base.is_excluded() {
        return base;
    }
    let mut warnings = base.warnings;
    let avoid: Vec<&str> = user
        .allergens
        .iter()
        .map(|a| allergen_label(a))
        .chain(user.avoid_foods.iter().map(String::as_str))
        .collect();
    if !avoid.is_empty() {
        warnings.push(GuardWarning {
            condition: user
                .allergens
                .first()
                .cloned()
                .unwrap_or_else(|| "avoid_food".into()),
            rule_key: "estimate_allergy_check".into(),
            message: format!(
                "Menu ini perkiraan. Pastikan ke penjual bahwa tidak mengandung {}.",
                avoid.join(", ")
            ),
            action: GuardAction::Warn,
        });
    }
    MenuAssessment {
        medical_safe: None,
        penalty: base.penalty,
        warnings,
    }
}

/// Indonesian name of an allergen code for user-facing text; unknown codes are shown as stored.
fn allergen_label(code: &str) -> &str {
    match code {
        "peanut" => "kacang",
        "seafood" => "seafood",
        "egg" => "telur",
        "milk" => "susu",
        other => other,
    }
}

/// Rule keys currently active for the user (deduplicated, stable order of the rule list).
pub fn active_rule_keys(rules: &RuleSet, user: &UserMedical) -> Vec<String> {
    let mut seen = HashSet::new();
    rules
        .rules()
        .iter()
        .filter(|r| user.applies(r))
        .filter(|r| seen.insert(r.rule_key.as_str()))
        .map(|r| r.rule_key.clone())
        .collect()
}

/// Display badge such as "Aman Maag" for a condition code, if the app has one.
pub fn safe_badge(condition_code: &str) -> Option<&'static str> {
    match condition_code {
        "gerd" => Some("Aman Maag"),
        "diabetes" => Some("Aman Diabetes"),
        "hypertension" => Some("Aman Hipertensi"),
        "high_cholesterol" => Some("Aman Kolesterol"),
        "gout" => Some("Aman Asam Urat"),
        "heart_disease" => Some("Aman Jantung"),
        "kidney_disease" => Some("Aman Ginjal"),
        "fatty_liver" => Some("Aman Hati"),
        "ibs" => Some("Aman IBS"),
        "lactose_intolerance" => Some("Bebas Laktosa"),
        _ => None,
    }
}

/// Badges for every condition of the user that triggered no warning on a verified-safe menu.
pub fn safe_badges(user: &UserMedical, assessment: &MenuAssessment) -> Vec<&'static str> {
    if assessment.medical_safe != Some(true) {
        return Vec::new();
    }
    user.conditions
        .iter()
        .filter(|c| !assessment.warnings.iter().any(|w| &w.condition == *c))
        .filter_map(|c| safe_badge(c))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(
        cond: Option<&str>,
        allergen: Option<&str>,
        tag: &str,
        action: GuardAction,
        penalty: f32,
        key: &str,
    ) -> GuardRule {
        GuardRule {
            condition: cond.map(String::from),
            allergen: allergen.map(String::from),
            tag: tag.into(),
            action,
            penalty,
            rule_key: key.into(),
            message: format!("msg {key}"),
        }
    }

    fn ruleset() -> RuleSet {
        RuleSet::new(vec![
            rule(
                Some("gerd"),
                None,
                "spicy",
                GuardAction::Penalize,
                0.6,
                "avoid_spicy",
            ),
            rule(
                Some("gerd"),
                None,
                "fried",
                GuardAction::Penalize,
                0.2,
                "limit_fried",
            ),
            rule(
                Some("diabetes"),
                None,
                "high_sugar",
                GuardAction::Exclude,
                0.0,
                "avoid_high_sugar",
            ),
            rule(
                None,
                Some("peanut"),
                "contains_peanut",
                GuardAction::Exclude,
                0.0,
                "exclude_peanut",
            ),
        ])
    }

    fn tags(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn user(conditions: &[&str], allergens: &[&str]) -> UserMedical {
        UserMedical {
            avoid_foods: Vec::new(),
            conditions: conditions.iter().map(|s| s.to_string()).collect(),
            allergens: allergens.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn gerd_with_spicy_warns_and_penalizes_but_stays_safe() {
        let v = evaluate(
            &ruleset(),
            &user(&["gerd"], &[]),
            &tags(&["spicy", "fried"]),
        );
        assert!(v.safe);
        assert!((v.penalty - 0.8).abs() < 1e-6);
        assert_eq!(v.warnings.len(), 2);
        assert_eq!(v.warnings[0].rule_key, "avoid_spicy");
        assert_eq!(v.warnings[0].condition, "gerd");
    }

    #[test]
    fn peanut_allergy_excludes() {
        let v = evaluate(
            &ruleset(),
            &user(&[], &["peanut"]),
            &tags(&["contains_peanut"]),
        );
        assert!(!v.safe);
    }

    #[test]
    fn rules_for_other_users_do_not_apply() {
        let v = evaluate(
            &ruleset(),
            &user(&["diabetes"], &[]),
            &tags(&["spicy", "contains_peanut"]),
        );
        assert!(v.safe);
        assert!(v.warnings.is_empty());
        assert_eq!(v.penalty, 0.0);
    }

    #[test]
    fn penalty_is_clamped() {
        let rs = RuleSet::new(vec![
            rule(Some("gerd"), None, "a", GuardAction::Penalize, 0.7, "a"),
            rule(Some("gerd"), None, "b", GuardAction::Penalize, 0.7, "b"),
        ]);
        let v = evaluate(&rs, &user(&["gerd"], &[]), &tags(&["a", "b"]));
        assert_eq!(v.penalty, 1.0);
    }

    #[test]
    fn menu_without_components_is_unverified_not_safe() {
        let a = assess_menu(&ruleset(), &user(&["gerd"], &[]), None);
        assert_eq!(a.medical_safe, None);
        assert!(!a.is_excluded());
        // nothing to verify for a user without a medical profile
        let a = assess_menu(&ruleset(), &user(&[], &[]), None);
        assert_eq!(a.medical_safe, Some(true));
    }

    #[test]
    fn active_keys_are_deduplicated_and_user_specific() {
        let keys = active_rule_keys(&ruleset(), &user(&["gerd"], &["peanut"]));
        assert_eq!(keys, ["avoid_spicy", "limit_fried", "exclude_peanut"]);
    }

    #[test]
    fn estimated_menus_are_never_safe_and_allergy_users_must_confirm() {
        let rs = ruleset();
        let clean = tags(&[]);
        let a = assess_estimated_menu(&rs, &user(&["gerd"], &[]), Some(&clean));
        assert_eq!(a.medical_safe, None);
        assert!(a.warnings.is_empty());
        let a = assess_estimated_menu(&rs, &user(&["gerd"], &["peanut"]), Some(&clean));
        assert_eq!(a.medical_safe, None);
        assert_eq!(a.warnings[0].rule_key, "estimate_allergy_check");
        assert!(a.warnings[0].message.ends_with("tidak mengandung kacang."));
        // a tag conflict still excludes
        let a = assess_estimated_menu(
            &rs,
            &user(&[], &["peanut"]),
            Some(&tags(&["contains_peanut"])),
        );
        assert!(a.is_excluded());
        // penalties and warnings from tags are kept
        let a = assess_estimated_menu(&rs, &user(&["gerd"], &[]), Some(&tags(&["spicy"])));
        assert_eq!(a.medical_safe, None);
        assert!((a.penalty - 0.6).abs() < 1e-6);
        assert_eq!(safe_badges(&user(&["gerd"], &[]), &a).len(), 0);
    }

    #[test]
    fn badge_only_for_clean_verified_menus() {
        let u = user(&["gerd", "diabetes"], &[]);
        let clean = assess_menu(&ruleset(), &u, Some(&tags(&["fried"])));
        // gerd has a warning (fried), diabetes is clean
        assert_eq!(safe_badges(&u, &clean), ["Aman Diabetes"]);
        let unverified = assess_menu(&ruleset(), &u, None);
        assert!(safe_badges(&u, &unverified).is_empty());
    }

    #[test]
    fn avoid_foods_match_whole_words_only() {
        let u = UserMedical {
            avoid_foods: vec!["ayam".into(), "santan".into()],
            ..Default::default()
        };
        let base = || assess_menu(&ruleset(), &u, Some(&tags(&[])));
        let hit = apply_avoid_foods(base(), &u, &food_haystack(["Nasi Ayam Bakar"]));
        assert!(hit.is_excluded());
        assert_eq!(hit.warnings[0].rule_key, "avoid_food");
        assert!(hit.warnings[0].message.contains("ayam"));
        // "bayam" contains "ayam" but is a different word
        let spinach = apply_avoid_foods(base(), &u, &food_haystack(["Sayur bayam bening"]));
        assert_eq!(spinach.medical_safe, Some(true));
        // ingredient names count too, punctuation is ignored
        let curry = apply_avoid_foods(
            base(),
            &u,
            &food_haystack(["Lodeh", "Santan kelapa, segar (Coconut milk)"]),
        );
        assert!(curry.is_excluded());
    }

    #[test]
    fn food_keywords_are_normalised() {
        assert_eq!(
            normalize_food_keyword("  Udang  Rebon! "),
            Some("udang rebon".into())
        );
        assert_eq!(normalize_food_keyword("x"), None);
        assert_eq!(normalize_food_keyword("---"), None);
        assert_eq!(normalize_food_keyword(&"a".repeat(31)), None);
    }

    #[test]
    fn estimated_menu_asks_to_check_avoided_foods_with_the_seller() {
        let u = UserMedical {
            avoid_foods: vec!["udang".into()],
            ..Default::default()
        };
        let a = assess_estimated_menu(&ruleset(), &u, Some(&tags(&[])));
        assert_eq!(a.medical_safe, None);
        assert!(a.warnings[0].message.ends_with("tidak mengandung udang."));
        // an unverified menu cannot be confirmed free of the food
        assert_eq!(assess_menu(&ruleset(), &u, None).medical_safe, None);
    }
}
