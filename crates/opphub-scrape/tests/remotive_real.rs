//! Real-body regression suite (roadmap #30/#111): the fixture is a
//! trimmed capture of the remotive public API (2026-12-23, 5 jobs).
//! If remotive changes shape, THIS test fails before the nightly
//! scrape produces silent garbage.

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

use opphub_core::date::Ymd;
use opphub_core::model::{Kind, OpportunityId};
use opphub_scrape::json_source::{JsonFieldPaths, JsonSource};
use opphub_scrape::source::SourceConfig;

fn source() -> SourceConfig {
    SourceConfig::Json(JsonSource {
        id: "remotive".to_string(),
        url: "https://remotive.com/api/remote-jobs?limit=20".to_string(),
        kind: Kind::Job,
        headers: Default::default(),
        item_path: Some("jobs".to_string()),
        pages: None,
        page_param: "page".to_string(),
        fields: JsonFieldPaths {
            title: "title".to_string(),
            url: "url".to_string(),
            org: Some("company_name".to_string()),
            location: Some("candidate_required_location".to_string()),
            description: Some("description".to_string()),
            tags: Some("tags".to_string()),
            opens_on: Some("publication_date".to_string()),
            closes_on: None,
            starts_on: None,
            kind: None,
        },
    })
}

fn counter() -> impl FnMut() -> OpportunityId {
    let mut n = 0u128;
    move || {
        n += 1;
        OpportunityId::new(typedids::uuid::Uuid::from_u128(n))
    }
}

#[test]
fn real_remotive_body_parses_with_drift_notes() {
    let body = include_str!("../tests/fixtures/remotive.body");
    let report = source()
        .parse_body(
            body,
            Ymd {
                year: 2026,
                month: 12,
                day: 23,
            },
            &mut counter(),
        )
        .expect("fixture parses");
    assert!(report.items.len() >= 12, "all captured jobs parse");
    assert_eq!(report.skipped, 0);
    assert_eq!(report.quarantined, 0);
    // Drift contract: publication_date maps to opens_on; the other
    // remotive fields (id, category, job_type, salary, logos) are
    // UNMAPPED by design — their notes are the configurability gap
    // made visible (REQ-OPP-010 on a real body).
    assert!(
        report
            .notes
            .iter()
            .any(|n| n.contains("new field \"salary\"") && n.contains("12/12")),
        "notes: {:?}",
        report.notes
    );
    assert!(
        !report.notes.iter().any(|n| n.contains("publication_date")),
        "mapped fields must not drift: {:?}",
        report.notes
    );
    let first = &report.items[0];
    assert!(!first.title.is_empty());
    assert!(first.url.starts_with("https://"));
    assert!(first.org.is_some());
    // descriptions truncate at the kit limit (280 + ellipsis)
    if let Some(desc) = &first.description {
        assert!(desc.chars().count() <= 281, "description truncated");
    }
}

/// Fixture-replay suite (roadmap #111): EVERY committed fixture is
/// parsed through its committed config on every test run. A source
/// changing shape fails here before the nightly scrape produces
/// silent garbage.
#[test]
fn replay_all_fixtures_through_their_configs() {
    let sources_text = include_str!("../../../sources.toml");
    #[derive(serde::Deserialize)]
    struct SourcesFile {
        sources: Vec<SourceConfig>,
    }
    let file: SourcesFile = toml::from_str(sources_text).expect("sources.toml parses");

    let fixtures: &[(&str, &str, usize)] = &[
        ("remotive", include_str!("fixtures/remotive.body"), 12),
        ("arbeitnow", include_str!("fixtures/arbeitnow.body"), 40),
        (
            "arbeitnow-p2",
            include_str!("fixtures/arbeitnow-p2.body"),
            40,
        ),
        ("faa-apprenticeships", include_str!("fixtures/faa.body"), 10),
    ];
    for (id, body, min_items) in fixtures {
        let cfg = file
            .sources
            .iter()
            .find(|s| s.id() == *id)
            .unwrap_or_else(|| panic!("no config for fixture {id}"));
        let report = cfg
            .parse_body(
                body,
                Ymd {
                    year: 2026,
                    month: 12,
                    day: 23,
                },
                &mut counter(),
            )
            .unwrap_or_else(|e| panic!("{id}: parse failed: {e}"));
        assert!(
            report.items.len() >= *min_items,
            "{id}: {} items < {min_items}",
            report.items.len()
        );
        for item in &report.items {
            assert!(!item.title.is_empty(), "{id}: empty title");
            assert!(item.url.starts_with("https://"), "{id}: non-https url");
        }
    }
}

#[test]
fn config_toml_matches_the_fixture_contract() {
    // The committed sources.toml must agree with the fixture's shape.
    let text = include_str!("../../../sources.toml");
    #[derive(serde::Deserialize)]
    struct SourcesFile {
        sources: Vec<SourceConfig>,
    }
    let file: SourcesFile = toml::from_str(text).expect("sources.toml parses");
    assert_eq!(file.sources.len(), 4); // remotive + faa + arbeitnow + p2
    assert_eq!(file.sources[0].id(), "remotive");
    assert_eq!(file.sources[1].id(), "faa-apprenticeships");
    assert_eq!(file.sources[2].id(), "arbeitnow");
    assert_eq!(file.sources[3].id(), "arbeitnow-p2");
    // FAA headers: env expansion refs survive parsing as literals
    assert_eq!(
        file.sources[1].headers().get("Ocp-Apim-Subscription-Key"),
        Some(&"${FAA_API_KEY}".to_string())
    );
    assert_eq!(
        file.sources[0].url(),
        "https://remotive.com/api/remote-jobs?limit=20"
    );
}
