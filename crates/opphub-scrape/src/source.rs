//! Source configs (TOML-shaped) and the per-source isolation runner.

use serde::Deserialize;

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
        let outcome = match fetcher.fetch_text(config.url()).await {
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
    fn toml_config_shape_deserializes() {
        let toml_text = r#"
            [[sources]]
            id = "acme"
            type = "json"
            url = "https://acme.example/api"
            kind = "job"
            item_path = "jobs"
            [sources.fields]
            title = "title"
            url = "applyUrl"
            closes_on = "closingDate"
        "#;
        let file: SourcesFile = toml::from_str(toml_text).unwrap();
        assert_eq!(file.sources.len(), 1);
        assert_eq!(file.sources[0].id(), "acme");
    }
}
