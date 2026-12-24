//! The estate data envelope (estate.data v1) for persisted state files.
//!
//! Normative source: `engineering-standards/docs/data-envelope.md`.
//! The implementation is the extracted estate kit
//! [`estate_data_kit`](https://crates.io/crates/estate-data-kit)
//! (ADR-0013: the gap is CLOSED — the reference implementation's
//! envelope logic moved out of `clawdius-core` into the kit, and this
//! module is a thin adapter keeping opphub's API: caller-supplied
//! stamps for deterministic bytes, typed rejection outcomes, and loud
//! loss via `tracing`).
//!
//! Rules implemented by the kit + this adapter (REQ-OPP-002):
//!
//! 1. **Envelope, always** — loaders reject files whose `fmt` is not
//!    `estate.data`.
//! 2. **`kind` validated on load** — one kind is never loaded as
//!    another, regardless of path.
//! 3. **`ver` forward-rejected** — newer schemas start empty, loudly.
//! 4. **Atomic writes** — via `atomic-write-kit` (inside the kit).
//! 5. **Deterministic serialization** — compact JSON, payload maps are
//!    `BTreeMap`, fixed struct field order.
//! 6. **Loud state loss** — every rejection is `tracing::warn!`ed; the
//!    caller starts empty and keeps going.
//! 7. **One file per kind** — callers use
//!    `<state-dir>/<kind>.json` naming.

use std::path::Path;

use serde::Deserialize;

/// The envelope format tag every opphub state file carries.
pub const ENVELOPE_FORMAT: &str = estate_data_kit::FORMAT;

/// Errors from [`save`] / [`load`].
#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    /// The file could not be read or written.
    #[error("io failed: {0}")]
    Io(String),
    /// The payload could not be serialized.
    #[error("serialization failed: {0}")]
    Serialize(String),
}

/// Why a present file was rejected (rule 1/2/3 violations, corruption).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// Machine-readable reason (`corrupt-json`, `not-envelope`,
    /// `kind-mismatch`, `newer-version`, `payload-mismatch`).
    pub reason: String,
    /// Full detail for the log line.
    pub detail: String,
}

/// What [`load`] found at the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome<T> {
    /// A valid, kind-matching, version-acceptable payload.
    Present(T),
    /// No file yet — a normal first run, not loud.
    Missing,
    /// A file exists but is unusable; already logged loudly (rule 6).
    /// Callers start empty and keep going.
    Rejected(Rejection),
}

/// Write `payload` under the estate data envelope, atomically (rules
/// 1, 4, 5). `updated_at` is an RFC3339 timestamp chosen by the caller
/// so tests stay deterministic. `ver` must be the kit's
/// `SCHEMA_VERSION` (envelopes are v1 estate-wide).
///
/// # Errors
///
/// Fails on serialization or atomic-write errors only.
pub fn save<T: serde::Serialize>(
    path: &Path,
    kind: &str,
    ver: u32,
    updated_at: &str,
    payload: &T,
) -> Result<(), EnvelopeError> {
    debug_assert_eq!(ver, estate_data_kit::SCHEMA_VERSION, "envelope ver drift");
    estate_data_kit::save_with_stamp(path, kind, payload, updated_at)
        .map_err(|e| EnvelopeError::Serialize(e.to_string()))
}

/// Load and validate a file written by [`save`] (rules 1, 2, 3, 6).
/// Rejections are logged loudly and returned; the caller starts empty.
///
/// # Errors
///
/// Fails only on I/O errors reading the file.
pub fn load<T: for<'de> Deserialize<'de>>(
    path: &Path,
    kind: &str,
    _max_known_ver: u32,
) -> Result<LoadOutcome<T>, EnvelopeError> {
    match estate_data_kit::load(path, kind) {
        Ok(Some(data)) => Ok(LoadOutcome::Present(data)),
        Ok(None) => Ok(LoadOutcome::Missing),
        Err(estate_data_kit::DataFmtError::NotEstateData) => Ok(reject::<T>(
            path,
            kind,
            "not-envelope",
            "fmt is not estate.data",
        )),
        Err(estate_data_kit::DataFmtError::KindMismatch { expected, found }) => Ok(reject::<T>(
            path,
            kind,
            "kind-mismatch",
            format!("file kind '{found}' but loader wanted '{expected}'"),
        )),
        Err(estate_data_kit::DataFmtError::NewerVersion { found, known }) => Ok(reject::<T>(
            path,
            kind,
            "newer-version",
            format!("file ver {found} > known {known}"),
        )),
        Err(estate_data_kit::DataFmtError::Corrupt(detail)) => {
            Ok(reject::<T>(path, kind, "corrupt-json", detail))
        }
        Err(estate_data_kit::DataFmtError::Io(why)) => Err(EnvelopeError::Io(why)),
    }
}

/// Loud rejection: log at warn with path/kind/reason, return the typed
/// outcome (rule 6 — state loss is never silent, never a crash).
fn reject<T: for<'de> Deserialize<'de>>(
    path: &Path,
    kind: &str,
    reason: &str,
    detail: impl Into<String>,
) -> LoadOutcome<T> {
    let detail = detail.into();
    tracing::warn!(
        path = %path.display(),
        kind = kind,
        reason,
        "estate.data state rejected; starting empty (loud state loss)"
    );
    LoadOutcome::Rejected(Rejection {
        reason: reason.to_string(),
        detail,
    })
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

    const KIND: &str = "opphub.test";
    const VER: u32 = 1;

    #[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct Payload {
        items: std::collections::BTreeMap<String, u32>,
    }

    fn payload() -> Payload {
        Payload {
            items: [("b".to_string(), 2), ("a".to_string(), 1)]
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn round_trips_and_bytes_are_deterministic() {
        let dir = tempfile::tempdir();
        let dir = dir.map_err(|_| ()).unwrap();
        let p = dir.path().join(format!("{KIND}.json"));
        save(&p, KIND, VER, "2026-12-22T00:00:00Z", &payload()).unwrap();
        save(&p, KIND, VER, "2026-12-22T00:00:00Z", &payload()).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        // Pretty, deterministic, envelope-first.
        let raw = std::str::from_utf8(&bytes).unwrap();
        assert!(raw.starts_with("{\n  \"fmt\": \"estate.data\""));
        let loaded = load::<Payload>(&p, KIND, VER).unwrap();
        assert_eq!(loaded, LoadOutcome::Present(payload()));
    }

    #[test]
    fn missing_file_is_missing_not_loud() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("absent.json");
        assert_eq!(
            load::<Payload>(&p, KIND, VER).unwrap(),
            LoadOutcome::Missing
        );
    }

    #[test]
    fn bare_blob_is_rejected_as_corrupt() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("blob.json");
        std::fs::write(&p, br#"{"items":{}}"#).unwrap();
        match load::<Payload>(&p, KIND, VER).unwrap() {
            LoadOutcome::Rejected(r) => assert_eq!(r.reason, "corrupt-json"),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn wrong_format_tag_is_rejected_as_not_envelope() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("wrong-fmt.json");
        std::fs::write(
            &p,
            br#"{"fmt":"other.data","ver":1,"kind":"opphub.test","updated_at":"","data":{}}"#,
        )
        .unwrap();
        match load::<Payload>(&p, KIND, VER).unwrap() {
            LoadOutcome::Rejected(r) => assert_eq!(r.reason, "not-envelope"),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn kind_mismatch_is_rejected() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("other.json");
        save(&p, "opphub.other", VER, "2026-12-22T00:00:00Z", &payload()).unwrap();
        match load::<Payload>(&p, KIND, VER).unwrap() {
            LoadOutcome::Rejected(r) => assert_eq!(r.reason, "kind-mismatch"),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn newer_version_is_rejected_loudly() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("newver.json");
        // hand-write a v99 envelope (the kit writes v1 only)
        std::fs::write(
            &p,
            br#"{"fmt":"estate.data","ver":99,"kind":"opphub.test","updated_at":"","data":{"items":{}}}"#,
        )
        .unwrap();
        match load::<Payload>(&p, KIND, VER).unwrap() {
            LoadOutcome::Rejected(r) => assert_eq!(r.reason, "newer-version"),
            other => panic!("expected rejection, got {other:?}"),
        }
    }

    #[test]
    fn corrupt_json_is_rejected() {
        let dir = tempfile::tempdir().map_err(|_| ()).unwrap();
        let p = dir.path().join("torn.json");
        std::fs::write(&p, br#"{"fmt":"estate.data", "ver""#).unwrap();
        match load::<Payload>(&p, KIND, VER).unwrap() {
            LoadOutcome::Rejected(r) => assert_eq!(r.reason, "corrupt-json"),
            other => panic!("expected rejection, got {other:?}"),
        }
    }
}
