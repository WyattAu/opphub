# 0014 — Hand-rolled RFC 5545 ICS subset for calendar export

Date: 2026-12-22

## Status

Accepted

## Context

The timetable's most useful output is a calendar users can subscribe to.
Full RFC 5545 is famously deep (recurrence rules, timezones, VTIMEZONE
pollution, iCalendar-RSCALE); crates covering it (`ics`, `icalendar`) are
generic and would be among the heavier dependencies in this repo. The
estate has no ICS kit (survey: text-kit covers HTML/percent/slug
primitives only).

## Decision

- Hand-roll the *subset* opphub needs: `VCALENDAR` with flat `VEVENT`s,
  date-only `DTSTART` (`VALUE=DATE`), `UID` from `text-kit::slugify`
  (deterministic), `SUMMARY`/`DESCRIPTION`/`URL`, `DTSTAMP` fed by the
  injected today (deterministic output, ADR-0008).
- Correctness where the format actually bites, each with a named test:
  - CRLF line endings everywhere (REQ-OPP-007),
  - TEXT escaping of `\ ; ,` and newlines (T6: source-supplied titles
    cannot corrupt structure),
  - 75-octet line folding on character boundaries (UTF-8 never torn),
  - deterministic bytes for equal inputs.
- Exports are artifacts, not state: no estate.data envelope, but still
  written atomically (a crash must not leave a torn calendar users
  subscribe to).

## Consequences

- Zero new dependencies for export; the whole writer is ~100 tested lines.
- We do not emit recurrence, timezones, or alarms — a subscription to
  opphub.ics shows all-day dated events; that is the honest scope of the
  data model (deadlines are dates, ADR-0010).
- If richer calendars (timezone-aware, recurring) ever become a need, the
  decision re-opens with `icalendar` as the default candidate; the escape
  is cheap because `ics()` is one pure function with one call site.
