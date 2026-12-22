//! Property tests (estate parity: the property class for scoring
//! engines) — bounds and determinism under arbitrary profiles and
//! records (REQ-OPP-005).

#![allow(
    clippy::unwrap_used,
    clippy::default_trait_access,
    clippy::field_reassign_with_default,
    clippy::indexing_slicing,
    clippy::panic
)]

// Test-harness leniency: fixture builders may unwrap, reassign fields,
// and index windows; production code paths carry the full posture.

use civil_date::CivilDate;
use opphub_core::date::Ymd;
use opphub_core::model::{Kind, Opportunity, OpportunityId, Profile};
use opphub_core::store::ymd_of;
use opphub_rank::{rank, RankConfig, Weights};
use proptest::prelude::*;

fn cd(y: i64, m: u32, d: u32) -> CivilDate {
    CivilDate::new(y, m, d).unwrap()
}

fn gen_opp(n: u32, closes_days: i64, skills_bonus: bool) -> Opportunity {
    let mut o = Opportunity {
        id: OpportunityId::new(uuid::Uuid::from_u128(u128::from(n))),
        kind: match n % 7 {
            0 => Kind::Job,
            1 => Kind::Internship,
            2 => Kind::SpringWeek,
            3 => Kind::Apprenticeship,
            4 => Kind::DegreeApprenticeship,
            5 => Kind::Degree,
            _ => Kind::Hackathon,
        },
        title: if skills_bonus {
            "rust engineer".to_string()
        } else {
            "generic".to_string()
        },
        org: None,
        url: format!("https://ex/{n}"),
        location: None,
        description: None,
        tags: Default::default(),
        opens_on: None,
        closes_on: if closes_days >= 0 {
            // Day 0 = today (2026-12-22); up to 90 days out.
            let z = cd(2026, 12, 22)
                .to_days()
                .saturating_add(closes_days.min(90));
            Some(Ymd::from(CivilDate::from_days(z)))
        } else {
            None
        },
        starts_on: None,
        source_id: "p".to_string(),
        seen_on: ymd_of(2026, 12, 22),
    };
    o.tags = ["rust".to_string()].into_iter().collect();
    o
}

fn gen_profile() -> Profile {
    let mut p = Profile::default();
    p.skills = ["rust".to_string()].into_iter().collect();
    p.kind_priorities.insert(Kind::Internship, 9);
    p
}

proptest! {
    #[test]
    fn totals_never_exceed_weight_sum(n in 0u32..64, closes in -1i64..95) {
        let cfg = RankConfig::default();
        let max = cfg.weights.max_total();
        let o = gen_opp(n, closes, true);
        let s = opphub_rank::score(&o, &gen_profile(), &cfg, cd(2026, 12, 22));
        prop_assert!(s.total >= 0.0 && s.total <= max + 1e-9, "total {} out of [0, {max}]", s.total);
    }

    #[test]
    fn scoring_is_deterministic(n in 0u32..64, closes in -1i64..95) {
        let cfg = RankConfig::default();
        let o = gen_opp(n, closes, true);
        let today = cd(2026, 12, 22);
        let a = opphub_rank::score(&o, &gen_profile(), &cfg, today);
        let b = opphub_rank::score(&o, &gen_profile(), &cfg, today);
        prop_assert_eq!(a.total.to_bits(), b.total.to_bits());
        prop_assert_eq!(a.identity, b.identity);
    }

    #[test]
    fn closer_deadline_never_scores_lower(closes_a in 0i64..45, closes_b in 0i64..45) {
        let cfg = RankConfig::default();
        let profile = Profile::default(); // no skills: only deadline varies
        let today = cd(2026, 12, 22);
        let (near, far) = if closes_a <= closes_b { (closes_a, closes_b) } else { (closes_b, closes_a) };
        let s_near = opphub_rank::score(&gen_opp(1, near, false), &profile, &cfg, today);
        let s_far = opphub_rank::score(&gen_opp(1, far, false), &profile, &cfg, today);
        prop_assert!(s_near.total >= s_far.total - 1e-9,
            "near {} < far {}", s_near.total, s_far.total);
    }

    #[test]
    fn batch_rank_is_order_stable(n in 1u32..32) {
        let cfg = RankConfig::default();
        let profile = gen_profile();
        let today = cd(2026, 12, 22);
        let opps: Vec<Opportunity> = (0..n).map(|i| gen_opp(i, i64::from(i % 30), i % 2 == 0)).collect();
        let refs: Vec<&Opportunity> = opps.iter().collect();
        let a = rank(&refs, &profile, &cfg, today);
        let b = rank(&refs, &profile, &cfg, today);
        prop_assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            prop_assert_eq!(&x.identity, &y.identity);
        }
        // Sorted descending by total.
        for w in a.windows(2) {
            prop_assert!(w[0].total >= w[1].total);
        }
    }

    #[test]
    fn custom_weights_scale_max(weights_scale in 0.0f64..10.0) {
        let cfg = RankConfig {
            weights: Weights {
                deadline: weights_scale,
                recency: weights_scale,
                keyword: weights_scale,
                location: weights_scale,
                kind_priority: weights_scale,
            },
            ..RankConfig::default()
        };
        let max = cfg.weights.max_total();
        let s = opphub_rank::score(&gen_opp(3, 0, true), &gen_profile(), &cfg, cd(2026, 12, 22));
        prop_assert!(s.total <= max + 1e-9);
    }
}
