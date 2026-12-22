# 0009 — Tier-b gate posture; estate kits dogfooded; std-only domain

Date: 2026-12-22

## Status

Accepted (amends template ADR-0002/ADR-0003 defaults for this repo)

## Context

The template ships tier-a gates: loom + miri legs and a ≥90% lib coverage
threshold, tuned for concurrency primitives and latency-relevant kernels
(the estate tier matrix). opphub is a scraper/ranker/timetable: its crates
own no shared mutable concurrency (the store is single-threaded per CLI
invocation) and no percentile-budget hot loops beyond the ranker batch
(criterion-benched). Meanwhile the estate rule is dogfood-first: before
writing any IO, date, text, or persistence helper, check the kit catalog.

## Decision

1. **Tier b** for this repo: shared `rust-kit.yml` with `tier: b`,
   `loom: false`, `miri: false`, coverage ≥80% (`xtask coverage`,
   `scripts/coverage.sh` default flipped accordingly). Nothing was silently
   weakened — this ADR is the justification the contract requires, and the
   tier matrix backs it: tier a is for latency/concurrency primitives, and
   opphub is neither.
2. **Dogfooded kits** (crates.io pins in `[workspace.dependencies]`):
   - `fetch-kit 0.2` — HTTP with retries/breaker/UA (transport seam impl)
   - `civil-date 0.2` — total civil-calendar math (all date arithmetic)
   - `text-kit 0.2` — total text primitives (slugify for ICS UIDs,
     truncate for description snippets)
   - `atomic-write-kit 0.1` — crash-safe writes (envelope rule 4, ICS export)
   - `typedids 0.1` — typed uuid newtypes (`OpportunityId`)
3. **std-only domain**: the template's `no_std`-capable leaf pattern
   (ADR-0003) is not pursued — `atomic-write-kit`/`tracing` and the CLI
   boundary are std-bound, and a scraper has no embedded consumer. The
   `no_std` gate leg is therefore unused here; ADR-0003 remains in force
   for the estate, amended for this repo by this ADR.

## Consequences

- CI loses the loom/miri legs and 10 points of coverage threshold; gained:
  faster green loops and honest gates (a 90% claim on a repo with no
  concurrency would be ceremony, not assurance).
- All five kits are upstream consumers' code: bugs found here are filed
  there (WyattAu contribution doctrine), never patched locally.
- If a concurrent store or an embedded consumer ever appears, tier and
  no_std re-decisions come back to this ADR as amendments.
