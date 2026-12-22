//! The transport seam: fetching is injected, parsing is pure
//! (ADR-0011, REQ-OPP-003).

use std::collections::BTreeMap;

use async_trait::async_trait;

/// Errors raised by adapters and transports.
#[derive(Debug, thiserror::Error)]
pub enum ScrapeError {
    /// The HTTP client failed (network, timeout, breaker).
    #[error("fetch failed: {0}")]
    Fetch(#[from] fetch_kit::FetchError),
    /// The server answered with a non-success status.
    #[error("http status {0}")]
    HttpStatus(u16),
    /// The source config is wrong (bad path shape, missing field).
    #[error("config: {0}")]
    Config(String),
    /// The body was not the JSON the config promised.
    #[error("json: {0}")]
    Json(String),
    /// A CSS selector failed to compile.
    #[error("selector: {0}")]
    Selector(String),
}

/// Anything that can produce a page body for a URL.
///
/// Production wires `fetch-kit`'s client (retries, breaker, UA);
/// tests wire [`MockFetcher`] with fixture bodies. This seam is what
/// keeps every scrape test offline and hermetic.
#[async_trait]
pub trait Fetcher: Send + Sync {
    /// Fetch `url` and return the body as text (HTML or JSON).
    ///
    /// # Errors
    ///
    /// Transport failures and non-success statuses.
    async fn fetch_text(&self, url: &str) -> Result<String, ScrapeError>;
}

/// Production transport over the dogfooded `fetch-kit` client
/// (ADR-0009: retries and a circuit breaker come for free).
#[derive(Debug, Clone)]
pub struct FetchKitFetcher {
    client: fetch_kit::Client,
}

impl FetchKitFetcher {
    /// A client identifying itself as `opphub/<version>`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: fetch_kit::Client::builder()
                .user_agent(concat!("opphub/", env!("CARGO_PKG_VERSION")))
                .build(),
        }
    }
}

impl Default for FetchKitFetcher {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Fetcher for FetchKitFetcher {
    async fn fetch_text(&self, url: &str) -> Result<String, ScrapeError> {
        let response = self.client.get(url).send().await?;
        let status = response.status();
        if !status.is_success() {
            return Err(ScrapeError::HttpStatus(status.as_u16()));
        }
        Ok(response.text().await.map_err(fetch_kit::FetchError::from)?)
    }
}

/// In-memory transport for tests: URL → fixture body (REQ-OPP-003).
/// A URL not in the map yields [`ScrapeError::HttpStatus`] 404, the
/// same shape production errors take.
#[derive(Debug, Clone, Default)]
pub struct MockFetcher {
    pages: BTreeMap<String, String>,
}

impl MockFetcher {
    /// A mock serving exactly these bodies.
    #[must_use]
    pub fn new(pages: BTreeMap<String, String>) -> Self {
        Self { pages }
    }
}

#[async_trait]
impl Fetcher for MockFetcher {
    async fn fetch_text(&self, url: &str) -> Result<String, ScrapeError> {
        self.pages
            .get(url)
            .cloned()
            .ok_or(ScrapeError::HttpStatus(404))
    }
}
