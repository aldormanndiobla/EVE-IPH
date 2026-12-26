//! Checks that must hold for every blueprint in the database.

mod common;

use std::collections::HashMap;

use common::{TestDb, open};
use iph_core::{Blueprint, BlueprintRequest, Planner, blueprint::ReactionDepth};

/// Calculates every `step`th blueprint, returning descriptions of failures.
fn sweep(t: &TestDb, planner: &Planner, step: usize, request: &BlueprintRequest, check: impl Fn(&Blueprint) -> Result<(), String>) {
    let mut failures = Vec::new();
    let ids = t.db.blueprint_ids().unwrap();
    assert!(ids.len() > 4000);
    for id in ids.into_iter().step_by(step) {
        let request = BlueprintRequest { blueprint_id: id, ..request.clone() };
        let result = planner.calculate(&t.db, &request).map_err(|e| e.to_string()).and_then(|bp| {
            let numbers = [bp.raw.cost, bp.raw.profit, bp.component.cost, bp.raw.isk_per_hour, bp.component.isk_per_hour, bp.total_time];
            if numbers.iter().any(|n| !n.is_finite()) || bp.raw.cost + bp.excess_sale < 0.0 {
                return Err(format!("bad totals {numbers:?}"));
            }
            check(&bp).map_err(|e| format!("{}: {e}", bp.info.name))
        });
        if let Err(e) = result {
            failures.push(format!("{id}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{} failed, such as:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}

/// Units made, less units used, must equal the units left over.
fn balanced(bp: &Blueprint) -> Result<(), String> {
    let mut made: HashMap<i64, i64> = HashMap::new();
    let mut used: HashMap<i64, i64> = HashMap::new();
    for b in bp.built_items.iter() {
        *made.entry(b.item_id).or_default() += b.runs * b.portion_size - b.quantity;
        if b.quantity > b.runs * b.portion_size {
            return Err(format!("{} needs {} but makes {}", b.name, b.quantity, b.runs * b.portion_size));
        }
    }
    for m in bp.excess_materials.iter() {
        *used.entry(m.type_id).or_default() += m.quantity;
        if m.quantity <= 0 {
            return Err(format!("{} units of {} left over", m.quantity, m.name));
        }
    }
    for (id, left) in &used {
        let surplus = made.get(id).copied().unwrap_or(0);
        if *left > surplus {
            return Err(format!("{left} of item {id} left over from a surplus of {surplus}"));
        }
    }
    Ok(())
}

fn close(what: &str, a: f64, b: f64) -> Result<(), String> {
    if (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0) { Ok(()) } else { Err(format!("{what}: {a} != {b}")) }
}

#[test]
fn building_everything() {
    let Some((t, planner)) = open("inv-build") else { return };
    let request = BlueprintRequest { runs: 3, depth: ReactionDepth::Raw, ..Default::default() };
    sweep(&t, &planner, 1, &request, |bp| {
        balanced(bp)?;
        for b in bp.built_items.iter() {
            if bp.raw_materials.find_type(b.item_id).is_some() {
                return Err(format!("{} is both built and bought", b.name));
            }
        }
        let sum: f64 = bp.raw_materials.iter().map(|m| m.total_cost()).sum();
        close("raw list total", sum, bp.raw_materials.total_cost())
    });
}

#[test]
fn build_buy_views_agree() {
    let Some((t, planner)) = open("inv-buildbuy") else { return };
    for sell_excess in [false, true] {
        let request = BlueprintRequest { runs: 3, build_buy: true, sell_excess, depth: ReactionDepth::Raw, ..Default::default() };
        sweep(&t, &planner, 2, &request, |bp| {
            balanced(bp)?;
            close("raw and component cost", bp.raw.cost, bp.component.cost)
        });
    }
}

#[test]
fn several_blueprints() {
    let Some((t, planner)) = open("inv-batches") else { return };
    for build_buy in [false, true] {
        let request = BlueprintRequest { runs: 23, num_blueprints: 4, lines: 5, build_buy, ..Default::default() };
        sweep(&t, &planner, 3, &request, |bp| {
            balanced(bp)?;
            if build_buy { close("raw and component cost", bp.raw.cost, bp.component.cost) } else { Ok(()) }
        });
    }
}

/// Components are built in whole batches when that beats buying the batch, so
/// a small build can cost more up front but be left with stock to match.
#[test]
fn build_buy_is_never_dearer() {
    let Some((t, planner)) = open("inv-cheapest") else { return };
    let buy = BlueprintRequest { runs: 10, ..Default::default() };
    sweep(&t, &planner, 3, &buy, |bp| {
        let request = BlueprintRequest { blueprint_id: bp.info.id, build_buy: true, ..buy.clone() };
        let mixed = planner.calculate(&t.db, &request).map_err(|e| e.to_string())?;
        let net = mixed.raw.cost - mixed.excess_materials.total_cost();
        let limit = bp.component.cost * (1.0 + 1e-9);
        if net > limit { Err(format!("build/buy costs {net} but buying costs {}", bp.component.cost)) } else { Ok(()) }
    });
}
