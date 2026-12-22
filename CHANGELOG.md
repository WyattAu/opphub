# Changelog

All notable changes to opphub are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versioning is
MAJOR.MINOR.PATCH where MAJOR = breaking scaffold/gate changes for derived
projects.

## [0.1.0] — 2026-12-22

### Added

- Domain model: seven opportunity families (job, internship, spring week,
  apprenticeship, degree apprenticeship, degree, hackathon) normalized into
  one `Opportunity` record; identity = (kind, tracking-stripped URL).
- Config-driven sources: JSON-API (dot-paths) and HTML (CSS selectors)
  adapters behind an injected `Fetcher` seam; per-source failure isolation;
  fully offline-tested.
- Deterministic explainable ranking: five weighted components, printed
  rationales, property-tested (bounded/deterministic/deadline-monotone);
  `rank/1000` criterion bench.
- Timetable: Monday-anchored week buckets, same-date conflict detection,
  RFC 5545 ICS export (CRLF, TEXT escaping, 75-octet UTF-8-safe folding).
- Estate integration: dogfooded fetch-kit/civil-date/text-kit/
  atomic-write-kit/typedids; estate.data envelope (ADR-0013) for state;
  tier-b shared CI.
- Docs: DESIGN/ARCHITECTURE/REQUIREMENTS/THREAT-MODEL + ADR 0009–0014.

## [Unreleased]

### Added

- Release profile canon: `strip = true` joins the release trio, plus
  `[profile.dev] opt-level = 1` and `[profile.bench] debug = true`.
  (OMNI-CORE "Release profile canon", audit 2026-12-09)
- Initial scaffold: monorepo layout, gates, devcontainers (image + nix),
  release flow. (ADR-0001, ADR-0002)
