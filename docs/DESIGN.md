# Design — opphub

The domain and algorithm specification. Architecture (why the crates are
shaped this way): [ARCHITECTURE](../ARCHITECTURE.md); requirements:
[REQUIREMENTS](../REQUIREMENTS.md); decisions: [docs/adr/](adr/).

## 1. Domain model (ADR-0010)

Seven opportunity families ([`Kind`](../../crates/opphub-core/src/model.rs)),
one normalized record, no per-source shapes leaking past the adapters:

| Field | Type | Notes |
|---|---|---|
| `id` | `OpportunityId` | typed uuid v7 newtype (`typedids`), ingest-time |
| `kind` | `Kind` | `job · internship · spring_week · apprenticeship · degree_apprenticeship · degree · hackathon` |
| `title`, `url` | `String` | required by every adapter; missing ⇒ item skipped |
| `org`, `location`, `description` | `Option<String>` | description truncated to 280 chars at ingest |
| `tags` | `BTreeSet<String>` | lowercased at ingest |
| `opens_on`, `closes_on`, `starts_on` | `Option<Ymd>` | civil dates, never timestamps |
| `source_id`, `seen_on` | `String`, `Ymd` | provenance; drives recency + dedupe recency |

**Identity** (REQ-OPP-004): `"{kind}|{normalized-url}"`. Normalization
lowercases scheme/host, drops the fragment, strips tracking params
(`utm_*`, `ref`, `source`, `fbclid`). Unparseable URLs keep their raw text —
identity is total, never a failure.

**Dates** are `civil-date` day numbers under the hood; parsing accepts the
formats sources actually emit (ISO, UK numeric, UK/US month names) and is
total: unknown text ⇒ `None` ⇒ the date field is simply absent. No timezone
exists in the domain: application deadlines are dates.

## 2. Persistence: the estate data envelope (ADR-0013)

One state file per kind under the state dir
(`~/.local/share/opphub/opphub.opportunities.json`), carrying
`fmt: "estate.data"`, `ver: 1`, `kind: "opphub.opportunities"`,
`updated_at` (RFC3339), and the payload. Rules enforced at load: format and
kind validated, newer versions rejected, corruption/rejection logged loudly
and the store starts empty — state loss is never silent and never a crash.
Writes are atomic (`atomic-write-kit`); serialization is deterministic
(BTreeMap iteration order + compact JSON), so equal stores produce equal
bytes. Exports (ICS) are artifacts, not state: raw text, atomic write, no
envelope.

## 3. Sources (ADR-0011)

Two config-driven adapter families, sharing one `Fetcher` seam:

- **JSON**: dot-path to the items array; dot-paths per field; tags as array
  or comma string.
- **HTML**: CSS selectors per field inside an `item_selector` match;
  `link` hrefs resolved against the source URL; entity decoding delegated
  to html5ever (via `scraper`); description snippets truncated with
  `text-kit::truncate_ellipsis`.

Both skip-and-count items missing title/url — one malformed listing is
data loss for that item, not a failed scrape. Per-source failures are
isolated in `scrape_all` and reported in the run summary (REQ-OPP-008).
RSS/Atom feeds are deliberately deferred: the estate's `feedkit` is
space-weather-specific (argus lineage) — a near-miss, not a dependency.

## 4. Ranking (ADR-0012, REQ-OPP-005)

Five additive components, each clamped to `[0,1]`, weighted and summed:

| Component | Formula | Rationale shown to the user |
|---|---|---|
| `deadline` | none ⇒ `0.25`; expired ⇒ `0`; else `1 − days_left/window` (window 28d) | "closes in 7d" / "expired 3d ago" |
| `recency` | `0.5^(age_days/14)` from `seen_on` | "seen 2d ago" |
| `keyword` | matched skills ∩ (title ∪ tags ∪ description) ÷ configured skills | "matches rust, kubernetes" |
| `location` | any preference substring in location ⇒ 1; unknown ⇒ 0.25; none configured ⇒ 0.5 | "in preferred Glasgow" |
| `kind_priority` | `(p − 1)/8` for mapped priorities `1..=9`; unmapped ⇒ 0.3 | "internship priority 9/9" |

Defaults are equal weights (1.0); profiles override. Ordering is
`total_cmp` descending, identity ascending on ties — total ordering, no NaN
path. The score exists only with its breakdown: `opphub rank` prints the
top components and their rationales, so a suspicious rank can be
interrogated, not just trusted. Property-tested: bounded, deterministic,
deadline-monotone, order-stable.

Measurement: the ranker is the hot path and carries the criterion bench
(`rank/1000`); model/store/scrape are declared N/A for percentile budgets
(no hot loops — their cost is I/O they already own).

## 5. Timetable (ADR-0014, REQ-OPP-006/007)

Every record contributes up to three entries (opens / deadline / starts).
Views are Monday-anchored (`week_start`), horizon-clipped, with same-date
collisions surfaced as **conflicts** — the "three deadlines on Friday"
alarm. Terminal rendering marks today with `←`.

**ICS export** is a hand-rolled RFC 5545 subset (a calendar dependency
would out-mass the whole repo): `VCALENDAR` + date-only `VEVENT`s, CRLF
line endings, TEXT escaping (`\ ; , \n`), and 75-octet line folding that
splits on character boundaries (UTF-8 never torn). Deterministic by
construction: `today` only feeds `DTSTAMP`, so equal inputs produce equal
calendars (the determinism gate, ADR-0008).

## 6. What is deliberately absent (v1)

- **No web UI/service**: the CLI + ICS feed already integrate with every
  calendar; a service would add an attack surface before the data model
  earns it.
- **No scheduler/daemon**: `scrape` is idempotent and cheap; cron/systemd
  timers own scheduling (estate watchdog convention).
- **No authenticated sources**: public pages only; a cookie/token config
  would cross the THREAT-MODEL boundary T6 without a real consumer.
- **No ML ranking**: five explainable components beat an opaque model at
  this data volume; ADR-0012 records the escape hatch (a component is a
  seam, a learned scorer can enter as a sixth).
