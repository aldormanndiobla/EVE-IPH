//! Turns a user's request into a finished `Blueprint`.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::{
    Blueprint, Db, Error, Result,
    blueprint::{Context, InventionPlan, NewBlueprint, ReactionDepth},
    db::BlueprintInfo,
    decryptor::{BASE_INVENTED_ME, BASE_INVENTED_TE, Decryptor},
    facility::{Facility, FacilityConfigs, Purpose},
    fees::BrokerFee,
    settings::Settings,
    skills::Skills,
};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum DecryptorChoice {
    #[default]
    None,
    Specific(i64),
    /// Try them all and keep the most profitable.
    BestProfit,
    /// Try them all and keep the best ISK per hour.
    BestIskPerHour,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlueprintRequest {
    pub blueprint_id: i64,
    pub runs: i64,
    /// Ignored for invented blueprints, whose ME and TE follow the decryptor.
    pub me: i64,
    pub te: i64,
    pub num_blueprints: i64,
    pub lines: i64,
    pub lab_lines: i64,
    pub invent: bool,
    pub decryptor: DecryptorChoice,
    /// T1 blueprint or relic to invent from; the first possible if `None`.
    pub invention_source: Option<i64>,
    pub include_invention_cost: bool,
    pub include_invention_time: bool,
    pub include_copy_cost: bool,
    pub include_copy_time: bool,
    /// Fees for the invention and copy jobs.
    pub include_lab_fees: bool,
    pub build_buy: bool,
    pub overrides: HashMap<i64, bool>,
    pub depth: ReactionDepth,
    pub sell_excess: bool,
    pub tax: bool,
    pub fee: BrokerFee,
    pub ignore_minerals: bool,
    pub ignore_t1_item: bool,
    pub additional_costs: f64,
}

impl Default for BlueprintRequest {
    fn default() -> Self {
        Self {
            blueprint_id: 0,
            runs: 1,
            me: 0,
            te: 0,
            num_blueprints: 1,
            lines: 1,
            lab_lines: 1,
            invent: true,
            decryptor: DecryptorChoice::None,
            invention_source: None,
            include_invention_cost: true,
            include_invention_time: false,
            include_copy_cost: true,
            include_copy_time: false,
            include_lab_fees: true,
            build_buy: false,
            overrides: HashMap::new(),
            depth: ReactionDepth::Advanced,
            sell_excess: false,
            tax: true,
            fee: BrokerFee::None,
            ignore_minerals: false,
            ignore_t1_item: false,
            additional_costs: 0.0,
        }
    }
}

/// Everything about the user that calculations depend on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Planner {
    pub settings: Settings,
    pub skills: Skills,
    pub facilities: FacilityConfigs,
}

impl Planner {
    /// Default settings and facilities, with no skills trained.
    pub fn new(db: &Db) -> Result<Self> {
        Ok(Self { facilities: crate::facility::default_configs(db)?, ..Default::default() })
    }

    pub fn facility(&self, db: &Db, purpose: Purpose) -> Result<Facility> {
        let config = self.facilities.get(&purpose).ok_or_else(|| Error::Invalid(format!("no facility is set for {}", purpose.label())))?;
        Facility::load(db, purpose, config, &self.skills, &self.settings)
    }

    pub fn calculate(&self, db: &Db, request: &BlueprintRequest) -> Result<Blueprint> {
        let info =
            db.blueprint(request.blueprint_id)?.ok_or_else(|| Error::Invalid(format!("no blueprint with ID {}", request.blueprint_id)))?;
        let ctx = Context {
            db,
            skills: &self.skills,
            settings: &self.settings,
            tax: request.tax,
            fee: request.fee,
            ignore_minerals: request.ignore_minerals,
            ignore_t1_item: request.ignore_t1_item,
            build_buy: request.build_buy,
            sell_excess: request.sell_excess,
            depth: request.depth,
            overrides: &request.overrides,
            components: self.facility(db, Purpose::Components)?,
            capital_components: self.facility(db, Purpose::CapitalComponents)?,
            reactions: self.facility(db, Purpose::Reactions)?,
        };

        // Some T2 items, such as faction drones, have no invention source.
        let sources = if request.invent && info.tech_level > 1 { db.invention_sources(info.id)? } else { Vec::new() };
        let source = match request.invention_source {
            Some(id) => sources.iter().find(|s| s.id == id).or(sources.first()),
            None => sources.first(),
        };
        let Some(source) = source else {
            let mut bp = self.blueprint(&ctx, request, &info, request.me, request.te)?;
            bp.build(&ctx)?;
            return Ok(bp);
        };

        let all = db.decryptors()?;
        let candidates = match request.decryptor {
            DecryptorChoice::None => vec![Decryptor::none()],
            DecryptorChoice::Specific(id) => {
                let found = all.into_iter().find(|d| d.type_id == id);
                vec![found.ok_or_else(|| Error::Invalid(format!("no decryptor with ID {id}")))?]
            }
            _ => std::iter::once(Decryptor::none()).chain(all).collect(),
        };
        let purpose = if info.tech_level == 3 { Purpose::T3Invention } else { Purpose::Invention };
        let (mut lab, mut copy_lab) = (self.facility(db, purpose)?, self.facility(db, Purpose::Copying)?);

        lab.include_usage &= request.include_lab_fees;
        copy_lab.include_usage &= request.include_lab_fees;

        let score = |bp: &Blueprint| match request.decryptor {
            DecryptorChoice::BestIskPerHour => bp.raw.isk_per_hour.max(bp.component.isk_per_hour),
            _ => bp.raw.profit.max(bp.component.profit),
        };
        let mut best: Option<Blueprint> = None;
        for decryptor in candidates {
            let (me, te) = (BASE_INVENTED_ME + decryptor.me, BASE_INVENTED_TE + decryptor.te);
            let mut bp = self.blueprint(&ctx, request, &info, me, te)?;
            bp.invent(
                &ctx,
                InventionPlan {
                    source_id: source.id,
                    source_name: source.name.clone(),
                    decryptor,
                    lab_lines: request.lab_lines,
                    facility: lab.clone(),
                    copy_facility: copy_lab.clone(),
                    include_cost: request.include_invention_cost,
                    include_time: request.include_invention_time,
                    include_copy_cost: request.include_copy_cost,
                    include_copy_time: request.include_copy_time,
                },
            )?;
            bp.build(&ctx)?;
            if best.as_ref().is_none_or(|b| score(&bp) > score(b)) {
                best = Some(bp);
            }
        }
        best.ok_or_else(|| Error::Invalid("no decryptors to compare".into()))
    }

    fn blueprint(&self, ctx: &Context, request: &BlueprintRequest, info: &BlueprintInfo, me: i64, te: i64) -> Result<Blueprint> {
        Blueprint::new(
            ctx,
            NewBlueprint {
                id: info.id,
                runs: request.runs,
                me,
                te,
                num_blueprints: request.num_blueprints,
                lines: request.lines,
                facility: self.facility(ctx.db, Purpose::for_item(info.item_group_id, info.item_category_id))?,
                additional_costs: request.additional_costs,
            },
        )
    }

    /// Every skill that matters, at the given level.
    pub fn set_all_skills(&mut self, db: &Db, level: u8) -> Result<()> {
        self.skills = db.industry_skills()?.into_iter().map(|(_, s)| (s.id, level)).collect();
        Ok(())
    }

    pub fn skills_by_group(&self, db: &Db) -> Result<BTreeMap<String, Vec<crate::db::Named>>> {
        let mut groups: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for (group, skill) in db.industry_skills()? {
            groups.entry(group).or_default().push(skill);
        }
        Ok(groups)
    }
}
