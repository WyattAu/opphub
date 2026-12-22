# 0011 — Config-driven JSON/HTML sources behind an injected transport; RSS deferred

Date: 2026-12-22

## Status

Accepted

## Context

Sources change constantly: endpoints move, HTML redesigns, feeds appear
and die. Compiling source-specific code per site makes every source change
a release; hard-coding transports into adapters makes every scrape test
network-dependent. The estate also already has a `feedkit` crate — but it
is space-weather feed adapters (EONET/FIRMS/NVD/USGS, argus lineage): a
near-miss, not a reusable RSS/Atom parser.

## Decision

- **Adapters are config-driven and parse-only.** A source is data: a
  `[[sources]]` TOML table declaring `type` (`json` | `html`), the URL,
  the `kind`, and where fields live (JSON dot-paths / CSS selectors). No
  site-specific code exists in the repo.
- **Transport is a seam.** `Fetcher` is injected; production implements it
  over `fetch-kit` (retries, breaker, UA — dogfooded, ADR-0009); tests
  implement it over a `BTreeMap` of fixture bodies. No test touches the
  network (REQ-OPP-003).
- **Failure isolation** (REQ-OPP-008): `scrape_all` runs sources
  independently; a source's fetch/parse failure becomes a reported error
  for that source, never an aborted run. Items missing required fields are
  skipped-and-counted.
- **RSS/Atom deferred** out of v1: without a maintained estate parser,
  adding one XML stack to parse feeds nobody has configured yet is
  dependency mass without a consumer. When a feed source is actually
  needed, the decision is either a `feed-rs` dependency or — the
  estate-first preference — extracting a generic feed adapter into
  `feedkit` upstream and consuming that.

## Consequences

- New sources are config edits, testable against a captured fixture in
  minutes; redesigns of a site are fixture edits, not code.
- The adapter count stays finite: JSON and HTML cover the public sources
  that matter in v1; exotic formats (PDF prospectuses, XLSX lists) are
  out of scope until someone supplies a concrete source.
- The transport seam is also the memory boundary: bodies are strings
  parsed in one pass; nothing holds a source connection open.
