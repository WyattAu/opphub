//! Run manifests (roadmap #113, REQ-OPP-013): every scrape writes an
//! envelope-wrapped manifest recording what was attempted and what
//! happened — sources, counts, drift notes, vanished identities, and
//! errors. Reproducibility + audit for free (OMNI-CORE 11b spirit).
//!
//! Manifests are append-only artifacts under
//! `<state-dir>/runs/<stamp>.manifest.json` (one per day; the last
//! scrape of a day wins the filename). They are artifacts, not state:
//! nothing reads them back in the hot path — they exist for humans,
//! diffs, and post-mortems.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::source::SourceOutcome;

/// The per-scrape manifest (estate.data envelope payload).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, estate_data_derive::EstateData)]
#[estate_data(kind = "opphub.run-manifest")]
pub struct RunManifest {
    /// RFC3339 stamp of the scrape (caller-supplied; deterministic in
    /// tests).
    pub scraped_at: String,
    /// The committing revision the scrape ran against, when known
    /// (`OPPHUB_GIT_REV` env; None for installed-bin runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_rev: Option<String>,
    /// One record per configured source, in config order.
    pub sources: Vec<SourceRecord>,
    /// Store-level totals after the merge.
    pub totals: Totals,
}

/// Per-source outcome record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRecord {
    /// Configured source id.
    pub source_id: String,
    /// Parsed records.
    pub items: usize,
    /// Skipped (missing title/url).
    pub skipped: usize,
    /// Quarantined (impossible dates).
    pub quarantined: usize,
    /// Prior identities absent from this scrape (closed/removed —
    /// REQ-OPP-014 visibility; the store keeps them).
    pub vanished: Vec<String>,
    /// Drift notes (empty on healthy bodies).
    pub notes: Vec<String>,
    /// Transport/parse failure, if any.
    pub error: Option<String>,
}

/// Store-level totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    /// New records merged.
    pub added: usize,
    /// Records updated (last-writer-wins).
    pub updated: usize,
    /// Total vanished across sources.
    pub vanished: usize,
    /// Store size after the merge.
    pub total_in_store: usize,
}

/// The manifest envelope kind.
pub const RUN_MANIFEST_KIND: &str = "opphub.run-manifest";

/// Persist the manifest under the estate envelope (atomic,
/// deterministic given the same inputs and stamp).
///
/// # Errors
///
/// Envelope serialization/write failures.
pub fn save(path: &Path, manifest: &RunManifest, stamp: &str) -> Result<(), String> {
    estate_data_kit::save_with_stamp(path, RUN_MANIFEST_KIND, manifest, stamp)
        .map_err(|e| e.to_string())
}

/// Build a per-source record from an outcome plus the vanished
/// identities the CLI computed against the pre-merge store.
#[must_use]
pub fn record_from_outcome(outcome: &SourceOutcome, vanished: Vec<String>) -> SourceRecord {
    SourceRecord {
        source_id: outcome.source_id.clone(),
        items: outcome.items.len(),
        skipped: outcome.skipped,
        quarantined: outcome.quarantined,
        vanished,
        notes: outcome.notes.clone(),
        error: outcome.error.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn sample() -> RunManifest {
        RunManifest {
            scraped_at: "2026-12-24T00:00:00Z".to_string(),
            git_rev: Some("9ef82b2".to_string()),
            sources: vec![SourceRecord {
                source_id: "remotive".to_string(),
                items: 12,
                skipped: 0,
                quarantined: 0,
                vanished: vec!["job|https://x/gone".to_string()],
                notes: vec!["drift: new field \"salary\" on 12/12 items".to_string()],
                error: None,
            }],
            totals: Totals {
                added: 12,
                updated: 0,
                vanished: 1,
                total_in_store: 12,
            },
        }
    }

    #[test]
    fn manifest_round_trips_through_the_envelope() {
        let dir = tempfile::tempdir().expect("tmpdir");
        let path = dir.path().join("runs").join("m.json");
        std::fs::create_dir_all(dir.path().join("runs")).expect("mkdir");
        save(&path, &sample(), "2026-12-24T00:00:00Z").expect("save");
        let loaded = estate_data_kit::load::<RunManifest>(&path, RUN_MANIFEST_KIND)
            .expect("load")
            .expect("present");
        assert_eq!(loaded, sample());
    }

    #[test]
    fn deterministic_bytes_for_equal_manifests() {
        let dir = tempfile::tempdir().expect("tmpdir");
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        save(&a, &sample(), "2026-12-24T00:00:00Z").expect("save a");
        save(&b, &sample(), "2026-12-24T00:00:00Z").expect("save b");
        assert_eq!(
            std::fs::read(a).expect("read a"),
            std::fs::read(b).expect("read b"),
            "equal manifests, equal bytes"
        );
    }

    #[test]
    fn record_from_outcome_maps_everything() {
        let outcome = SourceOutcome {
            source_id: "remotive".to_string(),
            items: Vec::new(),
            skipped: 1,
            quarantined: 2,
            notes: vec!["drift: new field \"x\" on 3/3 items".to_string()],
            error: None,
        };
        let rec = record_from_outcome(&outcome, vec!["job|https://x/9".to_string()]);
        assert_eq!(rec.items, 0);
        assert_eq!(rec.skipped, 1);
        assert_eq!(rec.quarantined, 2);
        assert_eq!(rec.vanished, vec!["job|https://x/9".to_string()]);
        assert_eq!(rec.notes.len(), 1);
        assert!(rec.error.is_none());
    }
}
