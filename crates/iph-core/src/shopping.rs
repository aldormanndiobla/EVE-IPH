//! A list of builds and the materials to buy for all of them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Blueprint, BlueprintRequest, Db, Planner, Result,
    format::{integer, isk},
    material::{Material, Materials},
};

/// What to buy for a build.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuyList {
    /// Inputs for building every component too.
    #[default]
    Raw,
    /// The blueprint's direct inputs.
    Components,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub request: BlueprintRequest,
    pub buy: BuyList,
}

/// What the user wants to build. Quantities are always recalculated from the
/// requests, so changing one entry cannot leave the totals out of step.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShoppingList {
    pub entries: Vec<Entry>,
    /// Units already in stock, by type ID.
    pub on_hand: BTreeMap<i64, i64>,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub material: Material,
    pub on_hand: i64,
    /// Units still to buy.
    pub needed: i64,
}

impl Line {
    pub fn cost(&self) -> f64 {
        self.material.price * self.needed as f64
    }
}

#[derive(Debug, Clone, Default)]
pub struct ShoppingPlan {
    pub items: Vec<Blueprint>,
    pub lines: Vec<Line>,
    /// Cost of what is still to buy.
    pub cost: f64,
    pub volume: f64,
    pub job_costs: f64,
    pub market_value: f64,
    pub profit: f64,
}

impl ShoppingList {
    /// Adds a build, combining it with an identical one if present.
    pub fn add(&mut self, entry: Entry) {
        let same =
            |e: &&mut Entry| e.buy == entry.buy && BlueprintRequest { runs: entry.request.runs, ..e.request.clone() } == entry.request;
        match self.entries.iter_mut().find(same) {
            Some(existing) => existing.request.runs += entry.request.runs,
            None => self.entries.push(entry),
        }
    }

    pub fn plan(&self, db: &Db, planner: &Planner) -> Result<ShoppingPlan> {
        let mut plan = ShoppingPlan::default();
        let mut totals: BTreeMap<i64, Material> = BTreeMap::new();
        let mut buy = |list: &Materials| -> Result<()> {
            for m in list.iter() {
                // Blueprint copies are made, not bought.
                if db.is_blueprint(m.type_id)? {
                    continue;
                }
                match totals.get_mut(&m.type_id) {
                    Some(total) => total.set_quantity(total.quantity + m.quantity),
                    None => {
                        let price = db.price(m.type_id)?;
                        totals.insert(m.type_id, Material::new(m.type_id, m.name.clone(), m.group.clone(), m.quantity, m.volume, price));
                    }
                }
            }
            Ok(())
        };
        for entry in &self.entries {
            // Buying the components of a build/buy plan means its raw list:
            // that already holds the components it chose to buy.
            let raw = entry.buy == BuyList::Raw || entry.request.build_buy;
            let bp = planner.calculate(db, &entry.request)?;
            buy(if raw { &bp.raw_materials } else { &bp.component_materials })?;
            if let Some(inv) = &bp.invention {
                buy(&inv.materials)?;
                buy(&inv.copy_materials)?;
            }
            plan.market_value += bp.market_value;
            let totals = if raw { &bp.raw } else { &bp.component };
            plan.profit += totals.profit;
            plan.job_costs += bp.usage.total() - if raw { 0.0 } else { bp.usage.sub_jobs() };
            plan.items.push(bp);
        }
        for material in totals.into_values() {
            let on_hand = self.on_hand.get(&material.type_id).copied().unwrap_or(0).max(0);
            let needed = (material.quantity - on_hand).max(0);
            plan.cost += material.price * needed as f64;
            plan.volume += material.volume * needed as f64;
            plan.lines.push(Line { material, on_hand, needed });
        }
        plan.lines.sort_by(|a, b| a.material.group.cmp(&b.material.group).then_with(|| a.material.name.cmp(&b.material.name)));
        Ok(plan)
    }
}

impl ShoppingPlan {
    /// The game's multibuy format: one "name quantity" per line.
    pub fn multibuy(&self) -> String {
        self.lines.iter().filter(|l| l.needed > 0).map(|l| format!("{} {}\n", l.material.name, l.needed)).collect()
    }

    pub fn csv(&self) -> String {
        let mut out = String::from("Material,Group,Quantity,On hand,To buy,Cost per item,Total cost\n");
        for l in &self.lines {
            let quote = |s: &str| if s.contains([',', '"']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_owned() };
            out += &format!(
                "{},{},{},{},{},{:.2},{:.2}\n",
                quote(&l.material.name),
                quote(&l.material.group),
                l.material.quantity,
                l.on_hand,
                l.needed,
                l.material.price,
                l.cost()
            );
        }
        out
    }

    pub fn text(&self) -> String {
        let mut out = String::from("Material - Quantity\n");
        for l in self.lines.iter().filter(|l| l.needed > 0) {
            out += &format!("{} - {}\n", l.material.name, integer(l.needed));
        }
        out + &format!("\nTotal volume: {} m3\nTotal cost: {} ISK\n", isk(self.volume), isk(self.cost))
    }
}
