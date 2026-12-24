#![forbid(unsafe_code)]
//! Source adapters for opphub: turn configured public pages/APIs into
//! normalized [`Opportunity`] records.
//!
//! Design (ADR-0011): every adapter is *parse-only* — the network sits
//! behind the [`transport::Fetcher`] seam, so the whole crate is
//! testable offline against fixture bodies (REQ-OPP-003). Config
//! declares *what* to fetch and *where the fields live*; nothing
//! source-specific is compiled in. v1 ships JSON-API and HTML
//! adapters; per-source failures are isolated and reported, never
//! fatal for the run (REQ-OPP-008).

pub mod html_source;
pub mod json_source;
pub mod manifest;
pub mod source;
pub mod transport;

pub use html_source::HtmlSource;
pub use json_source::{DriftReport, JsonSource};
pub use manifest::{save as save_manifest, RunManifest};
pub use source::{scrape_all, ParseReport, SourceConfig, SourceOutcome};
pub use transport::{FetchKitFetcher, Fetcher, MockFetcher, ScrapeError};
