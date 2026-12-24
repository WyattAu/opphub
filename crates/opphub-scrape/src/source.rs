//! Source configs (TOML-shaped) and the per-source isolation runner.

use serde::Deserialize;
use std::collections::BTreeMap;

use crate::html_source::HtmlSource;
use crate::json_source::JsonSource;
use crate::transport::Fetcher;
use opphub_core::date::Ymd;
use opphub_core::model::{Opportunity, OpportunityId};

/// What one adapter made of a body: records plus the *structural*
/// signals (REQ-OPP-010) — skips, quarantines, and drift notes.
/// Notes are exceptions only: a healthy scrape produces none.
#[derive(Debug, Clone, Default)]
pub struct ParseReport {
    /// Parsed, sane records.
    pub items: Vec<Opportunity>,
    /// Items skipped for missing title/url.
    pub skipped: usize,
    /// Items dropped for impossible date orderings (REQ-OPP-011).
    pub quarantined: usize,
    /// Exception notes (drift alarms); empty on a healthy body.
    pub notes: Vec<String>,
}

impl ParseReport {
    /// Number of nodes/items the source matched, for drift denominators.
    #[must_use]
    pub fn matched(&self) -> usize {
        self.items.len() + self.skipped + self.quarantined
    }
}

/// One configured source; the TOML `type` tag picks the adapter
/// (`type = "json"` / `type = "html"`).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceConfig {
    /// A JSON-API endpoint.
    Json(JsonSource),
    /// An HTML listing page.
    Html(HtmlSource),
}

impl SourceConfig {
    /// Stable id used in state, logs, and CLI output.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            SourceConfig::Json(s) => &s.id,
            SourceConfig::Html(s) => &s.id,
        }
    }

    /// Configured request headers (ADR-0015; values may be `${VAR}`).
    #[must_use]
    pub fn headers(&self) -> &BTreeMap<String, String> {
        match self {
            SourceConfig::Json(s) => &s.headers,
            SourceConfig::Html(s) => &s.headers,
        }
    }

    /// The endpoint URL to fetch.
    #[must_use]
    pub fn url(&self) -> &str {
        match self {
            SourceConfig::Json(s) => &s.url,
            SourceConfig::Html(s) => &s.url,
        }
    }

    /// Parse a fetched body into records. Pure — transport-free.
    /// Reports structural drift and quarantines impossible date
    /// orderings (REQ-OPP-010/011).
    ///
    /// # Errors
    ///
    /// Body-level failures (unparseable body, bad selectors).
    pub fn parse_body(
        &self,
        body: &str,
        seen_on: Ymd,
        new_id: &mut dyn FnMut() -> OpportunityId,
    ) -> Result<ParseReport, crate::transport::ScrapeError> {
        match self {
            SourceConfig::Json(s) => s.parse_body(body, seen_on, new_id),
            SourceConfig::Html(s) => s.parse_body(body, seen_on, new_id),
        }
    }
}

/// Result of scraping one source: its items, or the reason it failed.
/// A failed source contributes an error entry, never an abort
/// (REQ-OPP-008).
#[derive(Debug, Clone)]
pub struct SourceOutcome {
    /// Configured source id.
    pub source_id: String,
    /// Parsed records (empty on failure).
    pub items: Vec<Opportunity>,
    /// Items skipped for missing title/url (reporting, not errors).
    pub skipped: usize,
    /// Items quarantined for impossible date orderings.
    pub quarantined: usize,
    /// Drift/exception notes (empty on healthy scrapes, REQ-OPP-010).
    pub notes: Vec<String>,
    /// Why the source failed, when it failed.
    pub error: Option<String>,
}

/// Fetch and parse every configured source, isolating failures.
/// `today` stamps `seen_on`; `new_id` supplies ingest identifiers.
pub async fn scrape_all(
    configs: &[SourceConfig],
    fetcher: &dyn Fetcher,
    today: Ymd,
    new_id: &mut dyn FnMut() -> OpportunityId,
) -> Vec<SourceOutcome> {
    let mut outcomes = Vec::with_capacity(configs.len());
    for config in configs {
        let source_id = config.id().to_string();
        // Expand `${VAR}` header references from the environment
        // (REQ-OPP-012). Failure is per-source, never fatal for the
        // run; the error names the variable, never a value.
        let expanded = match expand_headers(config.headers()) {
            Ok(h) => h,
            Err(e) => {
                outcomes.push(SourceOutcome {
                    source_id,
                    items: Vec::new(),
                    skipped: 0,
                    quarantined: 0,
                    notes: Vec::new(),
                    error: Some(e.to_string()),
                });
                continue;
            }
        };
        let outcome = match fetcher.fetch_text(config.url(), &expanded).await {
            Err(e) => SourceOutcome {
                source_id,
                items: Vec::new(),
                skipped: 0,
                quarantined: 0,
                notes: Vec::new(),
                error: Some(e.to_string()),
            },
            Ok(body) => match config.parse_body(&body, today, new_id) {
                Ok(report) => SourceOutcome {
                    source_id,
                    items: report.items,
                    skipped: report.skipped,
                    quarantined: report.quarantined,
                    notes: report.notes,
                    error: None,
                },
                Err(e) => SourceOutcome {
                    source_id,
                    items: Vec::new(),
                    skipped: 0,
                    quarantined: 0,
                    notes: Vec::new(),
                    error: Some(e.to_string()),
                },
            },
        };
        outcomes.push(outcome);
    }
    outcomes
}

/// Expand `${VAR}` references in configured header values from the
/// environment (ADR-0015, REQ-OPP-012). Literal values pass through
/// untouched. The error names the missing variable and never carries
/// a value — secrets stay out of logs and state.
///
/// # Errors
///
/// Names every missing variable for the source.
pub fn expand_headers(
    headers: &BTreeMap<String, String>,
) -> Result<Vec<(String, String)>, crate::transport::ScrapeError> {
    let mut missing = Vec::new();
    let mut out = Vec::with_capacity(headers.len());
    for (key, value) in headers {
        if let Some(var) = value
            .strip_prefix("${")
            .and_then(|rest| rest.strip_suffix('}'))
        {
            match std::env::var(var) {
                Ok(v) if !v.is_empty() => out.push((key.clone(), v)),
                _ => missing.push(var.to_string()),
            }
        } else {
            out.push((key.clone(), value.clone()));
        }
    }
    if missing.is_empty() {
        Ok(out)
    } else {
        Err(crate::transport::ScrapeError::Config(format!(
            "missing environment variables: {}",
            missing.join(", ")
        )))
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
    use crate::json_source::{JsonFieldPaths, JsonSource};
    use crate::transport::MockFetcher;
    use opphub_core::model::Kind;
    use std::collections::BTreeMap;

    fn config(id: &str, url: &str) -> SourceConfig {
        SourceConfig::Json(JsonSource {
            id: id.to_string(),
            url: url.to_string(),
            kind: Kind::Job,
            headers: BTreeMap::new(),
            item_path: None,
            fields: JsonFieldPaths {
                title: "title".to_string(),
                url: "url".to_string(),
                org: None,
                location: None,
                description: None,
                tags: None,
                opens_on: None,
                closes_on: None,
                starts_on: None,
                kind: None,
            },
        })
    }

    fn counter() -> impl FnMut() -> OpportunityId {
        let mut n = 0u128;
        move || {
            n += 1;
            OpportunityId::new(typedids::uuid::Uuid::from_u128(n))
        }
    }

    fn body(title: &str) -> String {
        format!(r#"[{{"title":"{title}","url":"https://x/1"}}]"#)
    }

    #[derive(serde::Deserialize)]
    struct SourcesFile {
        sources: Vec<SourceConfig>,
    }

    #[tokio::test]
    async fn one_failing_source_does_not_kill_the_run() {
        let mut pages = BTreeMap::new();
        pages.insert("https://good.example/api".to_string(), body("Good job"));
        // https://bad.example/api intentionally missing → 404
        let configs = vec![
            config("good", "https://good.example/api"),
            config("bad", "https://bad.example/api"),
        ];
        let fetcher = MockFetcher::new(pages);
        let outcomes = scrape_all(
            &configs,
            &fetcher,
            Ymd {
                year: 2026,
                month: 12,
                day: 22,
            },
            &mut counter(),
        )
        .await;
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes[0].error.is_none());
        assert_eq!(outcomes[0].items.len(), 1);
        assert_eq!(outcomes[1].items.len(), 0);
        assert!(outcomes[1]
            .error
            .as_deref()
            .is_some_and(|e| e.contains("404")));
    }

    #[test]
    fn expand_headers_resolves_env_and_rejects_missing_loudly() {
        // SAFETY-free env setup via serial test: these run in one test
        // process; unique var names avoid collisions with other tests.
        std::env::set_var("OPPHUB_TEST_KEY", "sekrit-value");
        let mut headers = BTreeMap::new();
        headers.insert(
            "Ocp-Apim-Subscription-Key".to_string(),
            "${OPPHUB_TEST_KEY}".to_string(),
        );
        headers.insert("Accept".to_string(), "application/json".to_string());
        let expanded = expand_headers(&headers).unwrap();
        let mut got = expanded.clone();
        got.sort();
        let mut want = vec![
            (
                "Ocp-Apim-Subscription-Key".to_string(),
                "sekrit-value".to_string(),
            ),
            ("Accept".to_string(), "application/json".to_string()),
        ];
        want.sort();
        assert_eq!(got, want);
        let missing = BTreeMap::from([("X-Key".to_string(), "${OPPHUB_TEST_ABSENT}".to_string())]);
        let err = expand_headers(&missing).unwrap_err().to_string();
        assert!(err.contains("OPPHUB_TEST_ABSENT"));
        assert!(!err.contains("sekrit"), "error must not leak values");
    }

    #[tokio::test]
    async fn headers_reach_the_transport() {
        let mut pages = BTreeMap::new();
        pages.insert("https://good.example/api".to_string(), body("Good job"));
        let mut cfg = config("good", "https://good.example/api");
        cfg = SourceConfig::Json(crate::json_source::JsonSource {
            headers: BTreeMap::from([(
                "Ocp-Apim-Subscription-Key".to_string(),
                "literal-for-test".to_string(),
            )]),
            ..match cfg {
                SourceConfig::Json(s) => s,
                SourceConfig::Html(_) => unreachable!(),
            }
        });
        let fetcher = MockFetcher::new(pages);
        let outcomes = scrape_all(
            &[cfg],
            &fetcher,
            Ymd {
                year: 2026,
                month: 12,
                day: 22,
            },
            &mut counter(),
        )
        .await;
        assert!(outcomes[0].error.is_none());
        assert_eq!(
            fetcher.last_headers("https://good.example/api"),
            Some(vec![(
                "Ocp-Apim-Subscription-Key".to_string(),
                "literal-for-test".to_string()
            )])
        );
    }

    #[test]
    fn toml_config_shape_deserializes() {
        let toml_text = r#"
            [[sources]]
            id = "acme"
            type = "json"
            url = "https://acme.example/api"
            kind = "job"
            item_path = "jobs"

            [sources.headers]
            Ocp-Apim-Subscription-Key = "${FAA_API_KEY}"

            [sources.fields]
            title = "title"
            url = "applyUrl"
            closes_on = "closingDate"
        "#;
        let file: SourcesFile = toml::from_str(toml_text).unwrap();
        assert_eq!(file.sources.len(), 1);
        assert_eq!(file.sources[0].id(), "acme");
        // Header refs parse as literal ${VAR} text; expansion is a
        // scrape-time step (REQ-OPP-012).
        assert_eq!(
            file.sources[0].headers().get("Ocp-Apim-Subscription-Key"),
            Some(&"${FAA_API_KEY}".to_string())
        );
    }
}
