#![forbid(unsafe_code)]
//! Domain core for `opphub` — the estate opportunities aggregator
//! (jobs, hackathons, internships, spring weeks, apprenticeships,
//! degree apprenticeships, degrees).
//!
//! This crate owns four concerns, each one module:
//!
//! - [`model`]: the normalized [`model::Opportunity`] record, the seven
//!   [`model::Kind`]s, and the user [`model::Profile`].
//! - [`date`]: total civil-date parsing and arithmetic over the
//!   dogfooded `civil-date` kit (ADR-0009). Deadlines are dates, not
//!   timestamps — no timezone juggling anywhere in opphub.
//! - [`envelope`]: the estate data envelope (estate.data v1) for every
//!   persisted state file (ADR-0013).
//! - [`store`]: the deduplicated, deterministically serialized
//!   opportunity store (REQ-OPP-004).
//!
//! Scraping, ranking, and timetabling live in sibling crates;
//! everything they share (the model, dates, persistence) lives here.

pub mod date;
pub mod envelope;
pub mod model;
pub mod store;
