//! Results worked out by hand from the game's published formulas.

mod common;

use common::{close, open};
use iph_core::{
    BlueprintRequest,
    db::OwnedBlueprint,
    facility::{FacilityConfig, Purpose, RefineKind, Site},
    fees::BrokerFee,
    ids::skill,
    planner::DecryptorChoice,
    reprocessing::reprocess,
    shopping::{BuyList, Entry, ShoppingList},
};

const RIFTER: i64 = 691;
const WOLF: i64 = 11372;
const JITA: i64 = 30000142;
const RAITARU: i64 = 35825;

fn structure(type_id: i64, rigs: Vec<i64>, system_id: i64) -> FacilityConfig {
    FacilityConfig {
        site: Site::Structure { type_id, rigs },
        system_id,
        tax: None,
        material: None,
        time: None,
        cost: None,
        fw_level: 0,
        include_usage: true,
    }
}

#[test]
fn rifter_in_a_station() {
    let Some((t, planner)) = open("rifter") else { return };
    let bp = planner.calculate(&t.db, &BlueprintRequest { blueprint_id: RIFTER, runs: 10, me: 10, te: 20, ..Default::default() }).unwrap();

    // ME 10: 32000, 6000, 2500 and 500 per run, less 10%.
    let quantity = |id| bp.raw_materials.find_type(id).unwrap().quantity;
    assert_eq!([34, 35, 36, 37].map(quantity), [288_000, 54_000, 22_500, 4_500]);
    let materials = 288_000.0 * 5.0 + 54_000.0 * 10.0 + 22_500.0 * 60.0 + 4_500.0 * 100.0;
    close(bp.raw_materials.total_cost(), materials);
    assert_eq!(bp.raw_materials, bp.component_materials);

    // EIV ignores ME: 10 * (32000*4 + 6000*9 + 2500*50 + 500*90) = 3,520,000.
    let usage = 3_520_000.0 * (0.05 + 0.0025 + 0.04);
    close(bp.usage.total(), usage);
    let tax = 10_000_000.0 * 0.045;
    close(bp.raw.cost, materials + usage + tax);
    close(bp.raw.profit, 10_000_000.0 - materials - usage - tax);
    // 6000 seconds a run, less 20% for TE.
    close(bp.production_time, 48_000.0);
    close(bp.raw.isk_per_hour, bp.raw.profit / 48_000.0 * 3600.0);
    assert!(!bp.can_build, "needs Industry 1");
}

#[test]
fn skills_and_fees_apply() {
    let Some((t, mut planner)) = open("skills") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let request = BlueprintRequest { blueprint_id: RIFTER, fee: BrokerFee::Standard, ..Default::default() };
    let bp = planner.calculate(&t.db, &request).unwrap();
    assert!(bp.can_build);
    // Industry 5 is 20% and Advanced Industry 5 is 15%.
    close(bp.production_time, 6000.0 * 0.8 * 0.85);
    close(bp.taxes, 1_000_000.0 * 0.045 * 0.45);
    close(bp.broker_fees, 1_000_000.0 * 0.0125);
}

#[test]
fn materials_never_drop_below_one_per_run() {
    let Some((t, planner)) = open("minimum") else { return };
    let bp = planner.calculate(&t.db, &BlueprintRequest { blueprint_id: WOLF, runs: 10, ..Default::default() }).unwrap();
    assert_eq!(bp.component_materials.find_type(587).unwrap().quantity, 10);
}

#[test]
fn structure_rigs_depend_on_security_and_item() {
    let Some((t, mut planner)) = open("rigs") else { return };
    // Standup M-Set Equipment Manufacturing Material Efficiency I: 2% in
    // high sec, 1.9 times that in low sec, for modules but not ships.
    let equipment_rig = 43920;
    let load = |planner: &iph_core::Planner| planner.facility(&t.db, Purpose::Manufacturing).unwrap();
    planner.facilities.insert(Purpose::Manufacturing, structure(RAITARU, vec![equipment_rig], JITA));
    close(load(&planner).for_item(60, 7).material, 0.99 * 0.98);
    close(load(&planner).for_item(25, 6).material, 0.99);
    close(load(&planner).for_item(60, 7).time, 0.85);

    let low_sec = t.db.search_systems("Tama", 1).unwrap()[0].id;
    planner.facilities.insert(Purpose::Manufacturing, structure(RAITARU, vec![equipment_rig], low_sec));
    close(load(&planner).for_item(60, 7).material, 0.99 * (1.0 - 0.02 * 1.9));

    let mut manual = structure(RAITARU, vec![equipment_rig], JITA);
    manual.material = Some(0.95);
    planner.facilities.insert(Purpose::Manufacturing, manual);
    close(load(&planner).for_item(60, 7).material, 0.95);
}

#[test]
fn structures_must_support_the_activity() {
    let Some((t, mut planner)) = open("activity") else { return };
    planner.facilities.insert(Purpose::Reactions, structure(RAITARU, vec![], JITA));
    assert!(planner.facility(&t.db, Purpose::Reactions).is_err());
}

#[test]
fn wolf_invention() {
    let Some((t, mut planner)) = open("invention") else { return };
    planner.set_all_skills(&t.db, 5).unwrap();
    let mut request = BlueprintRequest { blueprint_id: WOLF, runs: 5, ..Default::default() };
    let bp = planner.calculate(&t.db, &request).unwrap();
    assert_eq!((bp.me, bp.te), (2, 4));
    let inv = bp.invention.as_ref().unwrap();
    // 30% * (1 + (5 + 5) / 30 + 5 / 40) = 43.75%, one run a copy.
    close(inv.chance, 0.4375);
    assert_eq!((inv.jobs, inv.runs_per_copy, inv.total_runs), (12, 1, 5));
    let datacores = 2.0 * (t.db.price(20172).unwrap() + t.db.price(20424).unwrap());
    close(inv.cost, datacores / 0.4375 * 5.0);
    assert_eq!(inv.materials.find_type(20172).unwrap().quantity, 24);
    assert!(bp.usage.invention > 0.0 && bp.usage.copying > 0.0);

    // Augmentation Decryptor: 60% probability, 9 more runs, -2 ME, +2 TE.
    request.decryptor = DecryptorChoice::Specific(34203);
    let bp = planner.calculate(&t.db, &request).unwrap();
    let inv = bp.invention.as_ref().unwrap();
    assert_eq!((bp.me, bp.te, inv.runs_per_copy, inv.jobs), (0, 6, 10, 4));
    close(inv.chance, 0.4375 * 0.6);

    // The best decryptor is at least as good as each one alone.
    request.decryptor = DecryptorChoice::BestProfit;
    let best = planner.calculate(&t.db, &request).unwrap();
    let score = |b: &iph_core::Blueprint| b.raw.profit.max(b.component.profit);
    for d in t.db.decryptors().unwrap() {
        request.decryptor = DecryptorChoice::Specific(d.type_id);
        assert!(score(&best) >= score(&planner.calculate(&t.db, &request).unwrap()));
    }
}

#[test]
fn untrained_characters_invent_as_if_at_level_four() {
    let Some((t, planner)) = open("typical") else { return };
    let bp = planner.calculate(&t.db, &BlueprintRequest { blueprint_id: WOLF, ..Default::default() }).unwrap();
    let inv = bp.invention.unwrap();
    assert!(!inv.can_invent);
    close(inv.chance, 0.3 * (1.0 + 8.0 / 30.0 + 4.0 / 40.0));
}

#[test]
fn overrides_and_owned_blueprints() {
    let Some((mut t, planner)) = open("overrides") else { return };
    let mut request = BlueprintRequest { blueprint_id: WOLF, build_buy: true, ..Default::default() };
    for build in [true, false] {
        request.overrides.insert(587, build);
        let bp = planner.calculate(&t.db, &request).unwrap();
        assert_eq!(bp.component_materials.find_type(587).unwrap().build, build);
        assert_eq!(bp.raw_materials.find_type(587).is_some(), !build);
    }
    request.overrides.insert(587, true);
    t.db.set_owned_blueprint(RIFTER, Some(OwnedBlueprint { me: 10, te: 20 })).unwrap();
    let bp = planner.calculate(&t.db, &request).unwrap();
    assert_eq!(bp.component_materials.find_type(587).unwrap().me, Some(10));
    t.db.set_owned_blueprint(RIFTER, None).unwrap();
    assert_eq!(t.db.owned_blueprint(RIFTER).unwrap(), None);
}

#[test]
fn reprocessing_veldspar() {
    let Some((t, mut planner)) = open("refine") else { return };
    let veldspar = t.db.type_id("Veldspar").unwrap().unwrap();
    let plant = planner.facility(&t.db, Purpose::Reprocessing).unwrap();
    close(plant.refine_rate(RefineKind::Ore), 0.5);
    let run = |planner: &iph_core::Planner, quantity| {
        let plant = planner.facility(&t.db, Purpose::Reprocessing).unwrap();
        reprocess(&t.db, &plant, &planner.skills, &planner.settings, veldspar, quantity, false, BrokerFee::None).unwrap()
    };
    // 400 Tritanium per 100 units, halved by an unskilled station.
    let r = run(&planner, 1050);
    assert_eq!((r.materials.find_type(34).unwrap().quantity, r.leftover), (2000, 50));
    close(r.facility_tax, 2000.0 * 4.0 * 0.05);
    assert!(run(&planner, 99).materials.is_empty());

    planner.set_all_skills(&t.db, 5).unwrap();
    close(run(&planner, 1000).rate, 0.5 * 1.15 * 1.10 * 1.10);
    // Connections 5 raises standing to 2, cutting the tax by 30%.
    close(planner.facility(&t.db, Purpose::Reprocessing).unwrap().tax, 0.05 * 0.7);
    planner.skills.set(skill::REPROCESSING, 0);
    close(run(&planner, 1000).rate, 0.5 * 1.10 * 1.10);
}

#[test]
fn shopping_list_totals() {
    let Some((t, planner)) = open("shopping") else { return };
    let mut list = ShoppingList::default();
    let entry = Entry { request: BlueprintRequest { blueprint_id: RIFTER, runs: 2, me: 10, ..Default::default() }, buy: BuyList::Raw };
    list.add(entry.clone());
    list.add(entry.clone());
    assert_eq!((list.entries.len(), list.entries[0].request.runs), (1, 4));
    list.add(Entry { request: BlueprintRequest { me: 0, ..entry.request }, buy: BuyList::Raw });
    list.on_hand.insert(34, 1_000);
    let mut wolf = list.clone();
    wolf.add(Entry { request: BlueprintRequest { blueprint_id: WOLF, ..Default::default() }, buy: BuyList::Components });
    let names: Vec<_> = wolf.plan(&t.db, &planner).unwrap().lines.into_iter().map(|l| l.material.name).collect();
    assert!(names.iter().any(|n| n.starts_with("Datacore")) && !names.iter().any(|n| n.contains("Blueprint")), "{names:?}");
    let plan = list.plan(&t.db, &planner).unwrap();
    let trit = plan.lines.iter().find(|l| l.material.type_id == 34).unwrap();
    // 4 runs at ME 10 and 2 at ME 0.
    assert_eq!((trit.material.quantity, trit.needed), (4 * 28_800 + 2 * 32_000, 4 * 28_800 + 2 * 32_000 - 1_000));
    assert!(plan.multibuy().contains("Tritanium 178200\n"));
    close(plan.cost, plan.lines.iter().map(|l| l.cost()).sum());
}
