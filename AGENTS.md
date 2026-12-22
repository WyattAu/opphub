# AGENTS.md — instructions for AI coding agents

Project: **opphub** — opportunities aggregator (scraper + ranker + timetable)
for jobs, internships, spring weeks, apprenticeships, degree apprenticeships,
degrees, and hackathons.

## Non-negotiable contract

1. **Scripts are canonical.** `scripts/*` do the work; `make` wraps them;
   CI runs the same scripts. NEVER add CI-only steps.
2. **One source of truth per concern.** Version pins, lint policy, and
   formatting each live in exactly one file. Never add a parallel config.
3. **Never weaken the gates.** Coverage thresholds, lints, and policy
   checks are lowered only via an ADR (`docs/adr/`) with justification.
4. **Never commit secrets.** Placeholders in `.env.example` style only.
5. **Decisions get ADRs.** Layout, gate, or tooling changes require
   `docs/adr/NNNN-*.md` (Status/Context/Decision/Consequences).

## Stack

Rust 2021 workspace (MSRV 1.85): `opphub-core` (model/dates/envelope/store) →
`opphub-scrape` / `opphub-rank` / `opphub-timetable` (domain crates) →
`opphub-cli` (the `opphub` binary). Estate kits dogfooded: fetch-kit,
civil-date, text-kit, atomic-write-kit, typedids (ADR-0009). Tier-b CI via
the shared rust-kit workflow.

## Commands

- `make build` / `make test` (nextest) / `make lint` (clippy tier-b posture)
- `make fmt` / `make fmt-check` (rustfmt)
- `make coverage` (llvm-cov, ≥80% — ADR-0009) / `make bench`

- `make contract` (Makefile↔scripts↔CI structural gate) / `make ci` (all of
  it — must be green before any push)

- CLI: `opphub scrape|rank|timetable|export-ics|show` (`--state-dir`
  overrides `~/.local/share/opphub`; see README for config shapes)

- `make bench` (perf budget vs committed baseline) / `make bench-update`

- `make repro` (build twice, compare artifact hashes)

## Conventions

- Commits: conventional prefixes (`feat:`, `fix:`, `test:`, `docs:`, `chore:`).
- Requirements are REQ-tagged and traced in `REQUIREMENTS.md`.
- Estate-wide standards: [engineering-standards](https://github.com/WyattAu/engineering-standards)
  and [OMNI-CORE.md](https://github.com/WyattAu/engineering-standards/blob/main/OMNI-CORE.md).
- When unsure, read `ARCHITECTURE.md` — it explains *why*, this file
  explains *what*.
