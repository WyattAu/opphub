# 0013 — estate.data envelope re-implemented over atomic-write-kit

Date: 2026-12-22

## Status

Accepted (gap recorded upstream)

## Context

The estate canon mandates the estate data envelope (estate.data v1) for
all durable runtime state, with a reference implementation in
`clawdius-core::datafmt` (`engineering-standards/docs/data-envelope.md`).
Fleet rules say: use the reference, don't hand-roll serde_json state
files. But `clawdius-core` is an AI-assistant engine (sandboxing, gateway,
LLM clients) — depending on it from a small CLI aggregator would drag an
entire assistant stack into every `opphub scrape`, violating the
dependency-weight sense of the kit catalog. No standalone `datafmt` kit
exists yet.

## Decision

- `opphub-core::envelope` implements the seven normative rules over the
  dogfooded `atomic-write-kit` (rule 4 is delegated, not re-implemented):
  format/kind/version validation on load, compact deterministic JSON,
  loud rejection (tracing::warn) then start-empty, one file per kind.
- Conformance tests mirror the reference suite from the canon doc:
  round-trip, deterministic bytes, non-envelope rejection, kind mismatch,
  newer-version rejection, corrupt JSON, atomic write.
- `updated_at` is caller-supplied (CLI: real clock; tests: fixed stamps)
  so determinism claims are testable.
- Exports (ICS) are artifacts, not state: raw text, atomic write, no
  envelope.

## Gap recorded (estate-first duty)

The estate lacks a standalone envelope kit; every non-clawdius consumer
currently faces this same fork-or-dependency-heavily choice. Filed as an
extraction candidate: move `datafmt` (save/load + conformance suite) into
a `datafmt-kit` crate under estate-integration, then opphub and future
consumers dogfood it and delete their local ~100-line implementations.
Until that lands, this local implementation is the documented deviation —
conformance-tested against the canon, not a divergent standard.

## Consequences

- opphub state files are envelope-conformant today (review-blocker rule
  satisfied without adopting an assistant engine).
- The day `datafmt-kit` ships, the migration is mechanical: swap the
  module, keep the kind strings and versions (envelope format is shared,
  so state files survive the swap untouched).
- Risk accepted: until the extraction, conformance here is enforced by
  tests, not by shared code — if the canon evolves (v2), this repo must
  follow its migration note explicitly.
