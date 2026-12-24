//! Total date parsing and arithmetic over the `civil-date` kit.
//!
//! Every function here is total: no panics on any input (REQ-SEC-200).
//! Parse failures return [`None`]; the caller records a scrape warning
//! and keeps going. All arithmetic uses Hinnant day numbers via
//! [`CivilDate::to_days`] / [`CivilDate::from_days`], which the kit
//! proves const-correct.

use std::time::{SystemTime, UNIX_EPOCH};

use civil_date::CivilDate;

/// A serde-friendly year-month-day triple.
///
/// `civil_date::CivilDate` carries no serde impls (it is `no_std`,
/// dependency-free), so persisted records store this triple and
/// convert at the boundary. REQ-OPP-002.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Ymd {
    /// Calendar year (e.g. 2027).
    pub year: i64,
    /// Month, 1-12.
    pub month: u32,
    /// Day of month, 1-31.
    pub day: u32,
}

impl From<CivilDate> for Ymd {
    fn from(d: CivilDate) -> Self {
        Self {
            year: d.year(),
            month: d.month(),
            day: d.day(),
        }
    }
}

impl TryFrom<Ymd> for CivilDate {
    type Error = InvalidDate;

    fn try_from(v: Ymd) -> Result<Self, Self::Error> {
        CivilDate::new(v.year, v.month, v.day).ok_or(InvalidDate)
    }
}

impl std::fmt::Display for Ymd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// A year-month-day triple that does not name a real civil date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid civil date")]
pub struct InvalidDate;

/// Parse a dash-separated ISO-style `YYYY-MM-DD` date (unpadded
/// `M`/`D` accepted — sources emit both). A trailing `T<time>` (with
/// optional `Z`/offset) is tolerated: real APIs emit ISO timestamps
/// for publication dates (caught by the remotive capture, REQ-OPP-003).
#[must_use]
pub fn parse_ymd(s: &str) -> Option<CivilDate> {
    let text = s.trim().split(['T', 't']).next().unwrap_or(s.trim());
    let text = text.trim_end_matches(['Z', 'z']);
    let mut parts = text.split('-');
    let y = parts.next()?.parse::<i64>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let d = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    CivilDate::new(y, m, d)
}

/// Month number from an English month name or three-letter abbreviation
/// (`January`, `jan`, `Sept`). Case-insensitive.
#[must_use]
pub fn month_from_name(s: &str) -> Option<u32> {
    match s.trim().to_ascii_lowercase().as_str() {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

/// Parse the date formats sources actually emit (REQ-OPP-003):
///
/// 1. ISO: `2027-01-15`
/// 2. UK numeric: `15/01/2027` (day first)
/// 3. UK long: `15 January 2027`, `15 Jan 2027`
/// 4. US long: `January 15, 2027`, `Jan 15, 2027`
///
/// Leading prose (`Closes: …`) is not parsed — callers strip labels
/// first. Unknown formats return `None`.
#[must_use]
pub fn parse_date_text(s: &str) -> Option<CivilDate> {
    let text = s.trim();
    if let Some(d) = parse_ymd(text) {
        return Some(d);
    }
    // UK numeric day/month/year.
    let numeric: Vec<&str> = text.split('/').collect();
    if numeric.len() == 3 {
        let part = |i: usize| numeric.get(i).map(|t| t.trim());
        let d = part(0).and_then(|t| t.parse::<u32>().ok())?;
        let m = part(1).and_then(|t| t.parse::<u32>().ok())?;
        let y = part(2).and_then(|t| t.parse::<i64>().ok())?;
        return CivilDate::new(y, m, d);
    }
    // Word forms: "15 January 2027" then "January 15, 2027".
    let tokens: Vec<&str> = text
        .split([' ', ',', '\t'])
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() == 3 {
        let a = tokens.first().copied();
        let b = tokens.get(1).copied();
        let c = tokens.get(2).copied();
        if let (Some(a), Some(b), Some(c)) = (a, b, c) {
            if let (Ok(d), Some(m), Ok(y)) =
                (a.parse::<u32>(), month_from_name(b), c.parse::<i64>())
            {
                return CivilDate::new(y, m, d);
            }
            if let (Some(m), Ok(d), Ok(y)) =
                (month_from_name(a), b.parse::<u32>(), c.parse::<i64>())
            {
                return CivilDate::new(y, m, d);
            }
        }
    }
    None
}

/// Weekday as ISO-style index, Monday = 0 .. Sunday = 6.
///
/// Hinnant day number 0 is 1970-01-01, a Thursday, so the mapping is
/// `(days + 3) mod 7` — verified by the round-trip tests.
#[must_use]
pub fn weekday_monday0(d: CivilDate) -> u32 {
    let z = d.to_days();
    u32::try_from((z + 3).rem_euclid(7)).unwrap_or_default()
}

/// Date `n` days after `d` (negative `n` goes back).
#[must_use]
pub fn add_days(d: CivilDate, n: i64) -> CivilDate {
    CivilDate::from_days(d.to_days() + n)
}

/// Signed day difference `later - earlier`.
#[must_use]
pub fn days_between(earlier: CivilDate, later: CivilDate) -> i64 {
    later.to_days() - earlier.to_days()
}

/// Today's civil date in UTC, from the system clock.
///
/// Testable code paths take a `today: CivilDate` parameter; only the
/// CLI boundary calls this.
#[must_use]
pub fn today() -> CivilDate {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or_default())
        .unwrap_or_default();
    CivilDate::from_days(secs / 86_400)
}

/// The Monday on or before `d`.
#[must_use]
pub fn week_start(d: CivilDate) -> CivilDate {
    add_days(d, -i64::from(weekday_monday0(d)))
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

    #[test]
    fn iso_parses_and_rejects_garbage() {
        assert_eq!(parse_ymd("2027-01-15"), Some(cd(2027, 1, 15)));
        assert_eq!(parse_ymd("2027-1-15"), Some(cd(2027, 1, 15))); // unpadded ok
        assert_eq!(parse_ymd("not-a-date"), None);
        assert_eq!(parse_ymd("2027-13-40"), None);
        assert_eq!(parse_ymd("2027-01-15-extra"), None);
    }

    #[test]
    fn date_text_handles_all_documented_formats() {
        let want = Some(cd(2027, 1, 15));
        assert_eq!(parse_date_text("2027-01-15"), want);
        assert_eq!(parse_date_text("15/01/2027"), want);
        assert_eq!(parse_date_text("15 January 2027"), want);
        assert_eq!(parse_date_text("15 Jan 2027"), want);
        assert_eq!(parse_date_text("January 15, 2027"), want);
        assert_eq!(parse_date_text("  Jan 15 2027 "), want);
        assert_eq!(parse_date_text("Closes: 15 January 2027"), None);
        assert_eq!(parse_date_text(""), None);
        assert_eq!(parse_date_text("32 Octember 2027"), None);
    }

    #[test]
    fn weekday_matches_known_dates() {
        // 1970-01-01 was a Thursday (index 3).
        assert_eq!(weekday_monday0(cd(1970, 1, 1)), 3);
        // 2026-12-22 (today at authoring time) is a Tuesday (index 1).
        assert_eq!(weekday_monday0(cd(2026, 12, 22)), 1);
    }

    #[test]
    fn add_and_diff_days_round_trip() {
        let d = cd(2026, 12, 31);
        let next = add_days(d, 1);
        assert_eq!(next, cd(2027, 1, 1));
        assert_eq!(days_between(d, next), 1);
        assert_eq!(days_between(next, d), -1);
    }

    #[test]
    fn week_start_snaps_to_monday() {
        // 2026-12-22 is a Tuesday; its week starts Monday 2026-12-21.
        let t = cd(2026, 12, 22);
        let mon = week_start(t);
        assert_eq!(mon, cd(2026, 12, 21));
        assert_eq!(weekday_monday0(mon), 0);
    }

    /// Real-world deadline-string corpus (roadmap #36): the formats
    /// UK careers sources actually emit, plus the noise that must
    /// parse to `None`.
    #[test]
    fn date_corpus_covers_real_world_formats() {
        let want = |y: i64, m: u32, d: u32| Some(cd(y, m, d));
        let cases: &[(&str, Option<CivilDate>)] = &[
            ("2027-01-15", want(2027, 1, 15)),
            ("2027-1-5", want(2027, 1, 5)),              // unpadded
            ("2026-12-18T17:17:18", want(2026, 12, 18)), // ISO timestamp (remotive)
            ("2027-03-01T09:00:00Z", want(2027, 3, 1)),  // ISO timestamp + Z
            ("15/01/2027", want(2027, 1, 15)),
            ("1/9/2027", want(2027, 9, 1)), // UK day-first, unpadded
            ("15 January 2027", want(2027, 1, 15)),
            ("15 Jan 2027", want(2027, 1, 15)),
            ("1 Sep 2027", want(2027, 9, 1)),
            ("January 15, 2027", want(2027, 1, 15)),
            ("Jan 15 2027", want(2027, 1, 15)),
            ("31 Dec 2027", want(2027, 12, 31)),
            ("Sept 30 2027", want(2027, 9, 30)), // Sept abbreviation
            // Noise: must NOT parse (TBC/rolling pages are common).
            ("TBC", None),
            ("Rolling", None),
            ("See website", None),
            ("", None),
            ("31/02/2027", None), // impossible day
            ("13/13/2027", None), // impossible month
        ];
        for (text, expected) in cases {
            assert_eq!(parse_date_text(text), *expected, "case: {text:?}");
        }
    }

    #[test]
    fn ymd_round_trips_through_civil_date() {
        let d = cd(2027, 2, 28);
        let ymd = Ymd::from(d);
        assert_eq!(CivilDate::try_from(ymd), Ok(d));
        assert_eq!(
            CivilDate::try_from(Ymd {
                year: 2027,
                month: 2,
                day: 29
            }),
            Err(InvalidDate)
        );
    }
}
