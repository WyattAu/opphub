//! Measurement: batch scoring throughput (OMNI-CORE measurement
//! ladder — the ranker is the crate's hot path; model/store are
//! declared N/A, see docs/DESIGN.md).

#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::cast_possible_truncation,
    clippy::semicolon_if_nothing_returned
)]

use civil_date::CivilDate;
use criterion::{criterion_group, criterion_main, Criterion};
use opphub_core::model::{Kind, Opportunity, OpportunityId, Profile};
use opphub_core::store::ymd_of;
use opphub_rank::{rank, RankConfig};

fn cd(y: i64, m: u32, d: u32) -> CivilDate {
    CivilDate::new(y, m, d).unwrap()
}

fn batch(count: usize) -> Vec<Opportunity> {
    (0..count)
        .map(|i| Opportunity {
            id: OpportunityId::new(uuid::Uuid::from_u128(u128::try_from(i).unwrap_or_default())),
            kind: if i % 2 == 0 {
                Kind::Job
            } else {
                Kind::Internship
            },
            title: format!("Role {i} — platform engineering (rust)"),
            org: Some("Example Ltd".to_string()),
            url: format!("https://jobs.example/{i}"),
            location: Some("Glasgow".to_string()),
            description: None,
            tags: ["rust".to_string(), "platform".to_string()]
                .into_iter()
                .collect(),
            opens_on: None,
            closes_on: Some(ymd_of(2027, 1, 1 + (i % 27) as u32)),
            starts_on: None,
            source_id: "bench".to_string(),
            seen_on: ymd_of(2026, 12, 22),
        })
        .collect()
}

fn bench_rank_1000(c: &mut Criterion) {
    let opps = batch(1000);
    let refs: Vec<&Opportunity> = opps.iter().collect();
    let profile = Profile::default();
    let cfg = RankConfig::default();
    let today = cd(2026, 12, 22);
    c.bench_function("rank/1000", |b| {
        b.iter(|| rank(std::hint::black_box(&refs), &profile, &cfg, today))
    });
}

criterion_group!(benches, bench_rank_1000);
criterion_main!(benches);
