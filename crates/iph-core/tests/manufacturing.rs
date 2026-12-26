//! The manufacturing list, against the real database with fixed prices.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use common::{TestDb, close, open};
use iph_core::{
    Planner,
    db::OwnedBlueprint,
    manufacturing::{Compare, Decryptors, Kind, Options, Ownership, Relic, Row, Scan, Scope, Tech, run},
    market::HistoryDay,
};

const RIFTER: i64 = 691;
const WOLF: i64 = 11372;
const FORGE: i64 = 10000002;

fn scan(t: &TestDb, planner: &Planner, options: &Options) -> Scan {
    let jobs = options.jobs(&t.db).unwrap();
    let count = AtomicUsize::new(0);
    let scan = run(t.path(), planner, options, &jobs, 4, &AtomicBool::new(false), |_| {
        count.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    assert_eq!(count.into_inner(), jobs.len());
    assert!(!scan.cancelled);
    scan
}

fn only(text: &str) -> Options {
    Options { text: text.into(), kinds: [Kind::Ships].into(), ..Default::default() }
}

#[test]
fn everything_calculates() {
    let Some((t, planner)) = open("list-all") else { return };
    let options = Options { relics: Relic::ALL.iter().copied().collect(), ..Default::default() };
    let result = scan(&t, &planner, &options);
    assert_eq!(result.failures, []);
    let blueprints: std::collections::HashSet<_> = result.rows.iter().map(|r| r.listed.blueprint_id).collect();
    assert_eq!(blueprints.len(), t.db.blueprint_ids().unwrap().len());
    for r in &result.rows {
        let numbers = [r.totals.cost, r.totals.profit, r.totals.isk_per_hour, r.return_on_cost(), r.job_costs, r.time, r.volume];
        assert!(numbers.iter().all(|n| n.is_finite()), "{}: {numbers:?}", r.listed.item);
    }
}

#[test]
fn rows_match_the_blueprint_tab() {
    let Some((t, planner)) = open("list-match") else { return };
    for compare in [None, Some(Compare::BuildBuy)] {
        let options = Options { compare, runs: 7, tech: [Tech::T1, Tech::T2].into(), ..only("wolf, rifter, orca") };
        let rows = scan(&t, &planner, &options).rows;
        assert!(rows.len() >= 3);
        for r in rows {
            let bp = planner.calculate(&t.db, &r.request).unwrap();
            let totals = if r.compare == Compare::Components { bp.component } else { bp.raw };
            assert_eq!(r.totals, totals, "{}", r.listed.item);
        }
    }
}

#[test]
fn filters() {
    let Some((mut t, planner)) = open("list-filters") else { return };
    let names = |t: &TestDb, o: &Options| -> Vec<(String, Ownership)> {
        scan(t, &planner, o).rows.into_iter().map(|r| (r.listed.item, r.ownership)).collect()
    };
    let raw = |text| Options { compare: Some(Compare::Raw), ..only(text) };
    assert_eq!(names(&t, &raw("wolf")), [("Wolf".to_owned(), Ownership::No)]);
    let t1 = Options { tech: [Tech::T1].into(), ..raw("wolf") };
    assert_eq!(names(&t, &t1), []);

    let owned = Options { scope: Scope::Owned, include_t3: false, ..raw("") };
    assert_eq!(names(&t, &owned), []);
    t.db.set_owned_blueprint(RIFTER, Some(OwnedBlueprint { me: 10, te: 20 })).unwrap();
    // Owning a Rifter blueprint makes both of its T2 versions possible.
    let mut found = names(&t, &owned);
    found.sort();
    let expected = [("Jaguar", Ownership::Inventable), ("Rifter", Ownership::Yes), ("Wolf", Ownership::Inventable)];
    assert_eq!(found, expected.map(|(n, o)| (n.to_owned(), o)));
    let rows = scan(&t, &planner, &Options { include_inventable: false, ..owned.clone() }).rows;
    assert_eq!((rows.len(), rows[0].me, rows[0].te), (1, 10, 20));

    // An owned T2 blueprint is listed as well as the invented one.
    t.db.set_owned_blueprint(WOLF, Some(OwnedBlueprint { me: 5, te: 6 })).unwrap();
    let rows = scan(&t, &planner, &raw("wolf")).rows;
    assert_eq!(rows.iter().map(|r| (r.me, r.ownership)).collect::<Vec<_>>(), [(5, Ownership::Yes), (2, Ownership::Inventable)]);
    assert_eq!(rows[0].invention_chance, None);

    let favorites = Options { scope: Scope::Favorites, ..raw("") };
    assert_eq!(names(&t, &favorites), []);
    t.db.set_favorite(RIFTER, true).unwrap();
    assert_eq!(names(&t, &favorites), [("Rifter".to_owned(), Ownership::Yes)]);
}

#[test]
fn decryptors_and_relics() {
    let Some((t, planner)) = open("list-decryptors") else { return };
    let all: std::collections::BTreeSet<i64> = t.db.decryptors().unwrap().iter().map(|d| d.type_id).chain([0]).collect();
    let options = Options { decryptors: Decryptors::Each(all.clone()), runs: 20, ..only("wolf") };
    let every = scan(&t, &planner, &options).rows;
    assert_eq!(every.len(), all.len() * 2, "each decryptor bought as components and as raw materials");
    // Copies hold one run plus any the decryptor adds.
    assert!(every.iter().any(|r| r.num_blueprints == 20) && every.iter().any(|r| r.num_blueprints == 2));

    let score_profit = |r: &Row| r.totals.profit;
    let score_time = |r: &Row| r.totals.isk_per_hour;
    for (decryptors, score) in [(Decryptors::BestProfit, score_profit as fn(&Row) -> f64), (Decryptors::BestIskPerHour, score_time)] {
        let best = scan(&t, &planner, &Options { decryptors, ..options.clone() }).rows;
        assert_eq!(best.len(), 2);
        for b in best {
            let top = every.iter().filter(|r| r.compare == b.compare).map(score).fold(f64::MIN, f64::max);
            close(score(&b), top);
        }
    }

    let t3 = Options { relics: [Relic::Intact, Relic::Wrecked].into(), compare: Some(Compare::Raw), ..only("tengu") };
    let rows = scan(&t, &planner, &t3).rows;
    assert_eq!(rows.iter().map(|r| r.inputs.as_str()).collect::<Vec<_>>(), ["Intact Hull Section", "Wrecked Hull Section"]);
    assert!(rows[0].invention_chance > rows[1].invention_chance);
}

#[test]
fn ignoring_invention_removes_only_its_costs() {
    let Some((t, planner)) = open("list-ignore") else { return };
    let options = Options { compare: Some(Compare::Raw), runs: 3, ..only("wolf") };
    let with = &scan(&t, &planner, &options).rows[0];
    let without = &scan(&t, &planner, &Options { ignore_invention: true, ..options }).rows[0];
    let bp = planner.calculate(&t.db, &with.request).unwrap();
    close(with.totals.cost - without.totals.cost, with.invention_cost + with.copy_cost + bp.usage.invention + bp.usage.copying);
    assert_eq!((without.me, without.invention_cost), (2, 0.0));
}

#[test]
fn cancelling_stops_early() {
    let Some((t, planner)) = open("list-cancel") else { return };
    let options = Options::default();
    let jobs = options.jobs(&t.db).unwrap();
    let cancel = AtomicBool::new(false);
    let result = run(t.path(), &planner, &options, &jobs, 2, &cancel, |done| {
        cancel.fetch_or(done >= 10, Ordering::Relaxed);
    })
    .unwrap();
    assert!(result.cancelled && !result.rows.is_empty() && result.rows.len() < 100);
}

#[test]
fn sales_history() {
    let Some((mut t, planner)) = open("list-history") else { return };
    let rifter = 587;
    assert_eq!(t.db.history_due(FORGE, [rifter]).unwrap(), [rifter]);
    let dates: Vec<String> = {
        let conn = rusqlite::Connection::open(t.path()).unwrap();
        (0..10).map(|n| conn.query_row("SELECT date('now', ?)", [format!("-{n} days")], |r| r.get(0)).unwrap()).collect()
    };
    let day = |n: usize, volume| HistoryDay { date: dates[n].clone(), average: 10.0, highest: 11.0, lowest: 9.0, order_count: 2, volume };
    // Today is unfinished and nine days ago is outside the week, so neither counts.
    t.db.save_history(FORGE, rifter, &[day(9, 5000), day(7, 100), day(1, 200), day(0, 5000)]).unwrap();
    assert_eq!(t.db.history_due(FORGE, [rifter]).unwrap(), [0i64; 0]);
    let sales = t.db.sales(FORGE, 7, [rifter, 34]).unwrap();
    assert_eq!(sales.len(), 1);
    assert_eq!((sales[&rifter].days, sales[&rifter].volume, sales[&rifter].orders), (2, 300, 4));
    assert_eq!(sales[&rifter].trend, 0.0);
    // 6000 seconds each is 14.4 a day, against 150 sold.
    let row = &scan(&t, &planner, &Options { tech: [Tech::T1].into(), ..only("rifter") }).rows[0];
    close(row.sales_ratio(&sales[&rifter]).unwrap(), 150.0 / 14.4);
}
