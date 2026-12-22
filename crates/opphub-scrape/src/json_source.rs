//! Config-driven JSON-API source: dot-paths into a fetched JSON body.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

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
}

/// One JSON-API source.
#[derive(Debug, Clone, Deserialize)]
pub struct JsonSource {
    /// Stable source id (`Opportunity::source_id`).
    pub id: String,
    /// Endpoint URL to fetch.
    pub url: String,
    /// The kind every item from this source is.
    pub kind: Kind,
    /// Dot-path to the items array; absent means the root *is* the
    /// array.
    pub item_path: Option<String>,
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

impl JsonSource {
    /// Parse a fetched JSON body into normalized records.
    ///
    /// `new_id` supplies ingest identifiers (uuid v7 in production,
    /// deterministic counters in tests). Items missing title or URL
    /// are skipped and counted, not fatal (REQ-OPP-008).
    ///
    /// # Errors
    ///
    /// Body-level failures: unparseable JSON, item path not an array.
    pub fn parse_body(
        &self,
        body: &str,
        seen_on: Ymd,
        new_id: &mut dyn FnMut() -> OpportunityId,
    ) -> Result<(Vec<Opportunity>, usize), ScrapeError> {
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
        let mut out = Vec::new();
        let mut skipped = 0usize;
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
            out.push(Opportunity {
                id: new_id(),
                kind: self.kind,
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
            });
        }
        Ok((out, skipped))
    }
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
            item_path: item_path.map(String::from),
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
        let (items, skipped) = source(Some("jobs"))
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
        assert_eq!(skipped, 1);
        assert_eq!(items.len(), 1);
        let opp = &items[0];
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
}
