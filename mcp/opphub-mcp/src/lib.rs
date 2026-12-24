//! Library wrapper: the MCP tool catalog (the binary is a thin shell
//! over `serve(&OpphubCatalog)` so all handlers are unit-testable).
//!
//! Three tools over the local store (ADR: estate-siblings pattern —
//! `mcp-kit-core` rides in as a `../mcp-kit-core` sibling path dep,
//! cloned in CI by rust-kit's `estate-siblings` input, the same
//! mechanism memory-kit uses):
//!
//! - `opphub_rank`: top-scored records with per-component reasons.
//! - `opphub_timetable`: week buckets, conflicts, dated entries.
//! - `opphub_search`: case-insensitive substring over the store.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use mcp_kit_core::ToolCatalog;
use opphub_core::date::today;
use opphub_core::model::{Opportunity, Profile};
use opphub_core::store::Store;
use serde_json::{json, Value};

/// Tool schema surface (`tools/list` payload), built per call.
const TOOL_NAMES: [&str; 3] = ["opphub_rank", "opphub_timetable", "opphub_search"];

/// The opphub MCP catalog.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpphubCatalog;

impl ToolCatalog for OpphubCatalog {
    fn name(&self) -> &'static str {
        "opphub"
    }

    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    fn tools(&self) -> Value {
        json!({
            "tools": [
                {
                    "name": "opphub_rank",
                    "description": "Top-scored opportunities from the local opphub store, with per-component scoring reasons. Uses the default rank weights and the profile found in the state dir (profile.toml) or cwd, else neutral.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "limit": {"type": "integer", "description": "How many results (default 10)"}
                        },
                        "required": []
                    }
                },
                {
                    "name": "opphub_timetable",
                    "description": "Deadline calendar: week buckets (Monday-anchored), same-date conflicts, and all dated entries. Deadline/starts/opens entries derived from the store.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "weeks": {"type": "integer", "description": "Horizon in weeks (default 6)"}
                        },
                        "required": []
                    }
                },
                {
                    "name": "opphub_search",
                    "description": "Case-insensitive substring search over opportunity titles, orgs, descriptions, and tags in the local store.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": {"type": "string", "description": "Substring to search for"},
                            "limit": {"type": "integer", "description": "How many results (default 10)"}
                        },
                        "required": ["query"]
                    }
                }
            ]
        })
    }

    fn call(&self, tool: &str, args: &Value) -> Result<Value, String> {
        let dir = opphub_cli::state_dir(None).map_err(|e| e.to_string())?;
        match tool {
            "opphub_rank" => rank_in(&dir, args),
            "opphub_timetable" => timetable_in(&dir, args),
            "opphub_search" => search_in(&dir, args),
            other => Err(format!(
                "unknown tool {other:?} (one of: {})",
                TOOL_NAMES.join(", ")
            )),
        }
    }
}

/// Load the profile from the state dir, then cwd; else neutral.
fn load_profile(state: &Path) -> Result<Profile, String> {
    for candidate in [state.join("profile.toml"), PathBuf::from("profile.toml")] {
        if let Ok(text) = std::fs::read_to_string(&candidate) {
            return toml::from_str(&text).map_err(|e| format!("{}: {e}", candidate.display()));
        }
    }
    Ok(Profile::default())
}

/// Extract an optional non-negative integer argument.
fn opt_usize(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_u64() {
            Some(n) => usize::try_from(n)
                .map(Some)
                .map_err(|_| format!("{key} out of range")),
            None => Err(format!("{key} must be a non-negative integer")),
        },
    }
}

/// `opphub_rank`: scored records, best first.
fn rank_in(dir: &Path, args: &Value) -> Result<Value, String> {
    let limit = opt_usize(args, "limit")?.unwrap_or(10);
    let store = Store::load(dir).map_err(|e| e.to_string())?;
    let profile = load_profile(dir)?;
    let cfg = opphub_rank::RankConfig::default();
    let refs: Vec<&Opportunity> = store.iter().collect();
    let ranked = opphub_rank::rank(&refs, &profile, &cfg, today());
    let results: Vec<Value> = ranked
        .iter()
        .take(limit)
        .map(|s| {
            let o = &s.opportunity;
            json!({
                "kind": o.kind.as_str(),
                "title": o.title,
                "org": o.org,
                "url": o.url,
                "closes_on": o.closes_on,
                "total": (s.total * 100.0).round() / 100.0,
                "reasons": s.components.iter()
                    .filter(|c| c.contribution > 0.0)
                    .map(|c| json!({"component": c.name, "raw": (c.raw * 100.0).round() / 100.0, "note": c.note}))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json!({
        "count": results.len(),
        "scored_total": ranked.len(),
        "results": results,
    }))
}

/// `opphub_timetable`: week grid + conflicts + all entries.
fn timetable_in(dir: &Path, args: &Value) -> Result<Value, String> {
    let weeks_n = opt_usize(args, "weeks")?.unwrap_or(6);
    let weeks_n = u32::try_from(weeks_n).map_err(|_| "weeks out of range".to_string())?;
    let store = Store::load(dir).map_err(|e| e.to_string())?;
    let all = opphub_timetable::entries(&store);
    let day = today();
    let grid = opphub_timetable::weeks(&all, day, weeks_n);
    let conflicts = opphub_timetable::conflicts(&all);
    let entry_json = |e: &opphub_timetable::Entry| {
        json!({
            "date": format!("{:04}-{:02}-{:02}", e.date.year(), e.date.month(), e.date.day()),
            "entry_kind": e.entry_kind.as_str(),
            "opp_kind": e.opp_kind.as_str(),
            "title": e.title,
            "org": e.org,
            "url": e.url,
        })
    };
    Ok(json!({
        "entries_total": all.len(),
        "conflicts": conflicts.iter()
            .map(|(d, es)| json!({
                "date": format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
                "entries": es.iter().map(entry_json).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
        "weeks": grid.iter()
            .map(|w| json!({
                "week_start": format!("{:04}-{:02}-{:02}", w.start.year(), w.start.month(), w.start.day()),
                "entries": w.entries.iter().map(entry_json).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
    }))
}

/// `opphub_search`: substring over title/org/description/tags.
fn search_in(dir: &Path, args: &Value) -> Result<Value, String> {
    let Some(query) = args.get("query").and_then(|q| q.as_str()) else {
        return Err("query (string) is required".to_string());
    };
    if query.is_empty() {
        return Err("query must be non-empty".to_string());
    }
    let limit = opt_usize(args, "limit")?.unwrap_or(10);
    let store = Store::load(dir).map_err(|e| e.to_string())?;
    let q = query.to_lowercase();
    let needle = q.as_str();
    let mut results = Vec::new();
    for o in store.iter() {
        let hit = contains_ci(&o.title, needle)
            || o.org.as_deref().is_some_and(|s| contains_ci(s, needle))
            || o.description
                .as_deref()
                .is_some_and(|s| contains_ci(s, needle))
            || o.tags.iter().any(|t| contains_ci(t, needle));
        if hit {
            results.push(json!({
                "kind": o.kind.as_str(),
                "title": o.title,
                "org": o.org,
                "url": o.url,
                "tags": o.tags,
            }));
            if results.len() >= limit {
                break;
            }
        }
    }
    Ok(json!({"count": results.len(), "results": results}))
}

/// Case-insensitive substring test.
fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::default_trait_access,
        clippy::field_reassign_with_default,
        clippy::indexing_slicing,
        clippy::assert_is_empty,
        clippy::items_after_statements
    )]
    use super::*;
    use opphub_core::date::Ymd;
    use opphub_core::model::{Kind, OpportunityId};
    use opphub_core::store::ymd_of;
    use std::io::Cursor;

    fn opp(kind: Kind, title: &str, url: &str, closes: Option<Ymd>) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(typedids::uuid::Uuid::from_u128(7)),
            kind,
            title: title.to_string(),
            org: Some("Acme".to_string()),
            url: url.to_string(),
            location: None,
            description: Some("rust and web platform work".to_string()),
            tags: ["rust".to_string()].into_iter().collect(),
            opens_on: None,
            closes_on: closes,
            starts_on: None,
            source_id: "t".to_string(),
            seen_on: ymd_of(2026, 12, 22),
        }
    }

    fn fixture_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let mut store = Store::new();
        store.merge([
            opp(
                Kind::Internship,
                "Rust Intern",
                "https://a.example/1",
                Some(ymd_of(2027, 1, 15)),
            ),
            opp(
                Kind::Hackathon,
                "Spring & Code",
                "https://a.example/2",
                Some(ymd_of(2027, 1, 15)),
            ),
        ]);
        store.save(dir.path(), "2026-12-22T00:00:00Z").unwrap();
        dir
    }

    #[test]
    fn rank_returns_scored_rows_with_reasons() {
        let dir = fixture_dir();
        let out = rank_in(dir.path(), &json!({})).unwrap();
        assert_eq!(out["count"], 2);
        let first = &out["results"][0];
        assert!(first["total"].as_f64().unwrap_or(0.0) >= 0.0);
        assert!(first["reasons"].as_array().is_some());
    }

    #[test]
    fn rank_respects_limit() {
        let dir = fixture_dir();
        let out = rank_in(dir.path(), &json!({"limit": 1})).unwrap();
        assert_eq!(out["count"], 1);
    }

    #[test]
    fn timetable_buckets_and_conflicts() {
        let dir = fixture_dir(); // both close 2027-01-15 → conflict
        let out = timetable_in(dir.path(), &json!({"weeks": 4})).unwrap();
        assert_eq!(out["entries_total"], 2);
        assert_eq!(out["conflicts"].as_array().unwrap().len(), 1);
        assert_eq!(out["weeks"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn search_matches_titles_and_requires_query() {
        let dir = fixture_dir();
        let out = search_in(dir.path(), &json!({"query": "RUST"})).unwrap();
        assert_eq!(out["count"], 2); // both titles/descriptions mention rust
        let err = search_in(dir.path(), &json!({})).unwrap_err();
        assert!(err.contains("required"));
        let empty = search_in(dir.path(), &json!({"query": ""})).unwrap_err();
        assert!(empty.contains("non-empty"));
    }

    #[test]
    fn unknown_tool_is_rejected() {
        let err = OpphubCatalog.call("nope", &json!({})).unwrap_err();
        assert!(err.contains("unknown tool"));
    }

    #[test]
    fn mcp_protocol_round_trips() {
        let catalog = OpphubCatalog;
        let input = Cursor::new(
            concat!(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
                "\n",
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
                "\n",
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"opphub_search","arguments":{"query":"intern"}}}"#,
                "\n",
            )
            .to_string(),
        );
        let mut out = Vec::new();
        let code = mcp_kit_core::serve_with(&catalog, input, &mut out);
        assert_eq!(code, 0);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 3);
        // initialize: server info + negotiated version
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "opphub");
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-06-18");
        // tools/list: the three tools
        let names: Vec<&str> = lines[1]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, TOOL_NAMES.to_vec());
        // tools/call: search ran (store may be empty → count 0, still ok)
        assert_eq!(lines[2]["result"]["isError"], false);
    }
}
