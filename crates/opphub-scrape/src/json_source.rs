//! Config-driven JSON-API source: dot-paths into a fetched JSON body.

use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::source::ParseReport;

fn default_page_param() -> String {
    "page".to_string()
}
use crate::transport::ScrapeError;
use opphub_core::date::{parse_date_text, Ymd};
use opphub_core::model::{Kind, Opportunity, OpportunityId};

/// Where each opportunity field lives inside one JSON item
/// (dot-separated object keys and array indices).
#[derive(Debug, Clone, Deserialize)]
pub struct JsonFieldPaths {
    /// Required: posting title.
    pub title: String,
    /// Required: posting URL.
    pub url: String,
    /// Optional: organisation.
    pub org: Option<String>,
    /// Optional: location.
    pub location: Option<String>,
    /// Optional: description / snippet.
    pub description: Option<String>,
    /// Optional: tags (JSON array of strings, or comma-separated).
    pub tags: Option<String>,
    /// Optional: applications-open date (any [`parse_date_text`] format).
    pub opens_on: Option<String>,
    /// Optional: application deadline.
    pub closes_on: Option<String>,
    /// Optional: programme/course start date.
    pub starts_on: Option<String>,
    /// Optional: classification hint (`job_types` / category / level).
    /// Refined through [`refine_kind`] against the source's fallback.
    pub kind: Option<String>,
}

/// One JSON-API source.
#[derive(Debug, Clone, Deserialize)]
pub struct JsonSource {
    /// Stable source id (`Opportunity::source_id`).
    pub id: String,
    /// Endpoint URL to fetch.
    pub url: String,
    /// The fallback kind for items this source is (refined per item
    /// via the `kind` field path when configured).
    pub kind: Kind,
    /// Request headers; values may reference the environment as
    /// `${VAR}` (expanded at scrape time — ADR-0015). Never logged,
    /// never stored in state.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Dot-path to the items array; absent means the root *is* the
    /// array.
    pub item_path: Option<String>,
    /// Paginated APIs: fetch this many pages, appending `page_param=N`
    /// per fetch (N = 1..=pages). Absent = single fetch.
    #[serde(default)]
    pub pages: Option<u32>,
    /// The page-number query parameter name (`page`, `PageNumber`, …).
    #[serde(default = "default_page_param")]
    pub page_param: String,
    /// Field mappings inside one item.
    pub fields: JsonFieldPaths,
}

/// Navigate a dot-path (`"data.jobs.0"`) through objects and arrays.
/// Total: returns `None` on any wrong shape (REQ-SEC-200).
#[must_use]
pub fn get_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(value, |acc, seg| {
        if let Ok(index) = seg.parse::<usize>() {
            acc.get(index)
        } else {
            acc.get(seg)
        }
    })
}

/// String content of a `Value` node, or `None` for non-strings.
fn value_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v?.to_string()),
        _ => None,
    }
}

/// Structural drift of a JSON source against its config (REQ-OPP-010):
/// fields the API grew that the config does not know, and configured
/// paths the API stopped returning.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriftReport {
    /// Item key → number of items carrying it.
    pub new_fields: BTreeMap<String, usize>,
    /// Configured path → number of items where it is absent.
    pub missing_paths: BTreeMap<String, usize>,
}

impl DriftReport {
    /// Whether the source matches its config exactly.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.new_fields.is_empty() && self.missing_paths.is_empty()
    }
}

/// Rule-based kind refinement (roadmap #101's rule tier): classify a
/// posting from its classification-field text and title. Keywords are
/// DE+EN market terms (Praktikum/Werkstudent/Ausbildung on arbeitnow;
/// intern/trainee/placement everywhere else). Unrecognised text keeps
/// the source's fallback kind.
#[must_use]
pub fn refine_kind(text: Option<&str>, title: &str, fallback: Kind) -> Kind {
    let mut pool = String::new();
    if let Some(t) = text {
        pool.push_str(&t.to_lowercase());
        pool.push(' ');
    }
    pool.push_str(&title.to_lowercase());
    if [
        "intern",
        "praktikum",
        "werkstudent",
        "trainee",
        "placement year",
    ]
    .iter()
    .any(|k| pool.contains(k))
    {
        return Kind::Internship;
    }
    if [
        "apprentice",
        "ausbildung",
        "azubi",
        "dual stud",
        "duales studium",
    ]
    .iter()
    .any(|k| pool.contains(k))
    {
        return Kind::Apprenticeship;
    }
    fallback
}

impl JsonSource {
    /// Compute structural drift of `items` against the configured
    /// field paths (new top-level keys, absent configured paths).
    #[must_use]
    pub fn drift(&self, items: &[Value]) -> DriftReport {
        let configured: Vec<&str> = [
            Some(self.fields.title.as_str()),
            Some(self.fields.url.as_str()),
            self.fields.org.as_deref(),
            self.fields.location.as_deref(),
            self.fields.description.as_deref(),
            self.fields.tags.as_deref(),
            self.fields.opens_on.as_deref(),
            self.fields.closes_on.as_deref(),
            self.fields.starts_on.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let roots: BTreeSet<&str> = configured
            .iter()
            .filter_map(|p| p.split('.').next())
            .collect();
        let mut report = DriftReport::default();
        for path in &configured {
            let missing = items
                .iter()
                .filter(|item| get_path(item, path).is_none())
                .count();
            if missing > 0 {
                report.missing_paths.insert((*path).to_string(), missing);
            }
        }
        for item in items {
            if let Some(map) = item.as_object() {
                for key in map.keys() {
                    if !roots.contains(key.as_str()) {
                        *report.new_fields.entry(key.clone()).or_default() += 1;
                    }
                }
            }
        }
        report
    }

    /// Parse a fetched JSON body into normalized records.
    ///
    /// `new_id` supplies ingest identifiers (uuid v7 in production,
    /// deterministic counters in tests). Items missing title or URL
    /// are skipped and counted; items with impossible date orderings
    /// are quarantined; structural drift is reported, never fatal
    /// (REQ-OPP-008/010/011).
    ///
    /// # Errors
    ///
    /// Body-level failures: unparseable JSON, item path not an array.
    pub fn parse_body(
        &self,
        body: &str,
        seen_on: Ymd,
        new_id: &mut dyn FnMut() -> OpportunityId,
    ) -> Result<ParseReport, ScrapeError> {
        let root: Value = serde_json::from_str(body)
            .map_err(|e| ScrapeError::Json(format!("{}: {e}", self.id)))?;
        let container = match &self.item_path {
            Some(p) => get_path(&root, p),
            None => Some(&root),
        };
        let items = container.and_then(Value::as_array).ok_or_else(|| {
            ScrapeError::Json(format!(
                "{}: item path {:?} is not a JSON array",
                self.id,
                self.item_path.as_deref().unwrap_or("(root)")
            ))
        })?;
        let drift = self.drift(items);
        let mut out = Vec::new();
        let mut skipped = 0usize;
        let mut quarantined = 0usize;
        for item in items {
            let Some(title) = value_string(get_path(item, &self.fields.title)) else {
                skipped += 1;
                continue;
            };
            let Some(link) = value_string(get_path(item, &self.fields.url)) else {
                skipped += 1;
                continue;
            };
            let tags = match self.fields.tags.as_deref().map(|p| get_path(item, p)) {
                Some(Some(Value::Array(vals))) => vals
                    .iter()
                    .filter_map(|v| value_string(Some(v)))
                    .map(|s| s.to_lowercase())
                    .collect(),
                Some(Some(Value::String(s))) => s
                    .split(',')
                    .map(|t| t.trim().to_lowercase())
                    .filter(|t| !t.is_empty())
                    .collect(),
                _ => BTreeSet::default(),
            };
            let date = |p: &Option<String>| {
                p.as_deref()
                    .and_then(|p| value_string(get_path(item, p)))
                    .and_then(|s| parse_date_text(&s).map(Ymd::from))
            };
            let kind_text = self
                .fields
                .kind
                .as_deref()
                .and_then(|p| value_string(get_path(item, p)));
            let kind = refine_kind(kind_text.as_deref(), &title, self.kind);
            let opp = Opportunity {
                id: new_id(),
                kind,
                title: title.trim().to_string(),
                org: self
                    .fields
                    .org
                    .as_deref()
                    .and_then(|p| value_string(get_path(item, p))),
                url: link.trim().to_string(),
                location: self
                    .fields
                    .location
                    .as_deref()
                    .and_then(|p| value_string(get_path(item, p))),
                description: self
                    .fields
                    .description
                    .as_deref()
                    .and_then(|p| value_string(get_path(item, p)))
                    .map(|d| text_kit::truncate_ellipsis(d.trim(), 280, "…")),
                tags,
                opens_on: date(&self.fields.opens_on),
                closes_on: date(&self.fields.closes_on),
                starts_on: date(&self.fields.starts_on),
                source_id: self.id.clone(),
                seen_on,
            };
            if opp.dates_sane() {
                out.push(opp);
            } else {
                quarantined += 1;
            }
        }
        let notes = drift_notes(&drift, items.len());
        Ok(ParseReport {
            items: out,
            skipped,
            quarantined,
            notes,
            error: None,
        })
    }
}

/// Drift notes: exceptions only, with denominators (REQ-OPP-010).
fn drift_notes(drift: &DriftReport, total: usize) -> Vec<String> {
    let mut notes = Vec::new();
    for (field, count) in &drift.new_fields {
        notes.push(format!(
            "drift: new field {field:?} on {count}/{total} items"
        ));
    }
    for (path, count) in &drift.missing_paths {
        notes.push(format!(
            "drift: configured path {path:?} absent on {count}/{total} items"
        ));
    }
    notes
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

    fn source(item_path: Option<&str>) -> JsonSource {
        JsonSource {
            id: "acme".to_string(),
            url: "https://acme.example/api".to_string(),
            kind: Kind::Internship,
            headers: BTreeMap::new(),
            item_path: item_path.map(String::from),
            pages: None,
            page_param: "page".to_string(),
            fields: JsonFieldPaths {
                title: "title".to_string(),
                url: "applyUrl".to_string(),
                org: Some("employer.name".to_string()),
                location: Some("city".to_string()),
                description: None,
                tags: Some("tags".to_string()),
                opens_on: None,
                closes_on: Some("closingDate".to_string()),
                starts_on: Some("startDate".to_string()),
                kind: None,
            },
        }
    }

    fn counter() -> impl FnMut() -> OpportunityId {
        let mut n = 0u128;
        move || {
            n += 1;
            OpportunityId::new(typedids::uuid::Uuid::from_u128(n))
        }
    }

    #[test]
    fn path_navigation_is_total() {
        let v: Value = serde_json::from_str(r#"{"a":{"b":["x","y"]}}"#).unwrap();
        assert_eq!(get_path(&v, "a.b.1"), Some(&Value::String("y".to_string())));
        assert_eq!(get_path(&v, "a.b.9"), None);
        assert_eq!(get_path(&v, "nope"), None);
    }

    #[test]
    fn items_parse_with_dates_and_tags() {
        let body = r#"{"jobs":[
            {"title":"Rust Intern","applyUrl":"https://x/1","employer":{"name":"Acme"},
             "city":"Glasgow","tags":["rust","systems"],"closingDate":"2027-02-01",
             "startDate":"1 September 2027"},
            {"title":"No URL intern"}
        ]}"#;
        let report = source(Some("jobs"))
            .parse_body(
                body,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap();
        assert_eq!(report.skipped, 1);
        assert_eq!(report.items.len(), 1);
        // One item lacks applyUrl: required-path drift is expected here.
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("\"applyUrl\"") && n.contains("absent on 1/2")),
            "notes: {:?}",
            report.notes
        );
        let opp = &report.items[0];
        assert_eq!(opp.org.as_deref(), Some("Acme"));
        assert!(opp.tags.contains("systems"));
        assert_eq!(
            opp.closes_on,
            Some(Ymd {
                year: 2027,
                month: 2,
                day: 1
            })
        );
        assert_eq!(
            opp.starts_on,
            Some(Ymd {
                year: 2027,
                month: 9,
                day: 1
            })
        );
        assert_eq!(opp.source_id, "acme");
    }

    #[test]
    fn wrong_shape_is_a_body_error_not_a_panic() {
        let err = source(Some("jobs.nope"))
            .parse_body(
                r#"{"jobs":42}"#,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("not a JSON array"));
    }

    #[test]
    fn drift_reports_new_fields_and_missing_paths() {
        let body = r#"{"jobs":[{"title":"T","applyUrl":"https://x/1","salary":"30k"}]}"#;
        let report = source(Some("jobs"))
            .parse_body(
                body,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap();
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("new field \"salary\"") && n.contains("1/1")),
            "notes: {:?}",
            report.notes
        );
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("closingDate") && n.contains("absent on 1/1")),
            "notes: {:?}",
            report.notes
        );
        let d = source(Some("jobs")).drift(&[serde_json::json!(
            {"title": "T", "applyUrl": "u", "salary": "30k"}
        )]);
        assert_eq!(d.new_fields.get("salary"), Some(&1));
        assert!(d.missing_paths.contains_key("employer.name"));
    }

    #[test]
    fn refine_kind_maps_de_en_market_terms() {
        use Kind::*;
        assert_eq!(refine_kind(Some("Praktikum"), "x", Job), Internship);
        assert_eq!(refine_kind(Some("Werkstudent IT"), "x", Job), Internship);
        assert_eq!(refine_kind(None, "data intern (m/w/d)", Job), Internship);
        assert_eq!(
            refine_kind(Some("Ausbildung Fachinformatik"), "x", Job),
            Apprenticeship
        );
        assert_eq!(refine_kind(Some("Azubi Lager"), "x", Job), Apprenticeship);
        assert_eq!(refine_kind(None, "apprentice chef", Job), Apprenticeship);
        assert_eq!(refine_kind(None, "Senior Rust Engineer", Job), Job); // fallback
        assert_eq!(
            refine_kind(None, "Senior Rust Engineer", Internship),
            Internship
        );
    }

    #[test]
    fn kind_field_refines_per_item() {
        let body = r#"{"jobs":[
            {"title":"Team support","applyUrl":"https://x/1","job_types":"internship"},
            {"title":"Craft role","applyUrl":"https://x/2","job_types":"Full Time"}
        ]}"#;
        let mut src = source(Some("jobs"));
        src.fields.kind = Some("job_types".to_string());
        let report = src
            .parse_body(
                body,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 24,
                },
                &mut counter(),
            )
            .unwrap();
        assert_eq!(report.items[0].kind, Kind::Internship, "job_types refines");
        assert_eq!(
            report.items[1].kind,
            Kind::Internship,
            "unrecognised keeps source fallback"
        );
    }

    #[test]
    fn impossible_dates_are_quarantined_never_stored() {
        let mut src = source(Some("jobs"));
        src.fields.opens_on = Some("opensDate".to_string());
        src.fields.closes_on = Some("closesDate".to_string());
        let body = r#"{"jobs":[
            {"title":"Backwards","applyUrl":"https://x/9","opensDate":"2027-01-01","closesDate":"2026-06-01"},
            {"title":"Sane","applyUrl":"https://x/10","opensDate":"2026-12-01","closesDate":"2027-01-01"}
        ]}"#;
        let report = src
            .parse_body(
                body,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap();
        assert_eq!(report.quarantined, 1);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].title, "Sane");
    }
}
