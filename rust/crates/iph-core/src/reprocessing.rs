//! Reprocessing of ore, ice and other items.

use crate::{
    Db, Result,
    facility::{Facility, RefineKind},
    fees::{BrokerFee, broker_fee, sales_tax},
    ids::{attribute, skill},
    material::{Material, Materials},
    settings::Settings,
    skills::Skills,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Reprocessed {
    pub materials: Materials,
    /// Fraction of the base output received.
    pub rate: f64,
    pub facility_tax: f64,
    /// Material value after the facility's tax, sales tax and broker fee.
    pub net_value: f64,
    /// Units left over because they did not fill a batch.
    pub leftover: i64,
}

/// Reprocesses `quantity` units of an item at a reprocessing facility.
#[allow(clippy::too_many_arguments)]
pub fn reprocess(
    db: &Db,
    facility: &Facility,
    skills: &Skills,
    settings: &Settings,
    item_id: i64,
    quantity: i64,
    tax: bool,
    fee: BrokerFee,
) -> Result<Reprocessed> {
    let ore: Option<(i64, String)> =
        db.row("SELECT UNITS_TO_REFINE, BELT_TYPE FROM ORES WHERE ORE_ID = ?", [item_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (batch, kind) = match ore {
        Some((units, belt)) => {
            let kind = match belt.as_str() {
                "Ice" => RefineKind::Ice,
                b if b.contains("Moon") => RefineKind::MoonOre,
                _ => RefineKind::Ore,
            };
            (units, kind)
        }
        None => {
            let units =
                db.row("SELECT UNITS_TO_REPROCESS FROM REPROCESSING WHERE ITEM_ID = ?", [item_id], |r| r.get::<_, Option<i64>>(0))?;
            (units.flatten().unwrap_or(1), RefineKind::Scrap)
        }
    };
    let batch = batch.max(1);
    let batches = quantity.max(0) / batch;

    let base = facility.refine_rate(kind);
    let rate = if kind == RefineKind::Scrap {
        base * (1.0 + 0.02 * skills.level(skill::SCRAPMETAL_PROCESSING) as f64)
    } else {
        let processing = match db.attribute(item_id, attribute::REPROCESSING_SKILL_TYPE)? {
            Some(id) => skills.level(id as i64),
            None => 0,
        };
        base * (1.0 + 0.03 * skills.level(skill::REPROCESSING) as f64)
            * (1.0 + 0.02 * skills.level(skill::REPROCESSING_EFFICIENCY) as f64)
            * (1.0 + 0.02 * processing as f64)
            * (1.0 + settings.refining_implant)
    }
    .min(1.0);

    let outputs = db.rows(
        "SELECT R.REFINED_MATERIAL_ID, R.REFINED_MATERIAL, R.REFINED_MATERIAL_GROUP, R.REFINED_MATERIAL_VOLUME, \
         R.REFINED_MATERIAL_QUANTITY, P.PRICE, P.ADJUSTED_PRICE FROM REPROCESSING R \
         JOIN ITEM_PRICES_FACT P ON P.ITEM_ID = R.REFINED_MATERIAL_ID WHERE R.ITEM_ID = ?",
        [item_id],
        |r| {
            let amount = (r.get::<_, i64>(4)? * batches) as f64 * rate;
            let material =
                Material::new(r.get(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, amount.floor() as i64, r.get(3)?, r.get(5)?);
            Ok((material, r.get::<_, f64>(6)?))
        },
    )?;

    let mut materials = Materials::default();
    let mut facility_tax = 0.0;
    for (material, adjusted_price) in outputs {
        if material.quantity == 0 {
            continue;
        }
        if facility.include_usage {
            facility_tax += adjusted_price * material.quantity as f64 * facility.tax;
        }
        materials.insert(material);
    }
    let mut net_value = materials.total_cost() - facility_tax;
    if tax {
        net_value -= sales_tax(net_value, skills, settings);
    }
    if !materials.is_empty() {
        net_value -= broker_fee(net_value, fee, skills, settings);
    }
    Ok(Reprocessed { materials, rate, facility_tax, net_value, leftover: quantity.max(0) - batches * batch })
}
