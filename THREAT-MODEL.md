# Threat Model — opphub

Reference: STRIDE. Scope: the opphub aggregator — scraper adapters, the
normalized store, the ranker, the timetable/ICS exporter, and the CLI.
Trust boundaries: (1) files executed by `make`/scripts on a developer host,
(2) CI workflows executing with repo-scoped tokens, (3) the dependency and
action surface pinned in manifests, and **(4) scraped bodies** — JSON and
HTML fetched from configured public sources are hostile-by-default input.

## Assets

| ID | Asset | Example |
|----|-------|---------|
| A1 | Developer host executing scaffold scripts | arbitrary code via `make` |
| A2 | CI secrets available to workflows | GITHUB_TOKEN scope, publish tokens |
| A3 | Derived projects' supply chain | lockfiles, action pins |
| A4 | The local state store (`~/.local/share/opphub`) | opportunity records, envelope metadata |

## STRIDE Analysis

| # | Threat | Category | Surface | Mitigation | Verifying check |
|---|--------|----------|---------|------------|-----------------|
| T1 | Malicious/typo-squatted action pinned in workflows | Elevation | `.github/workflows/*` | Pin actions by tag + dependabot weekly; document review | dependabot.yml present |
| T2 | Secret leakage through config, env examples, or logs | Info disclosure | `sources.toml` headers, `.env.example` | Credentials expand from the environment (`${VAR}`, ADR-0015); expansion errors name variables only; values never logged or stored | `expand_headers` tests; gitleaks hook; scrape summary prints header names, never values |
| T3 | Workflow injection via untrusted input in `run:` blocks | Elevation | CI | No interpolated PR titles/branch names in shell; scripted steps only | review checklist |
| T4 | Drift between local and CI gates (false confidence) | Repudiation | Makefile vs ci.yml | Contract REQ-T-001: CI mirrors `make ci` | `scripts/check-contract.sh` |
| T5 | Over-privileged GITHUB_TOKEN in workflows | Elevation | workflows | Explicit `permissions:` blocks on every workflow | grep gate in scripts/check-contract.sh |
| T6 | Hostile scraped content: crafted JSON/HTML panics, exhausts memory, or smuggles markup into exports | Tampering / DoS | adapter parse paths (REQ-SEC-200) | Total parsers (no panics, no slicing); entity decoding happens in the HTML parser (html5ever), ICS TEXT escaping on output; skip-and-count on malformed items | fuzz target `parse_inputs`; malformed-fixture unit tests; REQ-OPP-007 escaping tests |
| T7 | State tampering/corruption: torn writes, cross-kind confusion, or a newer-schema file silently read as garbage | Tampering | envelope load path (REQ-SEC-201) | estate.data envelope: `kind` validated, `ver` forward-rejected, atomic writes, loud rejection then start-empty | envelope conformance suite; `rejected_state_starts_empty_after_a_loud_log` |

## Out of Scope

- Vulnerabilities in the language toolchain itself (upstream projects)
- The scraped sources' own security posture (we fetch public pages; we do
  not authenticate to them in v1 — see ADR-0011 for the authenticated-API
  follow-up)

## Residual Risks

- Reusable workflows are consumed `@main` (estate standard); a compromised
  standards repo propagates. Mitigation: engineering-standards is
  single-owner + branch-protected.
- A compromised source could serve content that ranks highly in a user's
  feed. The ranker is explainable by design; `opphub rank` prints *why* an
  item scored what it did, and every record carries its source id
  (`opphub show`) — inspection is the mitigation, scores are advisory.
