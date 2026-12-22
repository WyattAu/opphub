#![no_main]
//! Estate invariant: a parser either accepts or returns None/Err — never
//! panics, never aborts (THREAT-MODEL T1 / REQ-SEC-200). The two
//! untrusted-input surfaces in opphub are the date-text parser and the
//! JSON dot-path navigator; both get hammered here.

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = opphub_core::date::parse_date_text(s);
        let _ = opphub_core::date::month_from_name(s);
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
            let _ = opphub_scrape::json_source::get_path(&v, s);
        }
    }
});
