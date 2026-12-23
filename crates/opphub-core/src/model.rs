//! The normalized domain model: opportunity kinds, the record itself,
//! URL identity, and the user profile that feeds the ranker.

use std::collections::{BTreeMap, BTreeSet};

use civil_date::CivilDate;
use typedids::TypedId;
use url::Url;

use crate::date::Ymd;

/// Typed identifier for one opportunity record (dogfooded `typedids`,
/// ADR-0009).
#[derive(
    TypedId,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct OpportunityId(#[serde(with = "typedids::uuid::serde::hyphenated")] uuid::Uuid);

/// The seven opportunity families opphub aggregates (REQ-OPP-001).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A permanent or fixed-term job.
    Job,
    /// A student internship / placement.
    Internship,
    /// A bank spring week (first-year insight programme).
    SpringWeek,
    /// A standard apprenticeship.
    Apprenticeship,
    /// An apprenticeship that also awards a degree.
    DegreeApprenticeship,
    /// A university degree course.
    Degree,
    /// A hackathon.
    Hackathon,
}

impl Kind {
    /// All kinds, in stable order (`BTreeSet` ordering: alphabetical by
    /// variant name as serialized). REQ-OPP-001.
    pub const ALL: [Kind; 7] = [
        Kind::Apprenticeship,
        Kind::Degree,
        Kind::DegreeApprenticeship,
        Kind::Hackathon,
        Kind::Internship,
        Kind::Job,
        Kind::SpringWeek,
    ];

    /// The `snake_case` name used in configs and state files.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Job => "job",
            Kind::Internship => "internship",
            Kind::SpringWeek => "spring_week",
            Kind::Apprenticeship => "apprenticeship",
            Kind::DegreeApprenticeship => "degree_apprenticeship",
            Kind::Degree => "degree",
            Kind::Hackathon => "hackathon",
        }
    }
}

/// Query params stripped when normalizing URLs for identity. Tracking
/// params must not make the same posting look like two records.
const TRACKING_PREFIXES: [&str; 4] = ["utm_", "ref", "source", "fbclid"];

/// One aggregated opportunity, normalized across sources (ADR-0010).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Opportunity {
    /// Ingest-time identifier (uuid v7 via `typedids`).
    pub id: OpportunityId,
    /// Which of the seven families this belongs to.
    pub kind: Kind,
    /// Title as the source states it (HTML-unescaped).
    pub title: String,
    /// Offering organisation, when the source has it.
    pub org: Option<String>,
    /// Canonical URL (normalized; see [`identity_key`]).
    pub url: String,
    /// Free-text location (`"Glasgow"`, `"London / hybrid"`, `"Remote"`).
    pub location: Option<String>,
    /// Short description or snippet.
    pub description: Option<String>,
    /// Normalized lowercase tags.
    pub tags: BTreeSet<String>,
    /// Date applications open, when known.
    pub opens_on: Option<Ymd>,
    /// Application deadline, when known.
    pub closes_on: Option<Ymd>,
    /// Programme/course start date, when known.
    pub starts_on: Option<Ymd>,
    /// Which configured source produced this (`SourceConfig::id`).
    pub source_id: String,
    /// The scrape day that last saw this record.
    pub seen_on: Ymd,
}

impl Opportunity {
    /// Deadline as a `CivilDate`, when present and valid.
    #[must_use]
    pub fn closes(&self) -> Option<CivilDate> {
        CivilDate::try_from(self.closes_on?).ok()
    }

    /// Programme start as a `CivilDate`, when present and valid.
    #[must_use]
    pub fn starts(&self) -> Option<CivilDate> {
        CivilDate::try_from(self.starts_on?).ok()
    }

    /// Opens date as a `CivilDate`, when present and valid.
    #[must_use]
    pub fn opens(&self) -> Option<CivilDate> {
        CivilDate::try_from(self.opens_on?).ok()
    }

    /// Last-seen date as a `CivilDate`, when valid.
    #[must_use]
    pub fn seen(&self) -> Option<CivilDate> {
        CivilDate::try_from(self.seen_on).ok()
    }

    /// Domain date sanity (REQ-OPP-011): when both `opens_on` and
    /// `closes_on` are known, closing before opening is impossible —
    /// such records are quarantined by adapters, never stored. Expired
    /// deadlines are *not* insane (they rank at zero); only impossible
    /// orderings are.
    #[must_use]
    pub fn dates_sane(&self) -> bool {
        match (self.opens(), self.closes()) {
            (Some(opens), Some(closes)) => closes.to_days() >= opens.to_days(),
            _ => true,
        }
    }
}

/// Stable identity for dedupe: `"<kind>|<normalized-url>"` (REQ-OPP-004).
///
/// Normalization lowercases scheme and host, drops the fragment, and
/// strips tracking query params, so `…/job?id=1&utm_source=x` and
/// `…/job?id=1` are one record. Unparseable URLs keep their raw text
/// (total function — identity never fails).
#[must_use]
pub fn identity_key(kind: Kind, raw_url: &str) -> String {
    format!("{}|{}", kind.as_str(), normalize_url(raw_url))
}

/// Normalize a URL for identity comparison (see [`identity_key`]).
#[must_use]
pub fn normalize_url(raw: &str) -> String {
    let Ok(mut parsed) = Url::parse(raw) else {
        return raw.trim().to_string();
    };
    parsed.set_fragment(None);
    // Filter tracking params: read, filter, clear, re-extend (the
    // serializer API is append-only, so filtering goes through an
    // intermediate list). An emptied query must be REMOVED, not left
    // as an empty "?" — otherwise `…/v/1?utm=x` would never collapse
    // with `…/v/1` (REQ-OPP-004 regression caught by the corpus test).
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !TRACKING_PREFIXES
                .iter()
                .any(|p| k == *p || (p.ends_with('_') && k.starts_with(p)))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(kept);
    }
    // Trailing slash: `…/v/1` and `…/v/1/` are the same posting on
    // every careers site (RFC-legal distinct URLs, wasteful distinct
    // identities). Root path "/" is left alone.
    {
        let path = parsed.path().to_string();
        if path.len() > 1 && path.ends_with('/') {
            parsed.set_path(path.trim_end_matches('/'));
        }
    }
    parsed.to_string()
}

/// The user profile the ranker scores against (REQ-OPP-005).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    /// Interest/skill keywords, lowercase; matched against title and tags.
    #[serde(default)]
    pub skills: BTreeSet<String>,
    /// Preferred locations, matched case-insensitively; `"Remote"`
    /// matches any location containing "remote".
    #[serde(default)]
    pub locations: Vec<String>,
    /// Per-kind priority 1 (lowest) ..= 9 (highest); unmapped kinds
    /// score neutral.
    #[serde(default)]
    pub kind_priorities: BTreeMap<Kind, u8>,
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        clippy::default_trait_access,
        clippy::field_reassign_with_default,
        clippy::indexing_slicing
    )]
    use super::*;
    use crate::store::ymd_of;

    #[test]
    fn all_kinds_are_documented_and_named() {
        assert_eq!(Kind::ALL.len(), 7);
        for k in Kind::ALL {
            assert_ne!(k.as_str(), "");
        }
        assert_eq!(Kind::SpringWeek.as_str(), "spring_week");
    }

    #[test]
    fn kind_serde_is_snake_case_string() {
        let json = serde_json::to_string(&Kind::DegreeApprenticeship);
        assert_eq!(json.unwrap(), "\"degree_apprenticeship\"");
    }

    #[test]
    fn identity_collapses_tracking_urls() {
        let a = identity_key(
            Kind::Job,
            "HTTPS://Jobs.example.com/v/1?utm_source=x&id=1#top",
        );
        let b = identity_key(Kind::Job, "https://jobs.example.com/v/1?id=1");
        assert_eq!(a, b);
        let c = identity_key(Kind::Hackathon, "https://jobs.example.com/v/1?id=1");
        assert_ne!(c, a); // kind separates identities
    }

    #[test]
    fn identity_is_total_on_garbage_urls() {
        let k = identity_key(Kind::Job, "   not a url   ");
        assert!(k.starts_with("job|not a url"));
    }

    /// Dedupe regression corpus (roadmap #35): pairs that MUST
    /// collapse to one identity, and pairs that MUST stay distinct.
    #[test]
    fn dedupe_corpus() {
        let collapse = [
            (
                "https://jobs.example.com/v/1?utm_source=twitter",
                "https://jobs.example.com/v/1",
            ),
            (
                "HTTPS://JOBS.EXAMPLE.COM/v/1#top",
                "https://jobs.example.com/v/1",
            ),
            (
                "https://jobs.example.com/v/1?fbclid=abc",
                "https://jobs.example.com/v/1?ref=x",
            ),
            (
                "https://jobs.example.com/v/1",
                "https://jobs.example.com/v/1/",
            ),
        ];
        for (a, b) in collapse {
            assert_eq!(
                identity_key(Kind::Job, a),
                identity_key(Kind::Job, b),
                "must collapse: {a} vs {b}"
            );
        }
        let distinct = [
            (
                "https://jobs.example.com/v/1",
                "https://jobs.example.com/v/2",
            ),
            (
                "https://jobs.example.com/v/1?id=1",
                "https://jobs.example.com/v/1?id=2",
            ),
            (
                "https://jobs.example.com/v/1",
                "https://other.example.com/v/1",
            ),
        ];
        for (a, b) in distinct {
            assert_ne!(
                identity_key(Kind::Job, a),
                identity_key(Kind::Job, b),
                "must stay distinct: {a} vs {b}"
            );
        }
        // Kind separates: same URL, different family.
        assert_ne!(
            identity_key(Kind::Job, "https://x/1"),
            identity_key(Kind::Internship, "https://x/1")
        );
    }

    #[test]
    fn dates_sane_rejects_only_impossible_orderings() {
        fn bare(opens: Option<Ymd>, closes: Option<Ymd>) -> Opportunity {
            Opportunity {
                id: OpportunityId::new(typedids::uuid::Uuid::from_u128(9)),
                kind: Kind::Job,
                title: "X".to_string(),
                org: None,
                url: "https://x/9".to_string(),
                location: None,
                description: None,
                tags: BTreeSet::default(),
                opens_on: opens,
                closes_on: closes,
                starts_on: None,
                source_id: "t".to_string(),
                seen_on: Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
            }
        }
        assert!(bare(None, None).dates_sane()); // no dates: sane
        assert!(bare(Some(ymd_of(2027, 1, 1)), Some(ymd_of(2027, 2, 1))).dates_sane());
        assert!(!bare(Some(ymd_of(2027, 1, 1)), Some(ymd_of(2026, 1, 1))).dates_sane());
        assert!(bare(None, Some(ymd_of(2026, 1, 1))).dates_sane()); // expired-only: sane
    }
}
