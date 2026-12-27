//! Mining, checked against sums done by hand from the game's attributes.

mod common;

use common::{close, open};
use iph_core::mining::{
    Booster, Crystal, Harvest, Mining, Module, ORCA, OTHER_SHIP, Options, PORPOISE, RORQUAL, Rig, Sale, Security, Setup, Space,
};

const PROSPECT: i64 = 33697;
const HULK: i64 = 22544;
const VELDSPAR: i64 = 1230;
const MERCOXIT: i64 = 11396;
const MODULATED_STRIP_MINER: i64 = 17912;
const DEEP_CORE_STRIP_MINER: i64 = 24305;
const MINING_DRONE_2: i64 = 10250;

fn units(mining: &Mining, ore: i64) -> f64 {
    mining.rows.iter().find(|r| r.ore_id == ore).expect("ore is listed").units_per_hour
}

#[test]
fn venture_mines_veldspar() {
    let Some((t, mut planner)) = open("venture") else { return };
    let mut o = Options { sales: [Sale::Raw].into(), tax: false, ..Default::default() };
    // Two Miner IIs at 15 m³ per 15 s, doubled by the hull. Untrained skills add nothing.
    o.ore.laser = 482;
    o.fit(&t.db, &planner.skills).unwrap();
    assert_eq!(o.ore.lasers, 2);
    let plain = o.calculate(&t.db, &planner).unwrap();
    close(plain.laser_yield, 2.0 * 15.0 * 2.0 * 240.0);
    close(units(&plain, VELDSPAR), plain.laser_yield / 0.1);
    let row = &plain.rows.iter().find(|r| r.ore_id == VELDSPAR).unwrap();
    close(row.isk_per_hour, row.units_per_hour * t.db.price(VELDSPAR).unwrap());
    assert!(plain.missing.contains(&"Mining 4".into()), "{:?}", plain.missing);

    // Mining, Astrogeology and Mining Frigate at 5: 25% each.
    planner.set_all_skills(&t.db, 5).unwrap();
    let skilled = o.calculate(&t.db, &planner).unwrap();
    close(skilled.laser_yield, plain.laser_yield * 1.25f64.powi(3));
    assert_eq!(skilled.missing, [""; 0]);

    // Miners multiply everything.
    o.miners = 3;
    close(units(&o.calculate(&t.db, &planner).unwrap(), VELDSPAR), 3.0 * units(&skilled, VELDSPAR));
}

#[test]
fn hulk_with_crystals_and_drones() {
    let Some((t, mut planner)) = open("hulk") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { ore: Setup::new(HULK), crystals: [Crystal::A2].into(), ..Default::default() };
    o.ore.laser = MODULATED_STRIP_MINER;
    o.ore.upgrade = Some(28576);
    o.ore.drone = Some(MINING_DRONE_2);
    o.fit(&t.db, &planner.skills).unwrap();
    assert_eq!((o.ore.lasers, o.ore.upgrades, o.ore.drones), (2, 3, 5));
    let m = o.calculate(&t.db, &planner).unwrap();
    // Barge 3% and Exhumers 6% per level, three 9% upgrades.
    let amount = 2.0 * 120.0 * 1.25 * 1.25 * 1.15 * 1.30 * 1.09f64.powi(3);
    let cycle = 45.0 * 0.85 * 0.85;
    close(m.cycle, cycle);
    close(m.laser_yield, amount / cycle * 3600.0);
    let drones = 5.0 * 33.0 * 60.0 * 1.5 * 1.25 * 1.1;
    close(m.drone_yield, drones);
    close(units(&m, VELDSPAR), (amount * 1.8 / cycle * 3600.0 + drones) / 0.1);
    // The crystal adds to the miner's own 34% chance of waste.
    assert!(m.rows.iter().all(|r| r.crystal == Some(Crystal::A2) && r.waste_chance > 0.34));
}

#[test]
fn mercoxit_needs_deep_core() {
    let Some((t, mut planner)) = open("mercoxit") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { ore: Setup::new(HULK), security: [Security::Null].into(), ..Default::default() };
    o.crystals = [Crystal::A1].into();
    o.ore.laser = MODULATED_STRIP_MINER;
    o.fit(&t.db, &planner.skills).unwrap();
    assert!(o.calculate(&t.db, &planner).unwrap().rows.iter().all(|r| r.ore_id != MERCOXIT));
    o.ore.laser = DEEP_CORE_STRIP_MINER;
    let plain = units(&o.calculate(&t.db, &planner).unwrap(), MERCOXIT);
    // The rig's 16% adds to the crystal's 1.5.
    o.ore.rigs[0] = Rig::Mercoxit;
    close(units(&o.calculate(&t.db, &planner).unwrap(), MERCOXIT), plain * 1.66 / 1.5);
}

#[test]
fn ice_and_gas() {
    let Some((t, mut planner)) = open("ice-gas") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { harvest: Harvest::Ice, ice: Setup::new(HULK), ..Default::default() };
    o.fit(&t.db, &planner.skills).unwrap();
    o.ice.rigs[0] = Rig::Ice;
    let m = o.calculate(&t.db, &planner).unwrap();
    // Ice Harvester II: two blocks per cycle.
    close(m.cycle, 200.0 * 0.7 * 0.85 * 0.8 * 0.75 * 0.88);
    close(m.rows[0].units_per_hour, 2.0 * 3600.0 / m.cycle);

    // Gas Cloud Scoop II on a Prospect, whose hull doubles the yield.
    let mut o = Options { harvest: Harvest::Gas, gas: Setup::new(PROSPECT), ..Default::default() };
    o.security = [Security::Low, Security::Null].into();
    o.fit(&t.db, &planner.skills).unwrap();
    let m = o.calculate(&t.db, &planner).unwrap();
    close(m.cycle, 40.0 * 0.75);
    close(m.laser_yield, 2.0 * 20.0 * 2.0 * 3600.0 / m.cycle);
    assert!(!m.rows.is_empty() && m.rows.iter().all(|r| r.sale == Sale::Raw), "gas cannot be refined");
}

#[test]
fn hauling_costs_time() {
    let Some((t, planner)) = open("hauling") else { return };
    let mut o = Options::default();
    o.fit(&t.db, &planner.skills).unwrap();
    let hauled = o.calculate(&t.db, &planner).unwrap();
    close(hauled.hold, 5000.0);
    o.hauled = false;
    o.round_trip = 600;
    let alone = o.calculate(&t.db, &planner).unwrap();
    let filling = 5000.0 / hauled.laser_yield * 3600.0;
    close(units(&alone, VELDSPAR), units(&hauled, VELDSPAR) * filling / (filling + 600.0));
    o.hold = Some(0.05);
    close(units(&o.calculate(&t.db, &planner).unwrap(), VELDSPAR), 0.0);
}

#[test]
fn boosters() {
    let Some((t, mut planner)) = open("boosters") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut o = Options { miners: 2, sales: [Sale::Raw].into(), tax: false, ..Default::default() };
    o.fit(&t.db, &planner.skills).unwrap();
    let alone = o.calculate(&t.db, &planner).unwrap();
    o.boosted = true;
    o.booster = Booster { mindlink: true, cycle: Module::T2, range: Module::T1, ..Default::default() };
    let boosted = o.calculate(&t.db, &planner).unwrap();
    // 15% x 1.25 burst x 1.5 director x 1.25 mindlink x 1.1 Porpoise.
    close(boosted.cycle, alone.cycle * (1.0 - 0.15 * 1.25 * 1.5 * 1.25 * 1.1));
    close(boosted.range, alone.range * (1.0 + 0.40 * 1.5 * 1.25 * 1.1));
    close(boosted.fuel_cost, 0.0);

    // Capital core II: 1500 less 250 for skill, less 25% for the hull, twelve times an hour.
    o.booster = Booster { ship: RORQUAL, core: Module::T2, cycle: Module::Off, drone: Some(41030), ..Default::default() };
    o.fit(&t.db, &planner.skills).unwrap();
    let rorqual = o.calculate(&t.db, &planner).unwrap();
    close(rorqual.fuel_cost, 1250.0 * 0.75 * 12.0 * t.db.price(16272).unwrap());
    close(rorqual.booster_yield, 5.0 * 80.0 * 60.0 * 1.5 * 1.25 * 1.1 * 1.5 * 4.0);
    // The booster's drones and fuel count once, however many miners there are.
    close(units(&rorqual, VELDSPAR), units(&alone, VELDSPAR) + rorqual.booster_yield / 0.1);
    let row = rorqual.rows.iter().find(|r| r.ore_id == VELDSPAR).unwrap();
    close(row.isk_per_hour, row.units_per_hour * row.unit_value - rorqual.fuel_cost);

    // Excavators are too large for anything else.
    for ship in [PORPOISE, ORCA] {
        assert_eq!(t.db.max_drones(ship, 41030).unwrap(), 0);
    }
}

#[test]
fn every_ship_calculates() {
    let Some((t, mut planner)) = open("ships") else { return };
    for level in [0, 5] {
        planner.set_all_skills(&t.db, level).unwrap();
        for &harvest in Harvest::ALL {
            let ships = t.db.mining_ships(harvest, &planner.skills).unwrap();
            assert!(ships.len() >= 7, "{harvest:?}: {ships:?}");
            for ship in ships {
                let mut o = Options { harvest, rich: true, a0: true, ..Default::default() };
                o.security = Security::ALL.iter().copied().collect();
                o.spaces = Space::ALL.iter().copied().collect();
                o.sales = Sale::ALL.iter().copied().collect();
                o.crystals = Crystal::ALL.iter().copied().collect();
                *o.setup_mut() = Setup::new(ship.id);
                o.fit(&t.db, &planner.skills).unwrap();
                let drones = t.db.mining_drones(harvest, ship.id, &planner.skills).unwrap();
                o.setup_mut().drone = drones.first().map(|d| d.id);
                let m = o.calculate(&t.db, &planner).unwrap();
                assert!(m.rows.len() > 10, "{} gives {} rows", ship.name, m.rows.len());
                assert!(m.rows.iter().all(|r| r.units_per_hour > 0.0 && r.isk_per_hour.is_finite()), "{}", ship.name);
                if level == 5 {
                    assert_eq!(m.missing, [""; 0], "{}", ship.name);
                }
                assert!(m.hold > 0.0 || ship.id == OTHER_SHIP);
            }
        }
    }
}
