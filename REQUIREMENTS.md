# Requirements — opphub

Numbered, testable requirements. Every requirement maps to at least one named
test/script check; every security-relevant check cites at least one
requirement. Doc comments on the implementing item carry `REQ-NNN` tags.

## Template (toolchain) requirements

| ID | Requirement | Priority |
|----|-------------|----------|
| REQ-T-001 | `make ci` runs the same scripts CI runs; no CI-only steps | MUST |
| REQ-T-002 | Fresh clone → green `make ci` inside the devcontainer with zero manual steps | MUST |
| REQ-T-003 | Both devcontainer flavors (image, nix) build and reach green CI | MUST |
| REQ-T-004 | Monorepo layout demonstrates one internal dependency between packages | MUST |

## Domain (opportunities)

| ID | Requirement | Priority |
|----|-------------|----------|
| REQ-OPP-001 | All seven families are modeled: job, internship, spring week, apprenticeship, degree apprenticeship, degree, hackathon | MUST |
| REQ-OPP-002 | Every persisted state file uses the estate data envelope (`estate.data` v1) with `kind` + `ver` validated on load, atomic writes, deterministic bytes, loud loss | MUST |
| REQ-OPP-003 | Scraping is offline-testable: every adapter parses injected bodies; no test touches the network | MUST |
| REQ-OPP-004 | Records dedupe on `(kind, normalized url)`; tracking params and fragments cannot create duplicate identities; store serialization is byte-deterministic | MUST |
| REQ-OPP-005 | Ranking is deterministic, bounded (`0 ≤ total ≤ Σweights`), and explainable (every component carries a value and a rationale); closer deadlines never score lower | MUST |
| REQ-OPP-006 | The timetable buckets entries into Monday-anchored weeks and flags same-date collisions (conflicts) | MUST |
| REQ-OPP-007 | ICS export emits RFC 5545-conformant CRLF output: TEXT escaping (backslash/semicolon/comma/newline) and ≤75-octet line folding with UTF-8 never torn | MUST |
| REQ-OPP-008 | Source failures are isolated: one broken source reports its error and the run completes for the remaining sources | MUST |
| REQ-OPP-009 | The MCP surface (`opphub-mcp`) exposes rank/timetable/search over the estate MCP protocol (`mcp-kit-core`), offline-testable via the transport-agnostic serve loop | MUST |
| REQ-OPP-010 | Sources report structural drift as exception notes (unknown JSON fields with item counts, fully-absent configured paths, selector hit-rate collapse); healthy scrapes produce no notes | MUST |
| REQ-OPP-011 | Records with impossible date orderings (closes before opens) are quarantined at ingest — counted, never stored | MUST |
| REQ-OPP-012 | Authenticated sources: `headers` with `${VAR}` values expand from the environment at scrape time; missing variables are isolated per-source errors naming the variable only; expanded values are never logged or stored | MUST |
| REQ-OPP-013 | Every scrape writes a run manifest (estate.data envelope, kind `opphub.run-manifest`) recording per-source counts, drift notes, vanished identities, and errors — last-scrape-of-day wins the filename | MUST |
| REQ-OPP-014 | Vanished identities (prior postings absent from a source's scrape) are counted and reported in the run output and manifest — visibility without tombstoning | MUST |

## Security

| ID | Requirement | Priority |
|----|-------------|----------|
| REQ-T-100 | No secrets in the repo; `.env.example` pattern only | MUST |
| REQ-T-101 | CI workflows run with least-privilege `permissions:` blocks | MUST |
| REQ-SEC-200 | Scraped bodies (JSON/HTML) and dates are untrusted input: parsers are total (no panic on any input), fuzz-covered | MUST |
| REQ-SEC-201 | State files are written atomically and validated on load; corrupt/tampered files start empty and log loudly, never half-load | MUST |

## Traceability Matrix

| Requirement | Check (script, test) | Property class |
|-------------|----------------------|----------------|
| REQ-T-001 | `make ci` == `.github/workflows/ci.yml` step list | structural |
| REQ-T-002 | devcontainer postCreate + `make ci` in CI devcontainer job | integration |
| REQ-T-003 | devcontainer CI job (both flavors) | integration |
| REQ-T-004 | workspace layout: `opphub-cli` depends on all domain crates | structural |
| REQ-OPP-001 | `opphub_core::model::Kind::ALL` (7 kinds) + serde names test | unit |
| REQ-OPP-002 | `envelope` conformance suite: round-trip, non-envelope, kind mismatch, newer-version, corrupt-json, deterministic bytes | conformance |
| REQ-OPP-003 | all scrape tests run against `MockFetcher` fixtures; CI has no network secrets | hermetic |
| REQ-OPP-004 | `identity_collapses_tracking_urls`, `merge_dedupes_by_identity`, store byte-determinism test | unit + property |
| REQ-OPP-005 | rank unit tests + `tests/props.rs` proptest suite (bounds, determinism, deadline monotonicity, order stability) | property |
| REQ-OPP-006 | `weeks_bucket_monday_anchored`, `conflicts_detect_colliding_deadlines` | unit |
| REQ-OPP-007 | `ics_escapes_*`, `long_lines_fold_under_75_octets` (UTF-8 safe), CRLF assertions | unit |
| REQ-OPP-008 | `one_failing_source_does_not_kill_the_run` | integration |
| REQ-OPP-009 | `mcp_protocol_round_trips` + catalog unit tests | integration |
| REQ-OPP-010 | `drift_reports_new_fields_and_missing_paths`, `selector_collapse_alarms_drift` | unit |
| REQ-OPP-011 | `impossible_dates_are_quarantined_never_stored` + `dates_sane` unit test | unit |
| REQ-OPP-012 | `expand_headers` unit tests (resolve, literal passthrough, missing-var error) + MockFetcher header-recording assertion | unit + integration |
| REQ-OPP-013 | manifest round-trip + determinism tests (opphub-scrape::manifest); CLI manifest-write test | unit + integration |
| REQ-OPP-014 | `vanished_postings_are_reported_and_manifest_written` | integration |
| REQ-T-100 | gitleaks/typos pre-commit hooks | mechanical |
| REQ-T-101 | `scripts/check-contract.sh` grep gate | mechanical |
| REQ-SEC-200 | fuzz target `parse_inputs` (date parser + JSON path navigator) + malformed-fixture tests | fuzz |
| REQ-SEC-201 | envelope atomic-write test; `rejected_state_starts_empty_after_a_loud_log` | conformance |
