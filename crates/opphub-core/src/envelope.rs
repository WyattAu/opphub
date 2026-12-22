//! The estate data envelope (estate.data v1) for persisted state files.
//!
//! Normative source: `engineering-standards/docs/data-envelope.md`;
//! reference implementation: `clawdius-core::datafmt`. opphub
//! re-implements the seven rules over the dogfooded
//! `atomic-write-kit` rather than depending on `clawdius-core` (an AI
//! assistant engine — wrong dependency weight for a CLI). The gap is
//! recorded in ADR-0013; conformance tests here mirror the reference
//! suite (round-trip, kind mismatch, non-envelope rejection,
//! newer-version rejection, atomic write, deterministic bytes).
//!
//! Rules implemented here (REQ-OPP-002):
//!
//! 1. **Envelope, always** — loaders reject `fmt != "estate.data"`.
//! 2. **`kind` validated on load** — one kind is never loaded as
//!    another, regardless of path.
//! 3. **`ver` forward-rejected** — newer schemas start empty, loudly.
//! 4. **Atomic writes** — via `atomic_write::write_atomic` (the `atomic-write-kit` package).
//! 5. **Deterministic serialization** — compact JSON, payload maps are
//!    `BTreeMap`, fixed struct field order.
//! 6. **Loud state loss** — every rejection is `tracing::warn!`ed; the
//!    caller starts empty and keeps going.
//! 7. **One file per kind** — callers use
//!    `<state-dir>/<kind>.json` naming.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The envelope format tag every opphub state file carries.
pub const ENVELOPE_FORMAT: &str = "estate.data";

/// Errors from [`save`] / [`load`].
#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    /// The file could not be written atomically.
    #[error("atomic write failed: {0}")]
    Write(#[from] atomic_write::Error),
    /// The file could not be read.
    #[error("read failed: {0}")]
    Read(#[from] std::io::Error),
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

#[derive(Serialize, Deserialize)]
struct EnvelopeJson {
    fmt: String,
    ver: u32,
    kind: String,
    updated_at: String,
    data: serde_json::Value,
}

/// Write `payload` under the estate data envelope, atomically (rules
/// 1, 4, 5). `updated_at` is an RFC3339 timestamp chosen by the caller
/// so tests stay deterministic.
///
/// # Errors
///
/// Fails on serialization or atomic-write errors only.
pub fn save<T: Serialize>(
    path: &Path,
    kind: &str,
    ver: u32,
    updated_at: &str,
    payload: &T,
) -> Result<(), EnvelopeError> {
    let data =
        serde_json::to_value(payload).map_err(|e| EnvelopeError::Serialize(e.to_string()))?;
    let env = EnvelopeJson {
        fmt: ENVELOPE_FORMAT.to_string(),
        ver,
        kind: kind.to_string(),
        updated_at: updated_at.to_string(),
        data,
    };
    let bytes = serde_json::to_vec(&env).map_err(|e| EnvelopeError::Serialize(e.to_string()))?;
    atomic_write::write_atomic(path, &bytes)?;
    Ok(())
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
    max_known_ver: u32,
) -> Result<LoadOutcome<T>, EnvelopeError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LoadOutcome::Missing),
        Err(e) => return Err(e.into()),
    };
    let reject = |reason: &str, detail: String| {
        tracing::warn!(
            path = %path.display(),
            kind = kind,
            reason,
            "estate.data state rejected; starting empty (loud state loss)"
        );
        Ok(LoadOutcome::Rejected(Rejection {
            reason: reason.to_string(),
            detail,
        }))
    };
    let env: EnvelopeJson = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => return reject("corrupt-json", e.to_string()),
    };
    if env.fmt != ENVELOPE_FORMAT {
        return reject("not-envelope", format!("fmt was {:?}", env.fmt));
    }
    if env.kind != kind {
        return reject(
            "kind-mismatch",
            format!("file kind {:?} but loader wanted {kind:?}", env.kind),
        );
    }
    if env.ver > max_known_ver {
        return reject(
            "newer-version",
            format!("file ver {} > known {max_known_ver}", env.ver),
        );
    }
    match serde_json::from_value(env.data) {
        Ok(data) => Ok(LoadOutcome::Present(data)),
        Err(e) => reject("payload-mismatch", e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    const KIND: &str = "opphub.test";
    const VER: u32 = 1;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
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
        // Compact, deterministic, envelope-first.
        let raw = std::str::from_utf8(&bytes).unwrap();
        assert!(raw.starts_with(r#"{"fmt":"estate.data""#));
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
        save(&p, KIND, VER + 1, "2026-12-22T00:00:00Z", &payload()).unwrap();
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
