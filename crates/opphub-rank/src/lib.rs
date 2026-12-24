#![forbid(unsafe_code)]
//! Deterministic, explainable ranking of opportunities against a
//! user profile (ADR-0012).
//!
//! Five additive components, each normalized to `0.0..=1.0`, scaled
//! by weights and summed. The score is never consumed by anything
//! downstream without its breakdown: every [`Scored`] record carries
//! per-component values and a one-line rationale, because a rank
//! nobody can interrogate is a rank nobody should trust
//! (REQ-OPP-005).
//!
//! Determinism contract: the same inputs produce the same order,
//! always — ordering is `total_cmp` on the total, tie-broken by
//! identity key. No clocks, no randomness, no learned state.

use civil_date::CivilDate;
use opphub_core::model::{identity_key, Opportunity, Profile};
use serde::{Deserialize, Serialize};

/// Per-component weights (all default 1.0; profiles override).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weights {
    /// Weight of deadline urgency.
    #[serde(default = "one")]
    pub deadline: f64,
    /// Weight of recency of sighting.
    #[serde(default = "one")]
    pub recency: f64,
    /// Weight of keyword/skill coverage.
    #[serde(default = "one")]
    pub keyword: f64,
    /// Weight of location match.
    #[serde(default = "one")]
    pub location: f64,
    /// Weight of the kind-priority prior.
    #[serde(default = "one")]
    pub kind_priority: f64,
}

fn one() -> f64 {
    1.0
}

impl Default for Weights {
    fn default() -> Self {
        Self {
            deadline: 1.0,
            recency: 1.0,
            keyword: 1.0,
            location: 1.0,
            kind_priority: 1.0,
        }
    }
}

impl Weights {
    /// The maximum possible total (all components at 1.0).
    #[must_use]
    pub fn max_total(&self) -> f64 {
        self.deadline + self.recency + self.keyword + self.location + self.kind_priority
    }
}

/// Algorithm parameters beyond weights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RankConfig {
    /// Component weights.
    #[serde(default)]
    pub weights: Weights,
    /// Deadline urgency reaches 0.0 this many days out (default 28).
    #[serde(default = "default_window")]
    pub urgency_window_days: u32,
    /// Recency half-life in days (default 14).
    #[serde(default = "default_half_life")]
    pub recency_half_life_days: f64,
    /// Score for records with no known deadline (default 0.25).
    #[serde(default = "default_no_deadline")]
    pub no_deadline_score: f64,
}

fn default_window() -> u32 {
    28
}

fn default_half_life() -> f64 {
    14.0
}

fn default_no_deadline() -> f64 {
    0.25
}

impl Default for RankConfig {
    fn default() -> Self {
        Self {
            weights: Weights::default(),
            urgency_window_days: default_window(),
            recency_half_life_days: default_half_life(),
            no_deadline_score: default_no_deadline(),
        }
    }
}

/// One scored component with its rationale.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentScore {
    /// Component name (`deadline`, `recency`, `keyword`, `location`,
    /// `kind_priority`).
    pub name: &'static str,
    /// Normalized raw value, `0.0..=1.0`.
    pub raw: f64,
    /// Applied weight.
    pub weight: f64,
    /// `raw * weight` — the contribution to the total.
    pub contribution: f64,
    /// One-line human rationale.
    pub note: String,
}

/// An opportunity with its computed score and breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    /// The scored record.
    pub opportunity: Opportunity,
    /// Stable identity key (`kind|url`).
    pub identity: String,
    /// Weighted total; `0.0..=weights.max_total()`.
    pub total: f64,
    /// Per-component breakdown, in fixed order.
    pub components: Vec<ComponentScore>,
}

/// Clamp to the unit interval without panicking on NaN (NaN clamps to
/// 0.0, which keeps totals finite and ordering total).
fn unit(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

/// Case-insensitive substring test.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Word-boundary keyword hit: `needle` appears in `haystack` not as a
/// substring of a larger word. Real-multilingual-data fix: "rust" is a
/// substring of French "industrie" — substring matching false-
/// positives on every French posting (caught by the remotive+arbeitnow
/// live run, 2026-12-24).
fn keyword_hit(haystack: &str, needle: &str) -> bool {
    let hay = haystack.to_lowercase();
    let needle = needle.to_lowercase();
    if needle.is_empty() {
        return false;
    }
    let mut search_from = 0usize;
    while let Some(pos) = hay[search_from..].find(&needle) {
        let start = search_from + pos;
        let end = start + needle.len();
        let before_ok = hay[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = hay[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        search_from = end;
    }
    false
}

/// Deadline urgency: 1.0 when closing today, decaying to 0.0 at
/// `urgency_window_days` out, expired and missing deadlines get fixed
/// scores (REQ-OPP-005).
#[must_use]
pub fn deadline_score(opp: &Opportunity, cfg: &RankConfig, today: CivilDate) -> (f64, String) {
    let Some(closes) = opp.closes() else {
        return (unit(cfg.no_deadline_score), "no known deadline".to_string());
    };
    let days_left = opphub_core::date::days_between(today, closes);
    if days_left < 0 {
        return (0.0, format!("expired {}d ago", -days_left));
    }
    if days_left == 0 {
        return (1.0, "closes today".to_string());
    }
    let window = f64::from(cfg.urgency_window_days.max(1));
    let raw = unit(1.0 - f64::from(u32::try_from(days_left).unwrap_or(u32::MAX)) / window);
    (raw, format!("closes in {days_left}d"))
}

/// Recency: exponential decay by `seen_on` age against the half-life.
#[must_use]
pub fn recency_score(opp: &Opportunity, cfg: &RankConfig, today: CivilDate) -> (f64, String) {
    let Some(seen) = opp.seen() else {
        return (0.0, "unknown sighting date".to_string());
    };
    let age = opphub_core::date::days_between(seen, today);
    if age <= 0 {
        return (1.0, "seen today".to_string());
    }
    let half_life = if cfg.recency_half_life_days <= 0.0 {
        1.0
    } else {
        cfg.recency_half_life_days
    };
    let raw = unit(0.5_f64.powf(f64::from(u32::try_from(age).unwrap_or(u32::MAX)) / half_life));
    (raw, format!("seen {age}d ago"))
}

/// Keyword coverage: share of profile skills found in title or tags.
#[must_use]
pub fn keyword_score(opp: &Opportunity, profile: &Profile) -> (f64, String) {
    if profile.skills.is_empty() {
        return (0.5, "no skills configured".to_string());
    }
    let mut matched = Vec::new();
    for skill in &profile.skills {
        if skill.is_empty() {
            continue;
        }
        let hit = keyword_hit(&opp.title, skill)
            || opp.tags.iter().any(|tag| keyword_hit(tag, skill))
            || opp
                .description
                .as_deref()
                .is_some_and(|d| keyword_hit(d, skill));
        if hit {
            matched.push(skill.clone());
        }
    }
    let total = profile.skills.iter().filter(|s| !s.is_empty()).count();
    if total == 0 {
        return (0.5, "no skills configured".to_string());
    }
    let raw = unit(
        f64::from(u32::try_from(matched.len()).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(total).unwrap_or(u32::MAX)),
    );
    let note = if matched.is_empty() {
        "no skill matches".to_string()
    } else {
        format!("matches {}", matched.join(", "))
    };
    (raw, note)
}

/// Location: 1.0 when any preferred location appears in the record's
/// location text; neutral when no preference is configured.
#[must_use]
pub fn location_score(opp: &Opportunity, profile: &Profile) -> (f64, String) {
    if profile.locations.is_empty() {
        return (0.5, "no location preference".to_string());
    }
    let Some(where_at) = opp.location.as_deref() else {
        return (0.25, "location unknown".to_string());
    };
    for pref in &profile.locations {
        if contains_ci(where_at, pref) {
            return (1.0, format!("in preferred {pref:?}"));
        }
    }
    (0.0, format!("outside preferences ({where_at})"))
}

/// Kind priority: mapped kinds score on a `1..=9` prior; unmapped
/// kinds score neutral.
#[must_use]
pub fn kind_priority_score(opp: &Opportunity, profile: &Profile) -> (f64, String) {
    match profile.kind_priorities.get(&opp.kind) {
        Some(&p) if (1..=9).contains(&p) => {
            let raw = unit(f64::from(p - 1) / 8.0);
            (raw, format!("{} priority {p}/9", opp.kind.as_str()))
        }
        Some(&p) => (
            unit(f64::from(p.saturating_sub(1)) / 8.0),
            format!(
                "{} priority {} (out of range, clamped)",
                opp.kind.as_str(),
                p
            ),
        ),
        None => (0.3, format!("{} unmapped in profile", opp.kind.as_str())),
    }
}

/// Score one record against a profile (REQ-OPP-005).
#[must_use]
pub fn score(opp: &Opportunity, profile: &Profile, cfg: &RankConfig, today: CivilDate) -> Scored {
    let weights = &cfg.weights;
    let parts = [
        (
            "deadline",
            deadline_score(opp, cfg, today),
            weights.deadline,
        ),
        ("recency", recency_score(opp, cfg, today), weights.recency),
        ("keyword", keyword_score(opp, profile), weights.keyword),
        ("location", location_score(opp, profile), weights.location),
        (
            "kind_priority",
            kind_priority_score(opp, profile),
            weights.kind_priority,
        ),
    ];
    let mut total = 0.0;
    let mut components = Vec::with_capacity(parts.len());
    for (name, (raw, note), weight) in parts {
        let contribution = raw * weight;
        total += contribution;
        components.push(ComponentScore {
            name,
            raw,
            weight,
            contribution,
            note,
        });
    }
    Scored {
        opportunity: opp.clone(),
        identity: identity_key(opp.kind, &opp.url),
        total,
        components,
    }
}

/// Score and sort a batch: total descending (`total_cmp` — total
/// ordering, no NaN surprises), identity ascending on ties. The
/// identity key includes the URL, so distinct postings never compare
/// equal unless they are the same posting.
#[must_use]
pub fn rank(
    opps: &[&Opportunity],
    profile: &Profile,
    cfg: &RankConfig,
    today: CivilDate,
) -> Vec<Scored> {
    let mut scored: Vec<Scored> = opps
        .iter()
        .map(|opp| score(opp, profile, cfg, today))
        .collect();
    scored.sort_by(|a, b| {
        b.total
            .total_cmp(&a.total)
            .then_with(|| a.identity.cmp(&b.identity))
    });
    scored
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        clippy::default_trait_access,
        clippy::field_reassign_with_default,
        clippy::indexing_slicing,
        clippy::assert_is_empty
    )]
    fn cd(y: i64, m: u32, d: u32) -> CivilDate {
        CivilDate::new(y, m, d).unwrap()
    }

    use super::*;
    use opphub_core::model::{Kind, OpportunityId};
    use opphub_core::store::ymd_of;
    use std::collections::BTreeSet;

    fn opp(kind: Kind, title: &str, url: &str) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(typedids::uuid::Uuid::from_u128(7)),
            kind,
            title: title.to_string(),
            org: None,
            url: url.to_string(),
            location: None,
            description: None,
            tags: BTreeSet::default(),
            opens_on: None,
            closes_on: None,
            starts_on: None,
            source_id: "t".to_string(),
            seen_on: ymd_of(2026, 12, 22),
        }
    }

    fn today() -> CivilDate {
        cd(2026, 12, 22)
    }

    fn skills_profile() -> Profile {
        let mut p = Profile::default();
        p.skills = ["rust".to_string(), "kubernetes".to_string()]
            .into_iter()
            .collect();
        p
    }

    #[test]
    fn deadline_urgency_bounded_and_explained() {
        let mut o = opp(Kind::Job, "X", "https://x/1");
        o.closes_on = Some(ymd_of(2026, 12, 22));
        let (raw, note) = deadline_score(&o, &RankConfig::default(), today());
        assert_eq!(raw, 1.0);
        assert_eq!(note, "closes today");
        o.closes_on = Some(ymd_of(2026, 11, 1));
        let (raw, note) = deadline_score(&o, &RankConfig::default(), today());
        assert_eq!(raw, 0.0);
        assert!(note.contains("expired"));
        o.closes_on = None;
        let (raw, _) = deadline_score(&o, &RankConfig::default(), today());
        assert!((raw - 0.25).abs() < 1e-9);
    }

    #[test]
    fn keyword_coverage_counts_matches() {
        let mut o = opp(Kind::Job, "Platform Engineer (Rust)", "https://x/2");
        o.tags = ["kubernetes".to_string()].into_iter().collect();
        let (raw, note) = keyword_score(&o, &skills_profile());
        assert!((raw - 1.0).abs() < 1e-9);
        assert!(note.contains("rust") && note.contains("kubernetes"));
        let (raw, _) = keyword_score(&opp(Kind::Job, "Barista", "https://x/3"), &skills_profile());
        assert_eq!(raw, 0.0);
    }

    #[test]
    fn location_prefers_configured_places() {
        let mut p = Profile::default();
        p.locations = vec!["Glasgow".to_string(), "Remote".to_string()];
        let mut o = opp(Kind::Internship, "X", "https://x/4");
        o.location = Some("Hybrid — Glasgow".to_string());
        let (raw, _) = location_score(&o, &p);
        assert_eq!(raw, 1.0);
        o.location = Some("London".to_string());
        let (raw, note) = location_score(&o, &p);
        assert_eq!(raw, 0.0);
        assert!(note.contains("London"));
        o.location = None;
        let (raw, _) = location_score(&o, &p);
        assert!((raw - 0.25).abs() < 1e-9);
    }

    #[test]
    fn keyword_matching_is_word_boundary_safe() {
        // Real-data regression: "rust" ⊂ French "industrie" must NOT
        // match (substring false-positives ranked non-Rust jobs #3 in
        // the live arbeitnow run, 2026-12-24).
        let mut o = opp(
            Kind::Job,
            "Expert Support Technique et Comptable",
            "https://x/fr",
        );
        o.description = Some("L'industrie manufacturière utilise nos outils.".to_string());
        let (raw, _) = keyword_score(&o, &skills_profile());
        assert_eq!(raw, 0.0, "industrie must not match rust");
        // Word-boundary hits still work.
        o.title = "Industrie 4.0 rust developer".to_string();
        let (raw, _) = keyword_score(&o, &skills_profile());
        assert!((raw - 0.5).abs() < 1e-9, "word-boundary rust matches");
    }

    #[test]
    fn rank_orders_desc_and_is_tie_stable() {
        let mut urgent = opp(Kind::Job, "Urgent", "https://x/a");
        urgent.closes_on = Some(ymd_of(2026, 12, 23));
        let far = opp(Kind::Job, "Far", "https://x/b");
        let opps = vec![&far, &urgent];
        let ranked = rank(&opps, &Profile::default(), &RankConfig::default(), today());
        assert_eq!(ranked.len(), 2);
        assert!(ranked[0].total > ranked[1].total);
        assert_eq!(ranked[0].opportunity.title, "Urgent");
    }

    #[test]
    fn components_carry_explanations() {
        let mut o = opp(Kind::SpringWeek, "Insight Week", "https://x/c");
        o.closes_on = Some(ymd_of(2027, 1, 5));
        let s = score(&o, &skills_profile(), &RankConfig::default(), today());
        assert_eq!(s.components.len(), 5);
        for c in &s.components {
            assert!((0.0..=1.0).contains(&c.raw));
            assert!(!c.note.is_empty());
        }
        let deadline = s.components.iter().find(|c| c.name == "deadline").unwrap();
        assert_eq!(deadline.note, "closes in 14d");
    }
}
