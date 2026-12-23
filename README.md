# opphub

Scrape, rank, and schedule **opportunities** — jobs, internships, spring
weeks, apprenticeships, degree apprenticeships, degrees, and hackathons —
from public sources, with explainable ranking and calendar export.

Part of the [WyattAu estate](https://github.com/WyattAu): built on the
estate kits (`fetch-kit`, `civil-date`, `text-kit`, `atomic-write-kit`,
`typedids` — ADR-0009), gated by the shared tier-b CI matrix, and persisting
state in the estate data envelope (ADR-0013).

## The five-minute tour

```console
$ opphub scrape --config sources.toml   # fetch configured sources, merge into store
  acme ok: 14 items (1 skipped)
  uni-hacks ok: 3 items (0 skipped)
  store: 17 new, 0 updated, 17 total → ~/.local/share/opphub/opphub.opportunities.json

$ opphub rank --profile profile.toml --limit 10
  17 records scored (weights: Weights { .. }); top 10:
   4.12  [internship] Rust Platform Intern — https://acme.example/1
         deadline=0.75 (closes in 7d); keyword=1.00 (matches rust); …

$ opphub timetable --weeks 6             # Monday-anchored week grid + conflicts
$ opphub export-ics --out opphub.ics     # RFC 5545 calendar for your phone
$ opphub show --kind hackathon           # browse the store
```

State lives in one envelope file per kind under `~/.local/share/opphub/`
(override: `--state-dir` or `OPPHUB_STATE_DIR`).

## Config

`sources.toml` — what to fetch and where fields live (ADR-0011):

```toml
[[sources]]
id = "acme"
type = "json"                  # JSON API source
url = "https://acme.example/api/jobs"
kind = "internship"            # one of the seven families
item_path = "jobs"             # dot-path to the items array (omit = root array)

[sources.fields]
title = "title"                # required
url = "applyUrl"               # required
org = "employer.name"
location = "city"
closes_on = "closingDate"      # any of: 2027-01-15, 15/01/2027, 15 January 2027, Jan 15, 2027
starts_on = "startDate"

[[sources]]
id = "uni-hacks"
type = "html"                  # HTML listing source (CSS selectors)
url = "https://uni.example/hackathons"
kind = "hackathon"
item_selector = "article.event"

[sources.fields]
title = "h2"
link = "a"                     # href resolved against the source URL
closes_on = ".deadline"
```

`profile.toml` — what *you* care about (feeds the ranker, REQ-OPP-005):

```toml
skills = ["rust", "kubernetes"]
locations = ["Glasgow", "Remote"]

[kind_priorities]
internship = 9                 # 1 (low) ..= 9 (high); unmapped kinds score neutral
hackathon = 6
```

## Make targets

| Target | Gate |
|---|---|
| `make build` | `cargo build --workspace --all-features --locked` |
| `make test` | `cargo nextest run --workspace --all-features --locked` |
| `make lint` | clippy, tier-b posture (`-D warnings`, pedantic, panic family denied) |
| `make fmt` / `make fmt-check` | rustfmt |
| `make coverage` | llvm-cov, tier-b threshold (≥80%, ADR-0009) |
| `make contract` | Makefile↔scripts↔CI structural contract |
| `make ci` | everything CI runs — must be green before any push |

## Layout

| Crate | Role |
|---|---|
| `crates/opphub-core` | domain model, total date parsing, envelope, store |
| `crates/opphub-scrape` | transport seam + JSON/HTML adapters (offline-tested) |
| `crates/opphub-rank` | deterministic, explainable weighted scoring |
| `crates/opphub-timetable` | week buckets, conflicts, ICS export |
| `crates/opphub-cli` | the `opphub` binary (thin shell over a testable lib) |
| `mcp/opphub-mcp` | MCP stdio server (`opphub-mcp serve`) exposing rank/timetable/search to agents — **sub-workspace** (own CI gate, `make mcp`) path-depending on the `mcp-kit-core` estate sibling |

Docs: [ARCHITECTURE](ARCHITECTURE.md) (why) · [docs/DESIGN](docs/DESIGN.md)
(domain + scoring spec) · [REQUIREMENTS](REQUIREMENTS.md) (REQ traceability)
· [THREAT-MODEL](THREAT-MODEL.md) (untrusted-input posture) ·
[docs/adr/](docs/adr/) (decisions).

## Contributing

See [CONTRIBUTING](CONTRIBUTING.md); commits are conventional
(`feat:`, `fix:`, `test:`, `docs:`, `chore:`); requirements are REQ-tagged;
decisions get ADRs.
