//! Integration test: spawns the real binary (`CARGO_BIN_EXE_*`) so `main`
//! itself is exercised — the coverage gate counts it.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::default_trait_access,
    clippy::field_reassign_with_default,
    clippy::indexing_slicing
)]

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_opphub"))
}

#[test]
fn help_lists_subcommands() {
    let out = bin().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for sub in ["scrape", "rank", "timetable", "export-ics", "show"] {
        assert!(stdout.contains(sub), "help missing {sub}: {stdout}");
    }
}

#[test]
fn show_on_empty_store_reports_zero() {
    let dir = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--state-dir")
        .arg(dir.path())
        .args(["show", "--limit", "5"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("0 records"), "stdout: {stdout}");
}

#[test]
fn scrape_with_missing_config_fails_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--state-dir")
        .arg(dir.path())
        .args(["scrape", "--config", "does-not-exist.toml"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error:"), "stderr: {stderr}");
}

#[test]
fn unknown_kind_is_rejected_with_kind_list() {
    let dir = tempfile::tempdir().unwrap();
    let out = bin()
        .arg("--state-dir")
        .arg(dir.path())
        .args(["show", "--kind", "nope"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("spring_week"), "stderr: {stderr}");
}
