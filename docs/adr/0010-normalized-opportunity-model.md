# 0010 — One normalized opportunity model; identity is (kind, url)

Date: 2026-12-22

## Status

Accepted

## Context

Seven opportunity families (job, internship, spring week, apprenticeship,
degree apprenticeship, degree, hackathon) arrive from heterogeneous
sources with incompatible shapes. Downstream concerns — dedupe, ranking,
timetabling, export — cannot work if each downstream step learns a new
shape per source. Scrapers also double-count: the same posting appears
under multiple URLs (tracking params, fragments, mirrors).

## Decision

- One normalized record (`opphub_core::model::Opportunity`) is the only
  shape past an adapter: typed id, kind, required title/url, optional
  metadata, three optional civil dates, provenance (`source_id`,
  `seen_on`).
- `Kind` is a closed seven-variant enum (REQ-OPP-001) — not free-form
  tags — so profiles and filters are exhaustive-checked.
- Identity is `"{kind}|{normalized-url}"`: kind-scoped because the same
  URL may legitimately host different families; URL-normalized (host
  lowercase, fragment dropped, tracking params stripped) so the same
  posting cannot become two records. Normalization is total: unparseable
  URLs keep their raw text.
- Dates are civil dates (`Ymd` over `civil-date`), never timestamps:
  application deadlines have no meaningful timezone, and day arithmetic
  (countdown, week buckets, ICS `VALUE=DATE`) stays exact integer math.

## Consequences

- Adapters are translation-only and share one test pattern; adding a
  source never touches rank/timetable/export code.
- Per-source quirks (a field some source lacks) are `Option`s — the model
  is honest about absence instead of inventing placeholder values.
- A genuinely different family would require a `Kind` change: an ADR and a
  migration, by design — kinds are domain vocabulary, not config.
