# Roadmap — opphub

Ranked expansion map. Grounded in the estate kit catalog; every item names
its mechanism and its ADR trigger. Priority order at the bottom. Status
vocabulary: `proposed` (this doc) → `adopted` (an ADR exists) → `built`.

## A. New surfaces (consumers/outputs)

| # | Item | Mechanism | Status |
|---|---|---|---|
| 1 | MCP server for opphub | `mcp-kit-core`: tools `rank`/`timetable`/`search` over the store; estate-mcp-authoring skill governs | **built** (`opphub-mcp`) |
| 2 | Telegram digest | `alertkit` (fleet-trusted alert path) | proposed |
| 3 | Email weekly digest | `mailkit`, self-send only | proposed |
| 4 | Outbound webhooks | `webhookkit` on new-match | proposed |
| 5 | HTTP API service | `axum-stack`, read-only over the store; `healthkit` probes | proposed |
| 6 | Web UI | leptos (estate precedent) reading #5; services01/uncloud deploy | proposed |
| 7 | Calendar subscription URL | serve `timetable.ics` — phones auto-refresh | proposed |
| 8 | Sheets export | `sheet-xlsx` for spreadsheet consumers | proposed |
| 9 | TUI browser | `tui-actions`-style interactive rank browser | proposed |
| 10 | Live updates | `ws-kit` push on scrape landing | proposed |

## B. More analysis

| # | Item | Mechanism | Status |
|---|---|---|---|
| 11 | Source health scorecard | per-source success/skip/date-coverage rates | proposed |
| 12 | Freshness SLO | `now − max(seen_on)` surfaced in timetable + digest | proposed |
| 13 | Percentile tracking | `percentile-kit` for scrape/rank latencies | proposed |
| 14 | Near-duplicate detection | title n-gram similarity; review queue, never silent merge | proposed |
| 15 | Structured extraction | salary, degree class, UCAS codes as typed Options | proposed |
| 16 | Deadline confidence | ISO > named-month > fallback; low-confidence flagged | proposed |
| 17 | History/delta view | new/shifted/removed since last scrape (`delta-kit` concepts) | proposed |
| 18 | Full-text search | `tantivy-ext` (rankhub precedent) at 10k+ records | proposed |

## C. Scraping strategies & sources

| # | Item | Mechanism | Status |
|---|---|---|---|
| 19 | Per-source cadence | `scrape_every` + staleness-aware scheduling | proposed |
| 20 | Politeness budget | per-host caps + robots.txt in fetcher middleware | proposed |
| 21 | Conditional fetches | ETag/Last-Modified via `cachekit` | proposed |
| 22 | Pagination | `paginate` for page-tokened APIs | proposed |
| 23 | UK gov apprenticeship API | auth implemented (ADR-0015): config block + `FAA_API_KEY` env var is all that remains once an operator provisions a key | ready-pending-key |
| 24 | University careers pages | HTML adapter; onboard 5–10 via fixture workflow | proposed |
| 25 | LLM-assisted classification | `llm-kit`+`model-router`, gated by `eval-kit`; keywords first | proposed |
| 26 | Raw-page provenance | content-addressed body archive (`cas-kit`); replayable scrapes | proposed |

## D. Preemptive problem prevention

| # | Item | Mechanism | Status |
|---|---|---|---|
| 27 | Redesign canary | selector alarms + capture tooling (`capture-fixtures.sh`, `ops/opphub-capture.timer`) **built**; timer install on hosting01 pending (operator) | mostly built |
| 28 | JSON drift log | tolerant reader records new/vanished fields | **built** |
| 29 | Date sanity quarantine | impossible orderings quarantined at ingest | **built** |
| 30 | Fixture replay from captures | #26 archive = fresh CI fixtures | proposed |
| 31 | Body size caps | 2 MiB cap + content sniff in fetcher (THREAT T6) | proposed |
| 32 | State migration runbook | envelope `ver` bump playbook + migration test | proposed |
| 33 | Corruption drills | `chaos-kit` fault injection on write path | proposed |
| 34 | Idempotent runs | `idempotency-kit`; scrape-twice = zero net change (property) | **built** |
| 35 | Dedupe regression corpus | golden set of tricky URL pairs | **built** |
| 36 | Date-string corpus | labeled real-world deadline formats | **built** |

| 113 | Run manifests | every scrape writes an estate.data-wrapped manifest (sources, counts, drift notes, vanished) — reproducibility + audit (11b spirit) | **built** (git-rev/durations deferred) |

## E. Rigor & formal verification

| # | Item | Mechanism | Status |
|---|---|---|---|
| 37 | Lean proof: deadline monotonicity | rankhub_app Glicko2 precedent; `#print axioms` in CI | proposed |
| 38 | Kani harness: ICS folding | prove ≤75-octet + UTF-8 boundary for all inputs | proposed |
| 39 | Metamorphic testing | order-independence + scrape-twice byte-identity | **built** |
| 40 | Mutation testing | `cargo-mutants` on scoring formulas | proposed |
| 41 | Doc-tests as spec | DESIGN §4 formulas become doctests | proposed |
| 42 | Explicit N/A declarations | miri/loom N/A recorded in measurement doc | proposed |

## F. Performance, memory, complexity

| # | Item | Mechanism | Status |
|---|---|---|---|
| 43 | Instruction-count bench | `iai-callgrind` (measurement law: instruction counts) | proposed |
| 44 | Allocation budget | `dhat` run; optimize only on evidence | proposed |
| 45 | Parallel fetch, per-host caps | tokio limits in fetcher middleware | proposed |
| 46 | Incremental store | envelope JSON → SQLite (`sqlx`) at 10k+ records | proposed |
| 47 | PGO release profile | only if a hot service binary emerges | proposed |
| 48 | Complexity budget | cognitive-complexity lints + LOC caps per crate | proposed |
| 49 | Score-borrow refactor | only when bench demands; record rejection evidence | proposed |
| 50 | Wasm lane for domain core | io-lanes rule 4: model+date pure; store behind a trait | proposed |

## G. Dependencies & supply chain

| # | Item | Mechanism | Status |
|---|---|---|---|
| 51 | Duplicate-version census | `cargo tree -d`; tighten per-crate | proposed |
| 52 | Unused-dependency sweep | `cargo-shear`/`udeps` monthly | proposed |
| 53 | Vet audit accretion | import mozilla/Google registries; shrink 285 exemptions | proposed |
| 54 | deny.toml ban-list | reject openssl/C++-builder surprises at plan time | proposed |
| 55 | Minimal-versions leg | template's experimental allowed-fail lane | proposed |
| 56 | MSRV guard verification | rust-toolchain.toml pins 1.85; CI mirrors | proposed |

## H. Modularization & migrations

| # | Item | Mechanism | Status |
|---|---|---|---|
| 57 | Split opphub-core | model (pure) / envelope (IO) / store (IO) — prereq for #37, #50 | proposed |
| 58 | Fixture harness → estate kit | MockFetcher+capture pattern → `test-kit` when EP-3 fires | proposed |
| 59 | Scheduled fleet scrape | systemd timer on hosting01; clawdius collect/publish-gate pattern | proposed |
| 60 | Envelope → SQLite migration | full ADR; expand-contract; envelope stays as export format | proposed |
| 61 | Config provenance | store records per-source config hashes | proposed |
| 62 | `EstateData` derive adoption | clawdius `estate-data-derive` (verify — tree flap); extract to estate-integration | proposed |

## I. Metaprogramming & meta methods

| # | Item | Mechanism | Status |
|---|---|---|---|
| 63 | `#[derive(EstateData)]` | macro generates KIND/VER/save/load per payload type (#62) | proposed |
| 64 | Schema-first configs | `schemars` → JSON Schema → validation + docs, one definition | proposed |
| 65 | xtask fixture scaffolder | `cargo xtask new-fixture <id> <url>` — one-command onboarding | proposed |
| 66 | Skill extraction | estate-skill-forge: `opp-source-onboarding` after 3 onboardings | proposed |
| 67 | Eval-driven adapters | eval-harness pass@k over fixture corpus | proposed |
| 68 | Learning instincts | continuous-learning-v2 captures recurring lessons | proposed |
| 69 | clawdius evolve loop | autonomous sandboxed hardening passes on the ranker | proposed |
| 70 | Executable ADR claims | each ADR consequence names a test; xtask checks them | proposed |

## J. Gates, parallelism, infrastructure

| # | Item | Mechanism | Status |
|---|---|---|---|
| 71 | Split optional CI lanes | `kit-wasm.yml`/`kit-bench.yml` opt-in (pilot-ledger decision) | proposed |
| 72 | Path-filtered CI jobs | run only changed crates; precious under billing wall | proposed |
| 73 | Merge queue on main | invariant 11g; ci.yml has the trigger stub | proposed |
| 74 | Shift-left, mirror-right | heavy gates local/offloaded; CI verifies merge-queue + bitrot | proposed |
| 75 | Offload long gates | hosting01 `offload-build.sh` for llvm-cov/mutants | proposed |
| 76 | Parallel adapter worktrees | one worktree per source; fixtures are conflict-free | proposed |
| 77 | Pre-commit as cheap gate | fmt + changed-file clippy + gitleaks die pre-push | proposed |
| 78 | Quarterly gate census | every gate names the threat it retires; else merged/deleted | proposed |

## Priority order (adopted next-five)

1. **#71/#72** CI lane split + path filters (estate-wide minutes economy; ADR
   half-written in the kit pilot notes).
2. **#62/#63** `EstateData` derive extraction + adoption (kills envelope
   glue estate-wide; verify clawdius crate first — currently behind a dev-tree flap).
3. ~~**#1** MCP server~~ **built**: `crates/opphub-mcp` over `mcp-kit-core`
   (estate-siblings pattern, memory-kit precedent).
4. **#27/#28** redesign canary + JSON drift log (first prevention wins).
5. **#23** UK gov apprenticeship API (highest-value data, config-only).

## Rejected / deferred (recorded, not silent)

- Lean proofs (#37), LLM extraction (#25), tantivy (#18): deferred until
  data volume or failure evidence demands — measurement doctrine requires
  rejections to be recorded with reasons, not silence.
- Generic RSS/Atom sources: ADR-0011 (no estate parser; dependency mass
  without a consumer).
- ics/icalendar crates: ADR-0014 (hand-rolled subset is the honest scope).
- clawdius-core as envelope dependency: ADR-0013 (weight); standalone
  datafmt kit extraction remains the upstream note.
