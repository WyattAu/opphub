#![forbid(unsafe_code)]
//! The timetable: turn stored deadlines, open dates, and start dates
//! into a week-bucketed calendar view and an RFC 5545 ICS feed
//! (ADR-0014, REQ-OPP-006/007).
//!
//! Every date-bearing field of a record yields up to three calendar
//! entries (opens / deadline / starts). Weeks start Monday (ISO);
//! conflicts are dates carrying more than one entry — the "three
//! deadlines on Friday" alarm.

pub mod rss;

use civil_date::CivilDate;
use opphub_core::date::{days_between, week_start};
use opphub_core::model::Kind;
use opphub_core::store::Store;

/// Which date of a record produced the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    /// Applications open.
    Opens,
    /// Application deadline.
    Deadline,
    /// Programme / course starts.
    Starts,
}

impl EntryKind {
    /// The prefix used in calendar summaries (`"Deadline: …"`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::Opens => "Opens",
            EntryKind::Deadline => "Deadline",
            EntryKind::Starts => "Starts",
        }
    }
}

/// One dated calendar entry derived from a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The calendar date.
    pub date: CivilDate,
    /// Which date field this is.
    pub entry_kind: EntryKind,
    /// The record's kind.
    pub opp_kind: Kind,
    /// Record title.
    pub title: String,
    /// Record organisation, when known.
    pub org: Option<String>,
    /// Record URL.
    pub url: String,
}

/// All date-bearing entries from a store, sorted by date then entry
/// kind then title (REQ-OPP-006).
#[must_use]
pub fn entries(store: &Store) -> Vec<Entry> {
    let mut out = Vec::new();
    for opp in store.iter() {
        let mut add = |date: Option<CivilDate>, entry_kind: EntryKind| {
            if let Some(date) = date {
                out.push(Entry {
                    date,
                    entry_kind,
                    opp_kind: opp.kind,
                    title: opp.title.clone(),
                    org: opp.org.clone(),
                    url: opp.url.clone(),
                });
            }
        };
        add(opp.opens(), EntryKind::Opens);
        add(opp.closes(), EntryKind::Deadline);
        add(opp.starts(), EntryKind::Starts);
    }
    out.sort_by(|a, b| {
        a.date
            .to_days()
            .cmp(&b.date.to_days())
            .then_with(|| a.entry_kind.cmp(&b.entry_kind))
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}

/// A Monday-anchored week of entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Week {
    /// The Monday this week starts on.
    pub start: CivilDate,
    /// Entries whose date falls inside the week, date-sorted.
    pub entries: Vec<Entry>,
}

/// Bucket entries into `count` consecutive weeks starting at the week
/// containing `from` (Monday-anchored; REQ-OPP-006). Entries outside
/// the window are dropped — the view is explicit about its horizon.
#[must_use]
pub fn weeks(all: &[Entry], from: CivilDate, count: u32) -> Vec<Week> {
    let horizon = week_start(from).to_days() + i64::from(count) * 7;
    let mut out: Vec<Week> = (0..i64::from(count))
        .map(|i| Week {
            start: CivilDate::from_days(week_start(from).to_days() + i * 7),
            entries: Vec::new(),
        })
        .collect();
    for entry in all {
        let ws = week_start(entry.date).to_days();
        if ws < week_start(from).to_days() || ws >= horizon {
            continue;
        }
        let index = usize::try_from((ws - week_start(from).to_days()) / 7).unwrap_or(0);
        if let Some(bucket) = out.get_mut(index) {
            bucket.entries.push(entry.clone());
        }
    }
    out
}

/// Dates carrying more than one entry — the collision alarm
/// (REQ-OPP-006).
#[must_use]
pub fn conflicts(all: &[Entry]) -> Vec<(CivilDate, Vec<Entry>)> {
    use std::collections::BTreeMap;
    let mut by_date: BTreeMap<i64, Vec<Entry>> = BTreeMap::new();
    for entry in all {
        by_date
            .entry(entry.date.to_days())
            .or_default()
            .push(entry.clone());
    }
    by_date
        .into_iter()
        .filter(|(_, es)| es.len() > 1)
        .map(|(z, es)| (CivilDate::from_days(z), es))
        .collect()
}

/// `yyyymmdd` for ICS `VALUE=DATE` forms.
fn ics_date(d: CivilDate) -> String {
    format!("{:04}{:02}{:02}", d.year(), d.month(), d.day())
}

/// RFC 5545 TEXT escaping: backslash, semicolon, comma, newline.
#[must_use]
pub fn escape_ics_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// RFC 5545 line folding: content lines are at most 75 octets;
/// continuations begin with a single space. Folding splits on
/// character boundaries (multi-byte UTF-8 never torn), so a line may
/// end slightly under the limit.
#[must_use]
pub fn fold_ics_line(line: &str) -> String {
    const LIMIT: usize = 75;
    let mut out = String::with_capacity(line.len() + line.len() / 74 * 2);
    let mut width = 0usize;
    let mut first = true;
    for c in line.chars() {
        let len = c.len_utf8();
        let room = if first { LIMIT } else { LIMIT - 1 }; // continuation lines carry a leading space
        if width + len > room {
            out.push_str("\r\n ");
            width = 1;
            first = false;
        }
        out.push(c);
        width += len;
    }
    out
}

/// Compose one VEVENT block for an entry.
fn vevent(entry: &Entry, today: CivilDate) -> String {
    use std::fmt::Write as _;
    let uid = format!(
        "{}-{}@opphub",
        entry.entry_kind.as_str().to_lowercase(),
        text_kit::slugify(&format!("{} {}", entry.opp_kind.as_str(), entry.title))
    );
    let mut summary = format!("{}: {}", entry.entry_kind.as_str(), entry.title);
    if let Some(org) = &entry.org {
        let _ = write!(summary, " ({org})");
    }
    let mut description = format!("kind: {}", entry.opp_kind.as_str());
    if let Some(org) = &entry.org {
        let _ = writeln!(description, "\norg: {org}");
    }
    let _ = write!(description, "\nurl: {}", entry.url);
    let mut lines = vec![
        "BEGIN:VEVENT".to_string(),
        format!("UID:{uid}"),
        format!("DTSTAMP;VALUE=DATE:{}", ics_date(today)),
        format!("DTSTART;VALUE=DATE:{}", ics_date(entry.date)),
        format!("SUMMARY:{}", escape_ics_text(&summary)),
        format!("DESCRIPTION:{}", escape_ics_text(&description)),
        format!("URL:{}", entry.url),
        "END:VEVENT".to_string(),
    ];
    for line in &mut lines {
        *line = fold_ics_line(line);
    }
    lines.join("\r\n")
}

/// Render the whole calendar as ICS (RFC 5545 subset: VCALENDAR with
/// VEVENTs; date-only values; CRLF line endings). Deterministic:
/// `today` only feeds DTSTAMP, so the same inputs yield the same
/// bytes (REQ-OPP-007).
#[must_use]
pub fn ics(all: &[Entry], today: CivilDate) -> String {
    let head = [
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//WyattAu//opphub//EN".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
    ];
    let mut body: Vec<String> = head.into_iter().map(|l| fold_ics_line(&l)).collect();
    for entry in all {
        body.push(vevent(entry, today));
    }
    body.push(fold_ics_line("END:VCALENDAR"));
    let mut out = body.join("\r\n");
    out.push_str("\r\n");
    out
}

/// Weekday names, Monday-first (index into [`weekday_monday0`]).
const WEEKDAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Human-readable week grid for the terminal. Days with entries are
/// listed with `[deadline]`-style markers; `today` gets a `←` pointer.
#[must_use]
pub fn render_weeks(weeks: &[Week], today: CivilDate) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for week in weeks {
        let _ = writeln!(
            out,
            "Week of {:04}-{:02}-{:02}",
            week.start.year(),
            week.start.month(),
            week.start.day()
        );
        if week.entries.is_empty() {
            let _ = writeln!(out, "  (nothing scheduled)");
            continue;
        }
        for entry in &week.entries {
            let dow = WEEKDAY_NAMES
                .get(
                    usize::try_from(opphub_core::date::weekday_monday0(entry.date))
                        .unwrap_or_default(),
                )
                .copied()
                .unwrap_or("???");
            let marker = if days_between(today, entry.date) == 0 {
                " ←today"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "  {} {:04}-{:02}-{:02} [{}] {} — {}{}",
                dow,
                entry.date.year(),
                entry.date.month(),
                entry.date.day(),
                entry.entry_kind.as_str(),
                entry.opp_kind.as_str(),
                entry.title,
                marker,
            );
        }
    }
    out
}

/// Data freshness (roadmap #12): days since the newest `seen_on` in
/// the store. `None` when the store is empty.
#[must_use]
pub fn freshness(store: &Store, today: CivilDate) -> Option<i64> {
    store
        .iter()
        .filter_map(opphub_core::model::Opportunity::seen)
        .map(|seen| opphub_core::date::days_between(seen, today))
        .min()
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::panic,
        clippy::default_trait_access,
        clippy::field_reassign_with_default,
        clippy::indexing_slicing,
        clippy::assert_is_empty
    )]
    fn cd(y: i64, m: u32, d: u32) -> CivilDate {
        CivilDate::new(y, m, d).unwrap()
    }

    use opphub_core::model::OpportunityId;

    fn opp_with_dates(closes: Option<CivilDate>, starts: Option<CivilDate>) -> Opportunity {
        opp_with_id(closes, starts, "intern")
    }

    fn opp_with_id(
        closes: Option<CivilDate>,
        starts: Option<CivilDate>,
        slug: &str,
    ) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(uuid::Uuid::from_u128(42)),
            kind: Kind::Internship,
            title: "Summer Internship".to_string(),
            org: Some("Acme; Ltd".to_string()),
            url: format!("https://acme.example/{slug}"),
            location: None,
            description: None,
            tags: Default::default(),
            opens_on: None,
            closes_on: closes.map(Ymd::from),
            starts_on: starts.map(Ymd::from),
            source_id: "t".to_string(),
            seen_on: Ymd {
                year: 2026,
                month: 12,
                day: 22,
            },
        }
    }

    fn store_with(closes: Option<CivilDate>, starts: Option<CivilDate>) -> Store {
        let mut store = Store::new();
        store.merge([opp_with_dates(closes, starts)]);
        store
    }

    use super::*;
    use opphub_core::date::Ymd;
    use opphub_core::model::Opportunity;

    #[test]
    fn entries_come_out_sorted_and_complete() {
        let store = store_with(Some(cd(2027, 1, 15)), Some(cd(2027, 6, 28)));
        let all = entries(&store);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].entry_kind, EntryKind::Deadline);
        assert_eq!(all[0].date, cd(2027, 1, 15));
        assert_eq!(all[1].entry_kind, EntryKind::Starts);
    }

    #[test]
    fn weeks_bucket_monday_anchored_and_clip_horizon() {
        // 2026-12-22 is a Tuesday; its Monday is 2026-12-21.
        let from = cd(2026, 12, 22);
        let mut store = Store::new();
        store.merge([
            opp_with_id(Some(cd(2026, 12, 24)), None, "a"), // week 0
            opp_with_id(Some(cd(2027, 1, 5)), None, "b"),   // week 2
            opp_with_id(Some(cd(2026, 12, 1)), None, "c"),  // before window
        ]);
        let ws = weeks(&entries(&store), from, 3);
        assert_eq!(ws.len(), 3);
        assert_eq!(ws[0].start, cd(2026, 12, 21));
        assert_eq!(ws[0].entries.len(), 1);
        assert!(ws[1].entries.is_empty());
        assert_eq!(ws[2].entries.len(), 1);
        // Week 3 (2027-01-11) would exist but horizon is 3 weeks.
        assert_eq!(ws[2].start, cd(2027, 1, 4));
    }

    #[test]
    fn conflicts_detect_colliding_deadlines() {
        let mut store = Store::new();
        store.merge([
            opp_with_id(Some(cd(2027, 2, 1)), None, "d1"),
            {
                let mut o = opp_with_id(Some(cd(2027, 2, 1)), None, "d2");
                o.title = "Second internship".to_string();
                o
            },
            opp_with_id(Some(cd(2027, 3, 1)), None, "d3"),
        ]);
        let cs = conflicts(&entries(&store));
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].0, cd(2027, 2, 1));
        assert_eq!(cs[0].1.len(), 2);
    }

    #[test]
    fn ics_escapes_semicolons_commas_and_newlines() {
        assert_eq!(escape_ics_text("a;b,c"), "a\\;b\\,c");
        assert_eq!(escape_ics_text("line\nbreak"), "line\\nbreak");
        assert_eq!(escape_ics_text("back\\slash"), "back\\\\slash");
        assert_eq!(escape_ics_text("cr\rkept"), "crkept");
    }

    #[test]
    fn ics_output_is_well_formed_and_deterministic() {
        let mut store = Store::new();
        store.merge([opp_with_dates(Some(cd(2027, 1, 15)), None)]);
        let all = entries(&store);
        let a = ics(&all, cd(2026, 12, 22));
        let b = ics(&all, cd(2026, 12, 22));
        assert_eq!(a, b);
        assert!(a.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(a.contains("SUMMARY:Deadline: Summer Internship (Acme\\; Ltd)"));
        assert!(a.contains("DTSTART;VALUE=DATE:20270115"));
        assert!(a.contains("UID:deadline-internship-summer-internship@opphub"));
        assert!(a.ends_with("END:VCALENDAR\r\n"));
    }

    #[test]
    fn long_lines_fold_under_75_octets() {
        let long = format!("SUMMARY:{}", "x".repeat(200));
        let folded = fold_ics_line(&long);
        for line in folded.split("\r\n") {
            assert!(line.len() <= 75, "line is {} octets", line.len());
            if line != folded.split("\r\n").next().unwrap() {
                assert!(
                    line.starts_with(' '),
                    "continuation missing space: {line:?}"
                );
            }
        }
        // UTF-8 is never torn.
        let utf8 = format!("SUMMARY:{}", "é".repeat(60)); // 2 bytes each
        let folded = fold_ics_line(&utf8);
        for line in folded.split("\r\n") {
            assert!(std::str::from_utf8(line.as_bytes()).is_ok());
        }
    }

    #[test]
    fn render_marks_today_and_empty_weeks() {
        let mut store = Store::new();
        store.merge([opp_with_dates(Some(cd(2026, 12, 22)), None)]);
        let ws = weeks(&entries(&store), cd(2026, 12, 22), 2);
        let text = render_weeks(&ws, cd(2026, 12, 22));
        assert!(text.contains("←today"));
        assert!(text.contains("(nothing scheduled)"));
        assert!(text.contains("[Deadline] internship — Summer Internship"));
    }
}
