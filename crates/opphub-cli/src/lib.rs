//! Library wrapper: keeps the binary a thin shell so the logic is
//! unit-testable (and coverage counts it).
//!
//! [`run_with`] is the seam: the transport, the calendar date, and
//! the id generator are injected, so every command is testable
//! offline with fixture pages and a fixed "today" (REQ-OPP-003).

use std::path::{Path, PathBuf};

use civil_date::CivilDate;
use clap::Parser;
use opphub_core::date::{today, Ymd};
use opphub_core::model::{Kind, Opportunity, OpportunityId, Profile};
use opphub_core::store::Store;
use opphub_scrape::{scrape_all, Fetcher, SourceConfig};
use opphub_timetable as tt;
use text_kit::escape_html;

/// Argument surface: global `--state-dir` plus a subcommand.
#[derive(Debug, Parser)]
#[command(
    name = "opphub",
    version,
    about = "Scrape, rank, and schedule opportunities (jobs, internships, spring weeks, apprenticeships, degree apprenticeships, degrees, hackathons)"
)]
pub struct Cli {
    /// Override the state directory (default:
    /// `$XDG_DATA_HOME/opphub` or `~/.local/share/opphub`).
    #[arg(long, global = true)]
    pub state_dir: Option<std::path::PathBuf>,
    /// The subcommand to run.
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// CLI errors.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    /// Store persistence failure.
    #[error("store: {0}")]
    Store(#[from] opphub_core::store::StoreError),
    /// Config file unreadable or malformed.
    #[error("config: {0}")]
    Config(String),
    /// State directory could not be resolved.
    #[error("state dir: {0}")]
    StateDir(String),
}

/// The `opphub` subcommands.
#[derive(Debug, Clone, Parser)]
pub enum Cmd {
    /// Fetch every configured source and merge into the store.
    Scrape {
        /// Sources config (TOML with `[[sources]]` tables).
        #[arg(long, default_value = "sources.toml")]
        config: PathBuf,
    },
    /// Score the store against a profile and print the top hits.
    Rank {
        /// Profile TOML (skills, locations, kind priorities).
        #[arg(long, default_value = "profile.toml")]
        profile: PathBuf,
        /// How many results to print.
        #[arg(long, default_value = "20")]
        limit: usize,
    },
    /// Print the week-bucketed deadline calendar.
    Timetable {
        /// How many weeks of horizon to show.
        #[arg(long, default_value = "6")]
        weeks: u32,
    },
    /// Export the calendar as an RFC 5545 ICS file.
    ExportIcs {
        /// Where to write the calendar.
        #[arg(long, default_value = "opphub.ics")]
        out: PathBuf,
        /// Only this kind's dated entries.
        #[arg(long)]
        kind: Option<String>,
    },
    /// Export the store as an RSS 2.0 feed (newest-seen first).
    ExportRss {
        /// Where to write the feed.
        #[arg(long, default_value = "opphub.xml")]
        out: PathBuf,
        /// How many items (newest first).
        #[arg(long, default_value = "20")]
        limit: usize,
    },
    /// Export the store as JSON Lines (identity order, one record per
    /// line — bulk export for scripts/pipelines).
    ExportJsonl {
        /// Where to write the export.
        #[arg(long, default_value = "opphub.jsonl")]
        out: PathBuf,
    },
    /// Publish site-ready artifacts: kind-partitioned JSON
    /// (`internships.json`, `apprenticeships.json`, one per kind
    /// present), JSONL, and RSS — sorted newest-seen first. This is
    /// what your sites fetch/render (roadmap: site population).
    Publish {
        /// Directory for the artifacts (created on demand).
        #[arg(long, default_value = "site")]
        site_dir: PathBuf,
    },
    /// List stored records, newest sightings first.
    Show {
        /// Only this kind.
        #[arg(long)]
        kind: Option<String>,
        /// How many records to print.
        #[arg(long, default_value = "20")]
        limit: usize,
    },
}

/// Resolve the state directory: `--state-dir` flag, then
/// `OPPHUB_STATE_DIR`, then `$XDG_DATA_HOME/opphub`, then
/// `$HOME/.local/share/opphub`.
///
/// # Errors
///
/// Fails when no directory can be resolved (no flag, no env vars).
pub fn state_dir(flag: Option<&Path>) -> Result<PathBuf, CliError> {
    if let Some(p) = flag {
        return Ok(p.to_path_buf());
    }
    if let Ok(env) = std::env::var("OPPHUB_STATE_DIR") {
        if !env.is_empty() {
            return Ok(PathBuf::from(env));
        }
    }
    let mut base = match std::env::var("XDG_DATA_HOME") {
        Ok(x) if !x.is_empty() => PathBuf::from(x),
        _ => {
            let home = std::env::var("HOME").map_err(|_| {
                CliError::StateDir(
                    "no --state-dir, OPPHUB_STATE_DIR, XDG_DATA_HOME or HOME set".to_string(),
                )
            })?;
            PathBuf::from(home).join(".local/share")
        }
    };
    base.push("opphub");
    Ok(base)
}

/// Parse a kind name (`snake_case`) for the CLI `--kind` flag.
fn parse_kind(s: &str) -> Result<Kind, String> {
    Kind::ALL
        .into_iter()
        .find(|k| k.as_str() == s)
        .ok_or_else(|| {
            let all = Kind::ALL
                .into_iter()
                .map(Kind::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            format!("unknown kind {s:?} (one of: {all})")
        })
}

/// Load a TOML-deserializable config file with a helpful error.
fn load_toml<T: for<'de> serde::Deserialize<'de>>(path: &Path) -> Result<T, CliError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        CliError::Config(format!(
            "{}: {e} (see .env.example-style configs in the repo README)",
            path.display()
        ))
    })?;
    toml::from_str(&text).map_err(|e| CliError::Config(format!("{}: {e}", path.display())))
}

/// Load the profile, or a default empty one when the file is absent —
/// ranking must work before the user has written a profile.
fn load_profile(path: &Path) -> Result<Profile, CliError> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            toml::from_str(&text).map_err(|e| CliError::Config(format!("{}: {e}", path.display())))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Profile::default()),
        Err(e) => Err(CliError::Config(format!("{}: {e}", path.display()))),
    }
}

/// Deterministic-in-tests ingest id source: uuid v7 in production.
fn new_id() -> OpportunityId {
    OpportunityId::new(uuid::Uuid::now_v7())
}

/// RFC3339-ish envelope stamp for `today` (UTC midnight).
fn stamp_today(t: CivilDate) -> String {
    format!("{:04}-{:02}-{:02}T00:00:00Z", t.year(), t.month(), t.day())
}

/// Execute a command with injected dependencies (offline tests).
///
/// # Errors
///
/// Config, state, and persistence failures — never scrape failures
/// for individual sources (those are reported inline, REQ-OPP-008).
pub async fn run_with(
    dir: &Path,
    cmd: &Cmd,
    fetcher: &dyn Fetcher,
    day: CivilDate,
) -> Result<String, CliError> {
    match cmd {
        Cmd::Scrape { config } => scrape_cmd(dir, config, fetcher, day).await,
        Cmd::Rank { profile, limit } => rank_cmd(dir, profile, *limit, day),
        Cmd::Timetable { weeks } => timetable_cmd(dir, *weeks, day),
        Cmd::ExportIcs { out, kind } => {
            let parsed = match kind {
                Some(k) => Some(parse_kind(k).map_err(CliError::Config)?),
                None => None,
            };
            ics_cmd(dir, parsed, out, day)
        }
        Cmd::ExportRss { out, limit } => rss_cmd(dir, out, *limit, day),
        Cmd::ExportJsonl { out } => jsonl_cmd(dir, out),
        Cmd::Publish { site_dir } => publish_cmd(dir, site_dir, day),
        Cmd::Show { kind, limit } => show_cmd(dir, kind.as_deref(), *limit),
    }
}

/// `scrape`: fetch every configured source, merge into the store.
async fn scrape_cmd(
    dir: &Path,
    config: &Path,
    fetcher: &dyn Fetcher,
    day: CivilDate,
) -> Result<String, CliError> {
    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct SourcesFile {
        sources: Vec<SourceConfig>,
    }
    let file: SourcesFile = load_toml(config)?;
    if file.sources.is_empty() {
        return Err(CliError::Config("no [[sources]] configured".to_string()));
    }
    let outcomes = scrape_all(&file.sources, fetcher, Ymd::from(day), &mut new_id).await;
    let mut store = Store::load(dir)?;
    let mut lines = Vec::new();
    let mut total_new = 0usize;
    let mut total_updated = 0usize;
    let mut vanished_total = 0usize;
    let mut manifest = opphub_scrape::manifest::RunManifest {
        scraped_at: stamp_today(day),
        git_rev: std::env::var("OPPHUB_GIT_REV")
            .ok()
            .filter(|s| !s.is_empty()),
        sources: Vec::new(),
        totals: opphub_scrape::manifest::Totals {
            added: 0,
            updated: 0,
            vanished: 0,
            total_in_store: 0,
        },
    };
    for outcome in &outcomes {
        // Vanished identities (REQ-OPP-014): prior postings from this
        // source that are absent from this scrape. Reporting only —
        // the store keeps them.
        let prior: std::collections::BTreeSet<String> = store
            .iter()
            .filter(|o| o.source_id == outcome.source_id)
            .map(|o| opphub_core::model::identity_key(o.kind, &o.url))
            .collect();
        let incoming: std::collections::BTreeSet<String> = outcome
            .items
            .iter()
            .map(|o| opphub_core::model::identity_key(o.kind, &o.url))
            .collect();
        let vanished: Vec<String> = prior.difference(&incoming).cloned().collect();
        manifest
            .sources
            .push(opphub_scrape::manifest::record_from_outcome(
                outcome,
                vanished.clone(),
            ));
        vanished_total += vanished.len();
        if let Some(err) = &outcome.error {
            lines.push(format!("  {} FAILED: {err}", outcome.source_id));
        } else {
            lines.push(format!(
                "  {} ok: {} items ({} skipped, {} quarantined, {} vanished)",
                outcome.source_id,
                outcome.items.len(),
                outcome.skipped,
                outcome.quarantined,
                vanished.len()
            ));
            // Drift notes are exceptions: print them loudly.
            for note in &outcome.notes {
                lines.push(format!("    {note}"));
            }
            if !vanished.is_empty() {
                lines.push(format!(
                    "    vanished: {} postings no longer listed",
                    vanished.len()
                ));
            }
        }
        let stats = store.merge(outcome.items.iter().cloned());
        total_new += stats.added;
        total_updated += stats.updated;
    }
    store.save(dir, &stamp_today(day))?;
    // Run manifest (REQ-OPP-013): last-scrape-of-day wins the filename.
    manifest.totals = opphub_scrape::manifest::Totals {
        added: total_new,
        updated: total_updated,
        vanished: vanished_total,
        total_in_store: store.len(),
    };
    let runs_dir = dir.join("runs");
    std::fs::create_dir_all(&runs_dir).map_err(|e| CliError::Config(e.to_string()))?;
    let manifest_path = runs_dir.join(format!("{}.manifest.json", stamp_today(day)));
    opphub_scrape::save_manifest(&manifest_path, &manifest, &stamp_today(day))
        .map_err(|e| CliError::Config(format!("manifest: {e}")))?;
    lines.push(format!(
        "store: {total_new} new, {total_updated} updated, {} total → {}",
        store.len(),
        Store::state_path(dir).display()
    ));
    lines.push(format!("manifest → {}", manifest_path.display()));
    Ok(lines.join("\n"))
}

/// `rank`: score the store against a profile, print the top hits.
fn rank_cmd(dir: &Path, profile: &Path, limit: usize, day: CivilDate) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let profile = load_profile(profile)?;
    let cfg = opphub_rank::RankConfig::default();
    let refs: Vec<&Opportunity> = store.iter().collect();
    let ranked = opphub_rank::rank(&refs, &profile, &cfg, day);
    let mut lines = vec![format!(
        "{} records scored (weights: {:?}); top {}:",
        ranked.len(),
        cfg.weights,
        limit.min(ranked.len())
    )];
    for s in ranked.iter().take(limit) {
        let o = &s.opportunity;
        let top = s
            .components
            .iter()
            .filter(|c| c.contribution > 0.0)
            .map(|c| format!("{}={} ({})", c.name, format_score(c.raw), c.note))
            .collect::<Vec<_>>()
            .join("; ");
        lines.push(format!(
            "  {:>5.2}  [{}] {} — {}",
            s.total,
            o.kind.as_str(),
            o.title,
            o.url
        ));
        lines.push(format!("         {top}"));
    }
    Ok(lines.join("\n"))
}

/// `timetable`: week grid plus conflicts.
fn timetable_cmd(dir: &Path, weeks: u32, day: CivilDate) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let all = tt::entries(&store);
    let grid = tt::weeks(&all, day, weeks);
    let conflicts = tt::conflicts(&all);
    let freshness = tt::freshness(&store, day);
    let freshness_note = match freshness {
        Some(days) => format!("freshness: {days}d"),
        None => "freshness: n/a".to_string(),
    };
    let mut lines = vec![format!(
        "{} dated entries, {} conflicts, {freshness_note}:",
        all.len(),
        conflicts.len()
    )];
    for (date, es) in conflicts {
        lines.push(format!(
            "  CONFLICT {:04}-{:02}-{:02}: {} entries",
            date.year(),
            date.month(),
            date.day(),
            es.len()
        ));
    }
    lines.push(tt::render_weeks(&grid, day));
    Ok(lines.join("\n"))
}

/// `export-ics`: RFC 5545 calendar artifact (raw text, atomic write).
fn ics_cmd(dir: &Path, kind: Option<Kind>, out: &Path, day: CivilDate) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let mut all = tt::entries(&store);
    if let Some(k) = kind {
        all.retain(|e| e.opp_kind == k);
    }
    let calendar = tt::ics(&all, day);
    atomic_write::write_atomic(out, calendar.as_bytes())
        .map_err(|e| CliError::Config(e.to_string()))?;
    Ok(format!("wrote {} events to {}", all.len(), out.display()))
}

/// `publish`: kind-partitioned site artifacts (roadmap: site
/// population). Newest-seen first, deterministic, envelope-free
/// (public data). Internships and apprenticeships get top billing —
/// the families the sites exist for.
fn publish_cmd(dir: &Path, site_dir: &Path, day: CivilDate) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    std::fs::create_dir_all(site_dir).map_err(|e| CliError::Config(e.to_string()))?;
    let write = |name: &str, body: &str| -> Result<(), CliError> {
        atomic_write::write_atomic(&site_dir.join(name), body.as_bytes())
            .map_err(|e| CliError::Config(e.to_string()))
    };
    // newest-seen first across the board
    let mut opps: Vec<Opportunity> = store.iter().cloned().collect();
    opps.sort_by(|a, b| {
        b.seen_on
            .cmp(&a.seen_on)
            .then_with(|| a.title.cmp(&b.title))
    });

    let mut jsonl = String::new();
    let mut written = Vec::new();
    // Stable endpoints: every family's file is written EVERY publish —
    // empty kinds emit {"count": 0, "opportunities": []} so the sites'
    // fetch URLs never 404 between rotations (contract, not convenience).
    for kind in Kind::ALL {
        let fam: Vec<&Opportunity> = opps.iter().filter(|o| o.kind == kind).collect();
        let file = format!("{}.json", kind.as_str());
        let doc = serde_json::json!({
            "updated": stamp_today(day),
            "count": fam.len(),
            "opportunities": fam.iter()
                .map(|o| serde_json::to_value(o).map_err(|e| CliError::Config(e.to_string())))
                .collect::<Result<Vec<_>, _>>()?,
        });
        write(
            &file,
            &serde_json::to_string_pretty(&doc).map_err(|e| CliError::Config(e.to_string()))?,
        )?;
        written.push(format!("{} ({} {})", file, fam.len(), kind.as_str()));
        for o in &fam {
            let line = serde_json::to_string(o).map_err(|e| CliError::Config(e.to_string()))?;
            jsonl.push_str(&line);
            jsonl.push('\n');
        }
    }
    write("opphub.jsonl", &jsonl)?;
    let all_entries = tt::entries(&store);
    let calendar = tt::ics(&all_entries, day);
    write("opphub.ics", &calendar)?;
    let feed = tt::rss::feed(&opps, "opphub — latest opportunities", "", 50);
    write("feed.xml", &feed)?;
    write("index.html", &index_html(&opps, day))?;
    written.push("opphub.jsonl".to_string());
    written.push("opphub.ics".to_string());
    written.push("feed.xml".to_string());
    written.push("index.html".to_string());
    Ok(format!(
        "published {} artifacts to {} ({} records)",
        written.len(),
        site_dir.display(),
        opps.len()
    ))
}

/// Static index page for the site dir: newest 50 postings across all
/// kinds, grouped visually by family, plus links to the machine
/// artifacts (JSON/ICS/JSONL). No JS, no external assets.
#[must_use]
fn index_html(opps: &[Opportunity], day: CivilDate) -> String {
    use std::fmt::Write as _;
    let mut sorted: Vec<&Opportunity> = opps.iter().collect();
    sorted.sort_by(|a, b| {
        b.seen_on
            .cmp(&a.seen_on)
            .then_with(|| a.title.cmp(&b.title))
    });
    let mut out = String::new();
    let _ = write!(
        out,
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n"
    );
    let _ = writeln!(
        out,
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
    );
    let _ = writeln!(out, "<title>opphub — latest opportunities</title></head>\n");
    let _ = writeln!(
        out,
        "<body style=\"font-family: system-ui, sans-serif; max-width: 60rem; margin: 2rem auto; padding: 0 1rem\">"
    );
    let _ = writeln!(
        out,
        "<h1>Latest opportunities</h1>\n<p>{} records · updated {:04}-{:02}-{:02}</p>\n<hr>\n",
        sorted.len(),
        day.year(),
        day.month(),
        day.day(),
    );
    for kind in Kind::ALL {
        let fam: Vec<&&Opportunity> = sorted.iter().filter(|o| o.kind == kind).collect();
        if fam.is_empty() {
            continue;
        }
        let _ = writeln!(out, "<h2>{}</h2>", kind.as_str());
        for o in fam.iter().take(50) {
            let closes = o
                .closes_on
                .map(|d| format!(" · closes {d}"))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "<p>📄 <a href=\"{}\">{}</a>{}{}</p>\n",
                o.url,
                escape_html(&o.title),
                o.org
                    .as_deref()
                    .map(|org| format!(" — {}", escape_html(org)))
                    .unwrap_or_default(),
                closes,
            );
        }
    }
    let _ = writeln!(out, "</body></html>\n");
    out
}

/// `export-rss`: RSS 2.0 feed of postings, newest-seen first (#87).
fn rss_cmd(dir: &Path, out: &Path, limit: usize, day: CivilDate) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let opps: Vec<Opportunity> = store.iter().cloned().collect();
    let _ = day;
    let feed = tt::rss::feed(
        &opps,
        "opphub — opportunities",
        "https://forgejo.wyattau.com/wyatt_admin/opphub",
        limit,
    );
    atomic_write::write_atomic(out, feed.as_bytes())
        .map_err(|e| CliError::Config(e.to_string()))?;
    Ok(format!("wrote feed (limit {limit}) to {}", out.display()))
}

/// `export-jsonl`: identity-ordered JSON Lines bulk export (#89).
fn jsonl_cmd(dir: &Path, out: &Path) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let mut lines = String::new();
    let mut count = 0usize;
    for opp in store.iter() {
        let line = serde_json::to_string(opp).map_err(|e| CliError::Config(e.to_string()))?;
        lines.push_str(&line);
        lines.push('\n');
        count += 1;
    }
    atomic_write::write_atomic(out, lines.as_bytes())
        .map_err(|e| CliError::Config(e.to_string()))?;
    Ok(format!("wrote {count} records to {}", out.display()))
}

/// `show`: list stored records, optionally filtered by kind.
fn show_cmd(dir: &Path, kind: Option<&str>, limit: usize) -> Result<String, CliError> {
    let store = Store::load(dir)?;
    let parsed = match kind {
        Some(k) => Some(parse_kind(k).map_err(CliError::Config)?),
        None => None,
    };
    let selected: Vec<_> = match parsed {
        Some(k) => store.by_kind(k),
        None => store.iter().collect(),
    };
    let mut lines = vec![format!(
        "{} records{} (showing {}):",
        selected.len(),
        kind.map(|k| format!(" of kind {k}")).unwrap_or_default(),
        limit.min(selected.len())
    )];
    for o in selected.iter().take(limit) {
        let dates = [
            o.opens_on.map(|d| format!("opens {d}")),
            o.closes_on.map(|d| format!("closes {d}")),
            o.starts_on.map(|d| format!("starts {d}")),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        lines.push(format!(
            "  [{}] {} — {}{}",
            o.kind.as_str(),
            o.title,
            o.url,
            if dates.is_empty() {
                String::new()
            } else {
                format!(" ({dates})")
            }
        ));
    }
    Ok(lines.join("\n"))
}

/// Fixed-precision score rendering (`0.75` not `0.7500000001`).
fn format_score(x: f64) -> String {
    format!("{x:.2}")
}

/// Convenience wrapper: real clock, real transport.
///
/// # Errors
///
/// See [`run_with`].
pub async fn run(dir: &Path, cmd: &Cmd) -> Result<String, CliError> {
    let fetcher = opphub_scrape::FetchKitFetcher::new();
    run_with(dir, cmd, &fetcher, today()).await
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        clippy::default_trait_access,
        clippy::field_reassign_with_default,
        clippy::indexing_slicing
    )]
    fn cd(y: i64, m: u32, d: u32) -> CivilDate {
        CivilDate::new(y, m, d).unwrap()
    }

    use super::*;
    use opphub_scrape::MockFetcher;
    use std::collections::BTreeMap;

    const SOURCES: &str = r#"
        [[sources]]
        id = "acme"
        type = "json"
        url = "https://acme.example/api"
        kind = "internship"
        [sources.fields]
        title = "title"
        url = "url"
        closes_on = "closes"
    "#;

    fn fetcher() -> MockFetcher {
        let mut pages = BTreeMap::new();
        pages.insert(
            "https://acme.example/api".to_string(),
            r#"[{"title":"Rust Intern","url":"https://acme.example/1","closes":"15 January 2027"}]"#
                .to_string(),
        );
        MockFetcher::new(pages)
    }

    fn day() -> CivilDate {
        cd(2026, 12, 22)
    }

    #[tokio::test]
    async fn scrape_then_rank_then_timetable_offline() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let cfg = dir.path().join("sources.toml");
        std::fs::write(&cfg, SOURCES).unwrap();
        // Scrape.
        let out = run_with(dir.path(), &Cmd::Scrape { config: cfg }, &fetcher(), day())
            .await
            .unwrap();
        assert!(out.contains("acme ok: 1 items"));
        assert!(out.contains("1 new"));
        // Rank (profile file absent → default profile).
        let out = run_with(
            dir.path(),
            &Cmd::Rank {
                profile: dir.path().join("absent-profile.toml"),
                limit: 5,
            },
            &fetcher(),
            day(),
        )
        .await
        .unwrap();
        assert!(out.contains("Rust Intern"));
        assert!(out.contains("closes in 24d"));
        // Timetable.
        let out = run_with(dir.path(), &Cmd::Timetable { weeks: 4 }, &fetcher(), day())
            .await
            .unwrap();
        assert!(out.contains("[Deadline] internship — Rust Intern"));
        assert!(out.contains("1 dated entries"));
    }

    #[tokio::test]
    async fn vanished_postings_are_reported_and_manifest_written() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let cfg = dir.path().join("sources.toml");
        std::fs::write(&cfg, SOURCES).unwrap();
        // Pre-populate the store with a remotive job the scrape won't bring.
        let mut store = Store::load(dir.path()).unwrap();
        store.merge([{
            let mut o = sample_opp("Gone posting", "https://acme.example/gone");
            o.source_id = "acme".to_string();
            o
        }]);
        store.save(dir.path(), "2026-12-22T00:00:00Z").unwrap();
        // Scrape brings only "Rust Intern" — the "gone" one vanishes.
        let out = run_with(dir.path(), &Cmd::Scrape { config: cfg }, &fetcher(), day())
            .await
            .unwrap();
        assert!(out.contains("1 vanished"), "output: {out}");
        assert!(out.contains("manifest →"), "output: {out}");
        let manifest_path = dir.path().join("runs/2026-12-22T00:00:00Z.manifest.json");
        let raw = std::fs::read_to_string(manifest_path).unwrap();
        assert!(raw.contains("\"vanished\": 1"), "manifest: {raw}");
        assert!(raw.contains("\"kind\": \"opphub.run-manifest\""));
    }

    fn sample_opp(title: &str, url: &str) -> opphub_core::model::Opportunity {
        use opphub_core::model::{Kind, OpportunityId};
        use opphub_core::store::ymd_of;
        Opportunity {
            id: OpportunityId::new(uuid::Uuid::from_u128(11)),
            kind: Kind::Job,
            title: title.to_string(),
            org: None,
            url: url.to_string(),
            location: None,
            description: None,
            tags: Default::default(),
            opens_on: None,
            closes_on: None,
            starts_on: None,
            source_id: "acme".to_string(),
            seen_on: ymd_of(2026, 12, 22),
        }
    }

    #[tokio::test]
    async fn export_ics_writes_crlf_calendar() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let cfg = dir.path().join("sources.toml");
        std::fs::write(&cfg, SOURCES).unwrap();
        run_with(dir.path(), &Cmd::Scrape { config: cfg }, &fetcher(), day())
            .await
            .unwrap();
        let out_path = dir.path().join("cal.ics");
        let out = run_with(
            dir.path(),
            &Cmd::ExportIcs {
                out: out_path.clone(),
                kind: None,
            },
            &fetcher(),
            day(),
        )
        .await
        .unwrap();
        assert!(out.contains("wrote 1 events"));
        let body = std::fs::read_to_string(&out_path).unwrap();
        assert!(body.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(body.contains("DTSTART;VALUE=DATE:20270115"));
    }

    #[tokio::test]
    async fn publish_partitions_by_kind_and_writes_all_artifacts() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let cfg = dir.path().join("sources.toml");
        std::fs::write(&cfg, SOURCES).unwrap();
        run_with(dir.path(), &Cmd::Scrape { config: cfg }, &fetcher(), day())
            .await
            .unwrap();
        // add a second-family record (Job) so partitioning has two
        // families: the scrape's Rust Intern is an Internship.
        let mut store = Store::load(dir.path()).unwrap();
        let o = sample_opp("Second family record", "https://acme.example/2");
        store.merge([o]);
        store.save(dir.path(), "2026-12-24T00:00:00Z").unwrap();

        let site = dir.path().join("site");
        let out = run_with(
            dir.path(),
            &Cmd::Publish {
                site_dir: site.clone(),
            },
            &fetcher(),
            day(),
        )
        .await
        .unwrap();
        assert!(out.contains("artifacts"), "output: {out}");
        for f in [
            "job.json",
            "internship.json",
            "apprenticeship.json",
            "spring_week.json",
            "degree.json",
            "degree_apprenticeship.json",
            "hackathon.json",
            "opphub.jsonl",
            "opphub.ics",
            "feed.xml",
            "index.html",
        ] {
            assert!(site.join(f).exists(), "missing {f}");
        }
        // empty families emit stable empty endpoints
        let hackathon = std::fs::read_to_string(site.join("hackathon.json")).unwrap();
        assert!(hackathon.contains("\"count\": 0"), "empty endpoints stable");
        let internships = std::fs::read_to_string(site.join("internship.json")).unwrap();
        assert!(
            internships.contains("Rust Intern"),
            "internships: {internships}"
        );
        let jobs = std::fs::read_to_string(site.join("job.json")).unwrap();
        assert!(jobs.contains("Second family record"), "jobs: {jobs}");
        // newest-seen first in the jsonl
        let jsonl = std::fs::read_to_string(site.join("opphub.jsonl")).unwrap();
        assert_eq!(jsonl.lines().count(), 2);
    }

    #[test]
    fn kind_parsing_is_helpful() {
        assert_eq!(parse_kind("spring_week"), Ok(Kind::SpringWeek));
        let err = parse_kind("nope").unwrap_err();
        assert!(err.contains("spring_week"), "error lists kinds: {err}");
    }
}
