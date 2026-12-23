# 0015 — Authenticated sources: env-expanded request headers

Date: 2026-12-23

## Status

Accepted

## Context

ADR-0011 deferred authenticated sources. Reality arrived: the
highest-value UK source (Find-an-apprenticeship API) requires a
subscription key (Azure APIM `Ocp-Apim-Subscription-Key` header).
"Public pages only" would exclude the best data source permanently;
raw keys in `sources.toml` would put secrets in a config file that
gets committed, backed up, and read by every agent session (THREAT-MODEL
T2 class).

## Decision

- Sources gain an optional `headers` table. Values may reference the
  environment as `${VAR}`; expansion happens at scrape time in
  `scrape_all`, before the fetch.
- **Keys live in the environment only.** A literal secret in TOML is a
  policy violation (documented in SECURITY-relevant docs); expansion
  errors name the *variable*, never a value; expanded values are never
  logged, never serialized into state (the store carries records, not
  fetch metadata).
- Missing variables are a **per-source isolated failure** (REQ-OPP-008):
  the source reports `missing environment variables: FAA_API_KEY` and
  the run completes for the rest.
- The transport seam carries the expanded headers (`Fetcher::fetch_text`
  gains a headers parameter); `fetch-kit` applies them per-request via
  its header API — retries/breaker semantics unchanged.
- `MockFetcher` records last-seen headers per URL, so authenticated
  plumbing is asserted offline like everything else (REQ-OPP-003).

## Consequences

- #23 (FAA API) becomes a config block + one env var the moment an
  operator provisions a key; no code changes.
- Credential rotation is an env change, not a repo change.
- A source with a literal (non-`${}`) header value works but violates
  policy — detection is left to review/gitleaks-style scanning of the
  config rather than runtime guessing (we cannot classify arbitrary
  header values as secrets mechanically).
- The capture tooling (`scripts/capture-fixture.sh`) accepts headers on
  its command line for authenticated fixtures, with the same
  env-reference rule.
