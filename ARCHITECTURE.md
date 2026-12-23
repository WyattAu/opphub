# Architecture

Why this repo is shaped the way it is. Day-to-day commands: [README](README.md);
domain + algorithm spec: [docs/DESIGN](docs/DESIGN.md); contribution rules:
[CONTRIBUTING](CONTRIBUTING.md); the estate-wide contract:
[OMNI-CORE](https://github.com/WyattAu/engineering-standards/blob/main/OMNI-CORE.md).

## Principles

1. **One source of truth per concern.** One lockfile pins the toolchain; one
   scripts/ directory knows how to build; one CI workflow gates merges.
   Nothing important is duplicated per package.
2. **Packages are the unit of reuse; the repo is the unit of consistency.**
   Each package builds and tests independently; the workspace keeps them
   reproducible together.
3. **Everything is CLI-first.** `make` targets work identically in a terminal,
   VS Code, Neovim, and CI. IDE integrations are conveniences layered on top,
   never requirements.
4. **The pipeline is the contract.** If `make ci` passes locally, CI passes
   remotely. CI runs exactly what `make ci` runs — no special CI-only steps.
5. **Normalize at ingest; never let source shapes leak.** Every adapter
   produces the same `Opportunity` record (ADR-0010); downstream — ranking,
   timetabling, export — never learns where a field came from.
6. **Parse-only adapters behind an injected transport.** The network is a
   seam (`Fetcher`), so the whole scrape layer is hermetically testable and
   fuzz-adjacent (ADR-0011, REQ-OPP-003).

## Layout

```
opphub/
├── Cargo.toml              workspace + [workspace.lints] (single lint source)
├── crates/
│   ├── opphub-core/        L0 domain: model, dates, envelope, store
│   ├── opphub-scrape/      L2: transport seam + JSON/HTML adapters
│   ├── opphub-rank/        L2: deterministic scoring (+ criterion bench)
│   ├── opphub-timetable/   L2: week buckets, conflicts, ICS writer
│   └── opphub-cli/         L3 composition: the `opphub` binary
├── mcp/opphub-mcp/         sub-workspace: MCP gate (sibling dep —
│                           kept out of the main lanes, ADR note)
├── xtask/                  coverage/mutants/vet/semver/contract runners
├── fuzz/                   untrusted-input fuzz target (parse_inputs)
├── scripts/                the gates (CI mirrors these — invariant 1)
└── docs/{DESIGN,adr/}      domain spec + decisions
```

The internal-dependency pair (template REQ-T-004) is `opphub-cli` → all four
domain crates; `opphub-scrape`/`opphub-rank`/`opphub-timetable` each depend
on `opphub-core` only — domain leaves compose, never couple sideways.

## Data flow

```
sources.toml ──▶ opphub-scrape ──▶ Vec<Opportunity> ──▶ opphub-core::Store
   (config)      (Fetcher seam,        (normalized,          (envelope state,
                  parse-only)           deduped)              atomic, deterministic)
                                                                 │
profile.toml ──▶ opphub-rank ◀───────────────────────────────────┘
   (profile)      (score + explain)                                    │
                                                                       ▼
                                                       opphub-timetable ──▶ weeks / conflicts / ICS
                                                                       │
                                                               opphub-cli (composition)
```

## Why these decisions

| Decision | ADR |
|---|---|
| Estate kits dogfooded (fetch-kit, civil-date, text-kit, atomic-write-kit, typedids); std-only domain | [0009](adr/0009-tier-b-dogfooded-kits.md) |
| One normalized model, `(kind, url)` identity | [0010](adr/0010-normalized-opportunity-model.md) |
| Config-driven JSON/HTML sources; RSS deferred | [0011](adr/0011-config-driven-sources.md) |
| Explainable additive ranking, no ML | [0012](adr/0012-deterministic-explainable-ranking.md) |
| estate.data envelope re-implemented over atomic-write-kit | [0013](adr/0013-estate-data-envelope.md) |
| Hand-rolled RFC 5545 ICS subset | [0014](adr/0014-hand-rolled-ics-export.md) |
| Workspace layout, gates, coverage, determinism | [0001](adr/0001-workspace-layout.md), [0002](adr/0002-estate-gates-and-thresholds.md), [0005](adr/0005-coverage-policy-for-process-surfaces.md), [0008](adr/0008-determinism-verification.md) |

## Estate integration

- Kits are consumed from crates.io (`fetch-kit 0.2`, `civil-date 0.2`,
  `text-kit 0.2`, `atomic-write-kit 0.1`, `typedids 0.1`) — one
  implementation, many consumers; this repo is a consumer, not a fork.
- CI consumes the shared `rust-kit.yml` reusable workflow at tier b
  (ADR-0009); the coverage gate excludes process surfaces (`opphub-cli`
  main, xtask) per template ADR-0005.
- State files follow the estate data envelope canon
  (`engineering-standards/docs/data-envelope.md`); conformance tests here
  mirror the reference suite (ADR-0013).
- The repo is registered in the estate registry (`estate.yml`) with an
  honest status; `scripts/estate-audit.py` is the check.
