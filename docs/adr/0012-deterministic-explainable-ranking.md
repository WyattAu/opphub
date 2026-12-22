# 0012 — Deterministic, explainable, additive ranking (no ML)

Date: 2026-12-22

## Status

Accepted

## Context

Users need a shortlist from hundreds of scraped records. A learned ranker
is tempting but wrong at this stage: no training labels exist, the record
count is small enough to score exhaustively, and an opaque score on
someone's career decisions is unaccountable. The estate's measurement
doctrine also demands an oracle for every optimized kernel — an explainable
score *is* its own oracle.

## Decision

- Five additive components, each clamped to `[0,1]`, weighted, summed:
  deadline urgency, sighting recency, keyword coverage, location match,
  kind priority. Exact formulas live in docs/DESIGN.md §4 and in the
  crate docs; they are specification, not implementation detail.
- Determinism is a contract: same inputs ⇒ same order. Ordering is
  `total_cmp` (total float ordering) with identity-key tie-break; no
  clocks or randomness inside scoring (`today` is injected).
- Explainability is a contract: every `Scored` carries per-component
  raw/weight/contribution and a human rationale; `opphub rank` prints the
  top components. A rank nobody can interrogate is a rank nobody should
  trust.
- Property tests pin the invariants (REQ-OPP-005): bounded
  (`0 ≤ total ≤ Σweights`), deterministic (bitwise on repeated runs),
  deadline-monotone (closer deadline never scores lower), order-stable.
- The bench (`rank/1000`) pins the hot path's measurement (tier: the
  batch scorer is the only O(n·components) loop in the repo).

## Consequences

- Missing data degrades gracefully and visibly: unknown deadlines score
  0.25, unknown locations 0.25, unmapped kinds 0.3 — neutral, never
  silently top-ranked.
- A learned scorer has a defined entry path (a sixth component behind the
  same seam) but no justification until labels exist; the escape hatch is
  recorded, not awaited.
- Weight semantics are stable surfaces: profiles in the wild reference
  them, so changes to formulas or defaults require an ADR amendment and a
  CHANGELOG entry.
