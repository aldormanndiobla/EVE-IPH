//! Research agents, checked against sums done by hand.

mod common;

use std::collections::BTreeSet;

use common::{close, open};
use iph_core::{
    datacores::{LocalPrices, Options, PriceFrom, effective_standing},
    ids::skill,
};

const CALDARI_STATE: i64 = 500001;

#[test]
fn research_points_and_income() {
    let Some((t, mut planner)) = open("research") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { unusable: true, low_sec: true, tax: false, ..Default::default() };
    let all = o.calculate(&t.db, &planner, &LocalPrices::new()).unwrap();
    for row in &all.rows {
        // (skill + agent level)², plus 20% and 5% for each level of Negotiation.
        close(row.cores_per_day, ((5 + row.level) as f64).powi(2) * 1.45 / 100.0);
        let price = t.db.price(row.datacore_id).unwrap();
        assert_eq!(row.price, (price > 0.0).then_some(price));
        if price > 0.0 {
            close(row.isk_per_hour, (price - 10_000.0) * row.cores_per_day / 24.0);
        }
    }
    assert!(all.rows.is_sorted_by(|a, b| a.isk_per_hour >= b.isk_per_hour));

    // A standing of 5 becomes 6 with Connections 5, and adds 6% to the points.
    let row = all.rows[0].clone();
    o.standings.insert(row.agent.id, 5.0);
    o.chosen.insert(row.agent.id, row.field.id);
    o.region = Some(0);
    let mine = o.calculate(&t.db, &planner, &LocalPrices::new()).unwrap();
    assert!(mine.rows.is_empty(), "no agent is in region 0");
    close(mine.chosen[0].standing, 6.0);
    close(mine.chosen[0].cores_per_day, ((5 + row.level) as f64).powi(2) * 1.51 / 100.0);
    close(mine.chosen_per_hour(), mine.chosen[0].isk_per_hour);
}

#[test]
fn standings_open_agents() {
    let Some((t, mut planner)) = open("standings") else { return };
    let none = LocalPrices::new();
    let mut o = Options { low_sec: true, ..Default::default() };
    assert!(o.calculate(&t.db, &planner, &none).unwrap().rows.is_empty(), "no science skills are trained");

    planner.set_all_skills(&t.db, 5).unwrap();
    planner.skills.set(skill::CONNECTIONS, 0);
    let highest = |o: &Options| {
        let rows = o.calculate(&t.db, &planner, &none).unwrap().rows;
        rows.iter().filter(|r| r.faction.id == CALDARI_STATE).map(|r| r.level).max()
    };
    assert_eq!(highest(&o), Some(1));
    // The faction likes you enough for level 4, but its corporations need 3 as well.
    o.standings.insert(CALDARI_STATE, 5.0);
    assert_eq!(highest(&o), Some(2));
    let corporations = t.db.research_lists().unwrap().corporations;
    o.standings.extend(corporations.iter().map(|c| (c.id, 3.0)));
    assert_eq!(highest(&o), Some(4));
    o.standings.insert(CALDARI_STATE, 4.9);
    assert_eq!(highest(&o), Some(3));

    planner.skills.set(skill::DIPLOMACY, 5);
    close(effective_standing(-5.0, &planner.skills), -2.0);
    close(effective_standing(5.0, &planner.skills), 5.0);
}

#[test]
fn best_agents_are_different_people() {
    let Some((t, mut planner)) = open("best agents") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options::default();
    let lists = t.db.research_lists().unwrap();
    assert_eq!((lists.fields.len(), lists.corporations.len()), (17, 13));
    o.standings.extend(lists.corporations.iter().map(|c| (c.id, 8.0)));
    let found = o.calculate(&t.db, &planner, &LocalPrices::new()).unwrap();
    assert_eq!(found.limit, 6);
    let best: Vec<_> = found.rows.iter().filter(|r| r.best).collect();
    assert_eq!(best.iter().map(|r| r.agent.id).collect::<BTreeSet<_>>().len(), 6);
    assert_eq!(best.len(), 6);
    close(found.best_per_hour(), best.iter().map(|r| r.isk_per_hour).sum());
    assert!(found.rows.iter().all(|r| r.security >= 0.45 && r.needs.is_none()));

    // Every filter removes what it names and nothing else.
    let first = found.rows[0].clone();
    let count = |o: &Options| o.calculate(&t.db, &planner, &LocalPrices::new()).unwrap().rows.len();
    let less = |matches: &dyn Fn(&iph_core::datacores::Row) -> bool| found.rows.iter().filter(|r| !matches(r)).count();
    let hide = |id| BTreeSet::from([id]);
    assert_eq!(count(&Options { hidden_fields: hide(first.field.id), ..o.clone() }), less(&|r| r.field == first.field));
    assert_eq!(
        count(&Options { hidden_corporations: hide(first.corporation.id), ..o.clone() }),
        less(&|r| r.corporation == first.corporation)
    );
    assert_eq!(count(&Options { hidden_space: hide(first.space.unwrap()), ..o.clone() }), less(&|r| r.space == first.space));
    assert_eq!(count(&Options { region: Some(first.region.id), ..o.clone() }), less(&|r| r.region != first.region));
}

#[test]
fn local_prices() {
    let Some((t, mut planner)) = open("local prices") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { price: PriceFrom::Region, tax: false, ..Default::default() };
    let unknown = o.calculate(&t.db, &planner, &LocalPrices::new()).unwrap();
    assert!(unknown.rows.iter().all(|r| r.price.is_none() && r.isk_per_hour == 0.0 && !r.best));

    let row = &unknown.rows[0];
    let local = LocalPrices::from([((row.region.id, row.datacore_id), 50_000.0), ((row.system_id, row.datacore_id), 9_000.0)]);
    let found = o.calculate(&t.db, &planner, &local).unwrap();
    assert!(found.rows.iter().all(|r| r.price.is_some() == (r.region == row.region && r.datacore_id == row.datacore_id)));
    close(found.rows[0].isk_per_hour, 40_000.0 * found.rows[0].cores_per_day / 24.0);
    // Worth less than it costs to collect.
    o.price = PriceFrom::System;
    let found = o.calculate(&t.db, &planner, &local).unwrap();
    assert!(found.rows.last().unwrap().isk_per_hour < 0.0);
    assert!(found.rows.iter().all(|r| !r.best));
}
