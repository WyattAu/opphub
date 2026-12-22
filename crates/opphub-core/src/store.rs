//! The opportunity store: deduplicated records, deterministically
//! serialized under the estate data envelope.
//!
//! Identity is `(kind, normalized url)` (REQ-OPP-004); merges are
//! last-writer-wins by `seen_on` date. Serialization walks a
//! `BTreeMap`, so identical state produces identical bytes (envelope
//! rule 5).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::date::{today, Ymd};
use crate::envelope::{self, EnvelopeError, LoadOutcome};
use crate::model::{identity_key, Kind, Opportunity};

/// Envelope `kind` for the opportunities state file.
pub const OPPORTUNITIES_KIND: &str = "opphub.opportunities";
/// Envelope payload schema version (bump on breaking change).
pub const OPPORTUNITIES_VER: u32 = 1;

/// Statistics from one merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeStats {
    /// Records not seen before.
    pub added: usize,
    /// Existing records replaced by a newer sighting.
    pub updated: usize,
}

/// Deduplicated opportunity records keyed by identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Store {
    items: BTreeMap<String, Opportunity>,
}

/// Errors from [`Store::save`] / [`Store::load`].
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Envelope write/read failure.
    #[error("envelope: {0}")]
    Envelope(#[from] EnvelopeError),
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StorePayload {
    /// Records in identity order (`BTreeMap` iteration is sorted).
    items: Vec<Opportunity>,
}

impl Store {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the store holds no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Records in identity order.
    pub fn iter(&self) -> impl Iterator<Item = &Opportunity> {
        self.items.values()
    }

    /// Records of one kind, in identity order.
    #[must_use]
    pub fn by_kind(&self, kind: Kind) -> Vec<&Opportunity> {
        self.items.values().filter(|o| o.kind == kind).collect()
    }

    /// Merge scraped records. A record is new when its identity is
    /// unseen; otherwise it replaces the stored one only when its
    /// `seen_on` is not older (last-writer-wins, deterministic).
    pub fn merge(&mut self, incoming: impl IntoIterator<Item = Opportunity>) -> MergeStats {
        let mut stats = MergeStats {
            added: 0,
            updated: 0,
        };
        for opp in incoming {
            let key = identity_key(opp.kind, &opp.url);
            match self.items.get(&key) {
                None => {
                    stats.added += 1;
                    self.items.insert(key, opp);
                }
                Some(existing) => {
                    if opp.seen_on >= existing.seen_on {
                        stats.updated += 1;
                        self.items.insert(key, opp);
                    }
                }
            }
        }
        stats
    }

    /// The state file path for a state directory.
    #[must_use]
    pub fn state_path(dir: &Path) -> PathBuf {
        dir.join(format!("{OPPORTUNITIES_KIND}.json"))
    }

    /// Persist under the envelope (REQ-OPP-002). `updated_at` is
    /// RFC3339; tests pass a fixed stamp, the CLI passes real time.
    ///
    /// # Errors
    ///
    /// Envelope write errors.
    pub fn save(&self, dir: &Path, updated_at: &str) -> Result<(), StoreError> {
        let payload = StorePayload {
            items: self.items.values().cloned().collect(),
        };
        envelope::save(
            &Self::state_path(dir),
            OPPORTUNITIES_KIND,
            OPPORTUNITIES_VER,
            updated_at,
            &payload,
        )?;
        Ok(())
    }

    /// Load from the envelope. Missing and rejected files both yield an
    /// empty store; rejections were already logged loudly (rule 6).
    ///
    /// # Errors
    ///
    /// Envelope read errors (I/O only; rejection is not an error).
    pub fn load(dir: &Path) -> Result<Self, StoreError> {
        match envelope::load::<StorePayload>(
            &Self::state_path(dir),
            OPPORTUNITIES_KIND,
            OPPORTUNITIES_VER,
        )? {
            LoadOutcome::Present(p) => {
                let mut store = Self::new();
                for opp in p.items {
                    let key = identity_key(opp.kind, &opp.url);
                    store.items.insert(key, opp);
                }
                Ok(store)
            }
            LoadOutcome::Missing | LoadOutcome::Rejected(_) => Ok(Self::new()),
        }
    }

    /// Load or start empty, stamping merges with today's date.
    /// Convenience for the CLI boundary; library callers use
    /// [`Store::load`] + [`Store::merge`] with their own dates.
    ///
    /// # Errors
    ///
    /// Envelope read errors.
    pub fn load_or_empty(dir: &Path) -> Result<Self, StoreError> {
        Self::load(dir)
    }

    /// Save with today's UTC date as the envelope stamp.
    ///
    /// # Errors
    ///
    /// Envelope write errors.
    pub fn save_today(&self, dir: &Path) -> Result<(), StoreError> {
        let t = today();
        let stamp = format!("{:04}-{:02}-{:02}T00:00:00Z", t.year(), t.month(), t.day());
        self.save(dir, &stamp)
    }
}

/// Build a [`Ymd`] stamp from a `CivilDate` — small helper re-exported
/// for sibling crates building test fixtures.
#[must_use]
pub fn ymd_of(year: i64, month: u32, day: u32) -> Ymd {
    Ymd { year, month, day }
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
    use super::*;
    use crate::model::{Kind, OpportunityId};
    use std::collections::BTreeSet;

    fn opp(kind: Kind, url: &str, seen: Ymd) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(typedids::uuid::Uuid::now_v7()),
            kind,
            title: "Test role".to_string(),
            org: None,
            url: url.to_string(),
            location: None,
            description: None,
            tags: BTreeSet::default(),
            opens_on: None,
            closes_on: None,
            starts_on: None,
            source_id: "test-src".to_string(),
            seen_on: seen,
        }
    }

    #[test]
    fn merge_dedupes_by_identity_and_last_writer_wins() {
        let mut store = Store::new();
        let s1 = store.merge([opp(
            Kind::Job,
            "https://ex.com/1?utm_source=x",
            ymd_of(2026, 12, 1),
        )]);
        assert_eq!(
            s1,
            MergeStats {
                added: 1,
                updated: 0
            }
        );
        // Same identity (tracking param stripped), newer sighting.
        let s2 = store.merge([opp(Kind::Job, "https://ex.com/1", ymd_of(2026, 12, 2))]);
        assert_eq!(
            s2,
            MergeStats {
                added: 0,
                updated: 1
            }
        );
        // Older sighting does not clobber.
        let s3 = store.merge([opp(Kind::Job, "https://ex.com/1", ymd_of(2026, 11, 1))]);
        assert_eq!(
            s3,
            MergeStats {
                added: 0,
                updated: 0
            }
        );
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn save_load_round_trips_deterministically() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let mut store = Store::new();
        store.merge([
            opp(Kind::Hackathon, "https://h.com/a", ymd_of(2026, 12, 1)),
            opp(Kind::Internship, "https://i.com/b", ymd_of(2026, 12, 1)),
        ]);
        store.save(dir.path(), "2026-12-22T00:00:00Z").unwrap();
        let bytes1 = std::fs::read(Store::state_path(dir.path())).unwrap();
        store.save(dir.path(), "2026-12-22T00:00:00Z").unwrap();
        let bytes2 = std::fs::read(Store::state_path(dir.path())).unwrap();
        assert_eq!(bytes1, bytes2); // deterministic bytes
        let loaded = Store::load(dir.path()).unwrap();
        assert_eq!(loaded, store);
    }

    #[test]
    fn rejected_state_starts_empty_after_a_loud_log() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = Store::state_path(dir.path());
        std::fs::write(&p, b"not json at all").unwrap();
        let store = Store::load(dir.path()).unwrap();
        assert!(store.is_empty());
    }
}
