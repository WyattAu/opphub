//! RSS 2.0 output feed (roadmap #87): postings newest-seen first as a
//! subscribable feed. Hand-rolled like the ICS writer — the estate has
//! no RSS-kit, and a feed writer is ~80 lines against a dependency.
//!
//! Deterministic: same postings + order produce identical bytes.
//! Escaping via `text-kit::escape_xml`; CRLF line endings.

use opphub_core::model::Opportunity;
use std::fmt::Write as _;

/// RFC 822 date from a civil date (date-only, midnight UTC).
fn rfc822(d: civil_date::CivilDate) -> String {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let dow_idx = usize::try_from(opphub_core::date::weekday_monday0(d)).unwrap_or_default();
    let mon_idx = usize::try_from(d.month().saturating_sub(1)).unwrap_or_default();
    let dow = DAYS.get(dow_idx).copied().unwrap_or("Mon");
    let month = MONTHS.get(mon_idx).copied().unwrap_or("Jan");
    format!("{dow}, {:02} {month} {:04} 00:00:00 GMT", d.day(), d.year())
}

/// Render the feed: postings sorted newest-seen first, `limit` capped.
#[must_use]
pub fn feed(opps: &[Opportunity], channel_title: &str, channel_link: &str, limit: usize) -> String {
    let mut sorted: Vec<&Opportunity> = opps.iter().collect();
    sorted.sort_by(|a, b| {
        b.seen_on
            .cmp(&a.seen_on)
            .then_with(|| a.title.cmp(&b.title))
    });
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<rss version=\"2.0\">\r\n<channel>\r\n",
    );
    let _ = write!(
        out,
        "<title>{}</title>\r\n<link>{}</link>\r\n<description>{}</description>\r\n",
        text_kit::escape_xml(channel_title),
        text_kit::escape_xml(channel_link),
        text_kit::escape_xml(channel_title),
    );
    for opp in sorted.iter().take(limit) {
        let mut summary = format!("[{}] {}", opp.kind.as_str(), opp.title);
        if let Some(org) = &opp.org {
            let _ = write!(summary, " — {org}");
        }
        let _ = write!(
            out,
            "<item>\r\n<title>{}</title>\r\n<link>{}</link>\r\n<guid>{}</guid>\r\n",
            text_kit::escape_xml(&summary),
            text_kit::escape_xml(&opp.url),
            text_kit::escape_xml(&opp.url),
        );
        if let Some(seen) = opp.seen() {
            let _ = write!(out, "<pubDate>{}</pubDate>\r\n", rfc822(seen));
        }
        if let Some(desc) = &opp.description {
            let _ = write!(
                out,
                "<description>{}</description>\r\n",
                text_kit::escape_xml(desc)
            );
        }
        out.push_str("</item>\r\n");
    }
    out.push_str("</channel>\r\n</rss>\r\n");
    out
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::items_after_statements
    )]
    use super::*;
    use opphub_core::date::Ymd;
    use opphub_core::model::{Kind, Opportunity, OpportunityId};
    use opphub_core::store::ymd_of;

    fn opp(title: &str, url: &str, seen: Ymd) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(uuid::Uuid::from_u128(7)),
            kind: Kind::Job,
            title: title.to_string(),
            org: Some("Acme & Co".to_string()),
            url: url.to_string(),
            location: None,
            description: Some("Rust & web platform work".to_string()),
            tags: std::collections::BTreeSet::default(),
            opens_on: None,
            closes_on: None,
            starts_on: None,
            source_id: "t".to_string(),
            seen_on: seen,
        }
    }

    #[test]
    fn feed_is_escaped_newest_first_and_deterministic() {
        let opps = vec![
            opp(
                "Senior <Rust> Engineer; apply \"now\"",
                "https://ex/1?a=1&b=2",
                ymd_of(2027, 1, 15),
            ),
            opp("Older posting", "https://ex/2", ymd_of(2026, 11, 1)),
        ];
        let a = feed(&opps, "opphub & jobs", "https://opphub.example", 10);
        let b = feed(&opps, "opphub & jobs", "https://opphub.example", 10);
        assert_eq!(a, b);
        assert!(a.contains("<title>[job] Senior &lt;Rust&gt; Engineer; apply &quot;now&quot; — Acme &amp; Co</title>"));
        assert!(a.contains("<pubDate>Fri, 15 Jan 2027 00:00:00 GMT</pubDate>"));
        assert!(a.contains("<description>Rust &amp; web platform work</description>"));
        let new_pos = a.find("Senior &lt;").expect("new item");
        let old_pos = a.find("Older posting").expect("old item");
        assert!(new_pos < old_pos, "newest first");
        assert!(a.ends_with("</channel>\r\n</rss>\r\n"));
    }

    #[test]
    fn limit_caps_items() {
        let opps = vec![
            opp("A", "https://ex/a", ymd_of(2027, 1, 1)),
            opp("B", "https://ex/b", ymd_of(2027, 1, 2)),
        ];
        let feed = feed(&opps, "t", "l", 1);
        assert_eq!(feed.matches("<item>").count(), 1);
    }
}
