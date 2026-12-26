//! Config-driven HTML source: CSS selectors over a fetched page.

use serde::Deserialize;
use std::collections::BTreeMap;
use url::Url;

use crate::source::ParseReport;
use crate::transport::ScrapeError;
use opphub_core::date::{parse_date_text, Ymd};
use opphub_core::model::{Kind, Opportunity, OpportunityId};

/// Selectors for one listing item.
#[derive(Debug, Clone, Deserialize)]
pub struct HtmlFieldSelectors {
    /// Required: selector whose text is the title.
    pub title: String,
    /// Optional: selector for an `<a>`; its `href` becomes the URL
    /// (resolved against the source URL).
    pub link: Option<String>,
    /// Optional: organisation.
    pub org: Option<String>,
    /// Optional: location.
    pub location: Option<String>,
    /// Optional: description.
    pub description: Option<String>,
    /// Optional: tags (comma-separated text).
    pub tags: Option<String>,
    /// Optional: opens date (any [`parse_date_text`] format).
    pub opens_on: Option<String>,
    /// Optional: deadline text.
    pub closes_on: Option<String>,
    /// Optional: start date.
    pub starts_on: Option<String>,
}

/// One HTML listing page.
#[derive(Debug, Clone, Deserialize)]
pub struct HtmlSource {
    /// Stable source id (`Opportunity::source_id`).
    pub id: String,
    /// Page URL to fetch (also the base for relative links).
    pub url: String,
    /// The kind every item from this source is.
    pub kind: Kind,
    /// Request headers; values may reference the environment as
    /// `${VAR}` (expanded at scrape time — ADR-0015). Never logged,
    /// never stored in state.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Paginated listings: fetch this many `?page=N` pages, appending
    /// items. Absent = single page.
    #[serde(default)]
    pub pages: Option<u32>,
    /// The page-number query parameter name (default `page`).
    #[serde(default = "default_page_param")]
    pub page_param: String,

    /// Selector matching each listing item.
    pub item_selector: String,
    /// Field selectors inside one item.
    pub fields: HtmlFieldSelectors,
}

/// The default page parameter (`page`).
fn default_page_param() -> String {
    "page".to_string()
}

/// Whitespace-collapsed text of an element (`scraper` yields text
/// nodes piecewise; listings interleave tags with newlines).
fn text_of(el: &scraper::ElementRef<'_>) -> String {
    let raw = el.text().collect::<Vec<_>>().join(" ");
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Compile one selector.
fn selector(s: &str) -> Result<scraper::Selector, ScrapeError> {
    scraper::Selector::parse(s).map_err(|e| ScrapeError::Selector(format!("{s:?}: {e}")))
}

impl HtmlSource {
    /// Parse a fetched HTML page into normalized records.
    /// `new_id` supplies ingest identifiers. Items without a title or
    /// a usable link are skipped and counted; items with impossible
    /// date orderings are quarantined; selector hit-rate collapse is
    /// alarmed as a drift note (REQ-OPP-008/010/011).
    ///
    /// # Errors
    ///
    /// Selector compilation failures (config errors).
    pub fn parse_body(
        &self,
        body: &str,
        seen_on: Ymd,
        new_id: &mut dyn FnMut() -> OpportunityId,
    ) -> Result<ParseReport, ScrapeError> {
        let item_sel = selector(&self.item_selector)?;
        let field_sel = |s: &Option<String>| -> Result<Option<scraper::Selector>, ScrapeError> {
            s.as_deref().map(selector).transpose()
        };
        let title_sel = selector(&self.fields.title)?;
        let link_sel = field_sel(&self.fields.link)?;
        let org_sel = field_sel(&self.fields.org)?;
        let location_sel = field_sel(&self.fields.location)?;
        let description_sel = field_sel(&self.fields.description)?;
        let tags_sel = field_sel(&self.fields.tags)?;
        let opens_sel = field_sel(&self.fields.opens_on)?;
        let closes_sel = field_sel(&self.fields.closes_on)?;
        let starts_sel = field_sel(&self.fields.starts_on)?;
        let base = Url::parse(&self.url)
            .map_err(|e| ScrapeError::Config(format!("{}: source url: {e}", self.id)))?;
        let doc = scraper::Html::parse_document(body);
        let matched = doc.select(&item_sel).count();
        let mut out = Vec::new();
        let mut skipped = 0usize;
        let mut quarantined = 0usize;
        for item in doc.select(&item_sel) {
            let Some(heading) = item.select(&title_sel).next() else {
                skipped += 1;
                continue;
            };
            let title = text_of(&heading);
            if title.is_empty() {
                skipped += 1;
                continue;
            }
            let link = link_sel
                .as_ref()
                .and_then(|sel| item.select(sel).next())
                .and_then(|a| a.value().attr("href"))
                .and_then(|href| base.join(href).ok())
                .map(|u| u.to_string());
            let Some(link) = link else {
                skipped += 1;
                continue;
            };
            let text_for = |sel: &Option<scraper::Selector>| {
                sel.as_ref()
                    .and_then(|sel| item.select(sel).next())
                    .map(|el| text_of(&el))
                    .filter(|t| !t.is_empty())
                    .map(|t| text_kit::truncate_ellipsis(&t, 280, "…"))
            };
            let tags = text_for(&tags_sel)
                .map(|t| {
                    t.split(',')
                        .map(|tag| tag.trim().to_lowercase())
                        .filter(|tag| !tag.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let date = |sel: &Option<scraper::Selector>| {
                text_for(sel)
                    .and_then(|t| parse_date_text(&t))
                    .map(Ymd::from)
            };
            let opp = Opportunity {
                id: new_id(),
                kind: self.kind,
                title,
                org: text_for(&org_sel),
                url: link,
                location: text_for(&location_sel),
                description: text_for(&description_sel),
                tags,
                opens_on: date(&opens_sel),
                closes_on: date(&closes_sel),
                starts_on: date(&starts_sel),
                source_id: self.id.clone(),
                seen_on,
            };
            if opp.dates_sane() {
                out.push(opp);
            } else {
                quarantined += 1;
            }
        }
        // Selector drift alarms: exceptions only (REQ-OPP-010/027).
        let mut notes = Vec::new();
        if matched == 0 {
            notes.push(format!(
                "drift: item selector {:?} matched 0 nodes (redesign?)",
                self.item_selector
            ));
        } else if out.is_empty() {
            notes.push(format!(
                "drift: selector produced 0 records from {matched} matched nodes"
            ));
        }
        Ok(ParseReport {
            items: out,
            skipped,
            quarantined,
            notes,
            error: None,
        })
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

    fn counter() -> impl FnMut() -> OpportunityId {
        let mut n = 0u128;
        move || {
            n += 1;
            OpportunityId::new(typedids::uuid::Uuid::from_u128(n))
        }
    }

    fn source() -> HtmlSource {
        HtmlSource {
            id: "uni-hacks".to_string(),
            url: "https://uni.example/hacks".to_string(),
            kind: Kind::Hackathon,
            pages: None,
            page_param: "page".to_string(),
            headers: BTreeMap::new(),
            item_selector: "article.event".to_string(),
            fields: HtmlFieldSelectors {
                title: "h2".to_string(),
                link: Some("a".to_string()),
                org: Some(".host".to_string()),
                location: Some(".where".to_string()),
                description: None,
                tags: Some(".tags".to_string()),
                opens_on: None,
                closes_on: Some(".deadline".to_string()),
                starts_on: None,
            },
        }
    }

    const PAGE: &str = r#"
    <html><body>
      <article class="event">
        <h2>Spring &amp; Code</h2>
        <a href="/hacks/spring-code">details</a>
        <span class="host">CS Society</span>
        <span class="where">Glasgow</span>
        <span class="tags">rust, web</span>
        <span class="deadline">Closes 15 January 2027</span>
      </article>
      <article class="event"><h2></h2></article>
    </body></html>"#;

    #[test]
    fn items_parse_entities_links_and_dates() {
        let report = source()
            .parse_body(
                PAGE,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap();
        assert_eq!(report.skipped, 1); // empty title
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.notes, [] as [String; 0]); // healthy page: no alarms
        let opp = &report.items[0];
        assert_eq!(opp.title, "Spring & Code"); // entity unescaped by html5ever
        assert_eq!(opp.url, "https://uni.example/hacks/spring-code");
        assert_eq!(opp.org.as_deref(), Some("CS Society"));
        assert!(opp.tags.contains("web"));
        assert_eq!(opp.closes_on, None); // prose prefix is not a date
    }

    #[test]
    fn bad_selector_is_a_config_error() {
        let mut s = source();
        s.item_selector = "article[[[[".to_string();
        let err = s
            .parse_body(
                PAGE,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap_err();
        assert!(matches!(err, ScrapeError::Selector(_)));
    }

    #[test]
    fn selector_collapse_alarms_drift() {
        let redesigned = r#"<html><body><div class="redesign">no articles</div></body></html>"#;
        let report = source()
            .parse_body(
                redesigned,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 22,
                },
                &mut counter(),
            )
            .unwrap();
        assert_eq!(report.items, [] as [opphub_core::model::Opportunity; 0]);
        assert!(
            report.notes.iter().any(|n| n.contains("matched 0 nodes")),
            "notes: {:?}",
            report.notes
        );
    }
}
