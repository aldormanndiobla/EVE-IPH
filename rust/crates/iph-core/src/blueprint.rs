//! The build cost engine: a port of `Blueprint.vb`.
//!
//! A blueprint is built by walking its materials and recursively building any
//! that have blueprints of their own. Each level keeps two views of its cost:
//! *raw* (build every component) and *components* (buy the direct inputs).
//! In build/buy mode every component is built only when that is cheaper.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{
    Db, Error, Result,
    db::BlueprintInfo,
    decryptor::{BASE_INVENTED_ME, BASE_INVENTED_TE, Decryptor},
    facility::Facility,
    fees::{BrokerFee, broker_fee, net_sale, sales_tax},
    format::{div_ceil, round_even, round2, with_runs, without_runs},
    ids::{activity, category, group, skill},
    material::{Material, Materials},
    settings::Settings,
    skills::{RequiredSkill, RequiredSkills, Skills},
};

/// How far down to build T2 and T3 reaction materials.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReactionDepth {
    /// Buy advanced (composite) materials.
    #[default]
    Advanced,
    /// Run composite reactions from bought processed materials.
    Processed,
    /// Run every reaction from raw moon materials.
    Raw,
}

/// Inputs shared by a blueprint and everything built beneath it.
pub struct Context<'a> {
    pub db: &'a Db,
    pub skills: &'a Skills,
    pub settings: &'a Settings,
    pub tax: bool,
    pub fee: BrokerFee,
    pub ignore_minerals: bool,
    pub ignore_t1_item: bool,
    pub build_buy: bool,
    pub sell_excess: bool,
    pub depth: ReactionDepth,
    /// Items the user forced to build (`true`) or buy (`false`).
    pub overrides: &'a HashMap<i64, bool>,
    pub components: Facility,
    pub capital_components: Facility,
    pub reactions: Facility,
}

impl Context<'_> {
    fn net_sale(&self, price: f64) -> f64 {
        net_sale(price, self.tax, self.fee, self.skills, self.settings)
    }

    /// ME, TE and ownership to assume for a component's blueprint.
    fn blueprint_levels(&self, blueprint_id: i64, tech_level: i64, item_group: i64) -> Result<(i64, i64, bool)> {
        if let Some(bp) = self.db.owned_blueprint(blueprint_id)? {
            return Ok((bp.me, bp.te, true));
        }
        let (me, te) = if tech_level >= 2 {
            (BASE_INVENTED_ME, BASE_INVENTED_TE)
        } else if group::is_reaction(item_group) {
            (0, 0)
        } else {
            (self.settings.default_me, self.settings.default_te)
        };
        Ok((me, te, false))
    }
}

/// A component this blueprint builds, combined across every place it is used.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltItem {
    pub blueprint_id: i64,
    pub item_id: i64,
    pub name: String,
    /// Units needed, not counting any covered by leftovers.
    pub quantity: i64,
    pub runs: i64,
    pub portion_size: i64,
    /// Volume of one unit.
    pub volume: f64,
    pub me: i64,
    pub te: i64,
    pub facility: Facility,
    pub materials: Materials,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BuiltItems(Vec<BuiltItem>);

impl BuiltItems {
    pub fn iter(&self) -> std::slice::Iter<'_, BuiltItem> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn add(&mut self, mut item: BuiltItem) {
        let same = |b: &BuiltItem| b.item_id == item.item_id && b.me == item.me && b.facility.name == item.facility.name;
        if let Some(i) = self.0.iter().position(same) {
            let existing = self.0.remove(i);
            item.quantity += existing.quantity;
            item.runs += existing.runs;
            item.materials.extend(&existing.materials);
            item.name = with_runs(&item.name, item.runs);
        }
        self.0.push(item);
    }
}

/// Job installation costs for the requested runs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub main_job: f64,
    pub components: f64,
    pub capital_components: f64,
    /// Reactions run to make materials for this build.
    pub reactions: f64,
    pub copying: f64,
    pub invention: f64,
}

impl Usage {
    /// Everything built beneath the main job.
    pub fn sub_jobs(&self) -> f64 {
        self.components + self.capital_components + self.reactions
    }

    pub fn total(&self) -> f64 {
        self.main_job + self.sub_jobs() + self.copying + self.invention
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    pub cost: f64,
    pub profit: f64,
    /// Profit as a fraction of the sale price.
    pub margin: f64,
    pub isk_per_hour: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Invention {
    pub source_name: String,
    pub decryptor: Decryptor,
    pub chance: f64,
    pub jobs: i64,
    pub runs_per_copy: i64,
    /// Runs on all the copies invented, which can exceed the runs needed.
    pub total_runs: i64,
    pub can_invent: bool,
    pub materials: Materials,
    pub copy_materials: Materials,
    pub copy_time: f64,
    pub time: f64,
    pub cost: f64,
    pub copy_cost: f64,
    cost_per_run: f64,
    facility: Facility,
    copy_facility: Facility,
    is_t3: bool,
}

/// What to include when inventing, and where.
pub struct InventionPlan {
    pub source_id: i64,
    pub source_name: String,
    pub decryptor: Decryptor,
    pub lab_lines: i64,
    pub facility: Facility,
    pub copy_facility: Facility,
    pub include_cost: bool,
    pub include_time: bool,
    pub include_copy_cost: bool,
    pub include_copy_time: bool,
}

#[derive(Debug, Clone)]
pub struct Blueprint {
    pub info: BlueprintInfo,
    pub runs: i64,
    pub me: i64,
    pub te: i64,
    pub num_blueprints: i64,
    pub lines: i64,
    pub facility: Facility,
    pub additional_costs: f64,

    pub raw_materials: Materials,
    pub component_materials: Materials,
    pub built_items: BuiltItems,
    pub excess_materials: Materials,
    pub required_skills: RequiredSkills,
    pub component_skills: RequiredSkills,
    pub has_components: bool,
    pub can_build: bool,
    pub can_build_all: bool,

    pub invention: Option<Invention>,
    pub usage: Usage,
    pub market_value: f64,
    pub taxes: f64,
    pub broker_fees: f64,
    pub excess_sale: f64,
    /// Seconds for the main job, invention and copying included.
    pub production_time: f64,
    /// Seconds including component builds.
    pub total_time: f64,
    pub raw: Totals,
    pub component: Totals,

    /// Estimated item value of one run.
    item_value: f64,
    /// Raw materials that are direct inputs of this blueprint.
    direct_materials: Materials,
    /// Excess from this blueprint's own components.
    own_excess: Materials,
    /// Excess from elsewhere that this blueprint consumed.
    used_excess: Materials,
    component_times: Vec<f64>,
    fulcrum_bonus: bool,
}

pub struct NewBlueprint {
    pub id: i64,
    pub runs: i64,
    pub me: i64,
    pub te: i64,
    pub num_blueprints: i64,
    pub lines: i64,
    pub facility: Facility,
    pub additional_costs: f64,
}

impl Blueprint {
    pub fn new(ctx: &Context, new: NewBlueprint) -> Result<Self> {
        let info = ctx.db.blueprint(new.id)?.ok_or_else(|| Error::Invalid(format!("no blueprint with ID {}", new.id)))?;
        let runs = new.runs.max(1);
        let fulcrum_bonus = new.facility.is_fulcrum() && is_pirate_subcapital(ctx.db, info.item_id)?;
        Ok(Self {
            market_value: ctx.db.price(info.item_id)? * runs as f64 * info.portion_size as f64,
            facility: new.facility.for_item(info.item_group_id, info.item_category_id),
            runs,
            me: new.me,
            te: new.te,
            num_blueprints: new.num_blueprints.max(1),
            lines: new.lines.max(1),
            additional_costs: new.additional_costs,
            info,
            raw_materials: Materials::default(),
            component_materials: Materials::default(),
            built_items: BuiltItems::default(),
            excess_materials: Materials::default(),
            required_skills: RequiredSkills::default(),
            component_skills: RequiredSkills::default(),
            has_components: false,
            can_build: true,
            can_build_all: true,
            invention: None,
            usage: Usage::default(),
            taxes: 0.0,
            broker_fees: 0.0,
            excess_sale: 0.0,
            production_time: 0.0,
            total_time: 0.0,
            raw: Totals::default(),
            component: Totals::default(),
            item_value: 0.0,
            direct_materials: Materials::default(),
            own_excess: Materials::default(),
            used_excess: Materials::default(),
            component_times: Vec::new(),
            fulcrum_bonus,
        })
    }

    /// Units produced by the requested runs.
    pub fn units(&self) -> i64 {
        self.runs * self.info.portion_size
    }

    /// Plans the invention of enough copies for the runs. Call before `build`.
    pub fn invent(&mut self, ctx: &Context, plan: InventionPlan) -> Result<()> {
        let is_t3 = self.info.tech_level == 3;
        let (relic_runs, base_chance) = ctx
            .db
            .invention_odds(plan.source_id, self.info.id)?
            .ok_or_else(|| Error::Invalid(format!("{} cannot invent {}", plan.source_name, self.info.name)))?;

        // Characters lacking the skills are costed as if they had level 4.
        let skills = ctx.db.invention_skills(plan.source_id, self.info.id)?;
        let can_invent = ctx.skills.meets(&skills);
        let (mut science, mut encryption) = (8, 4);
        if can_invent {
            (science, encryption) = (0, 0);
            for s in skills.iter() {
                if s.name.contains("Encryption") {
                    encryption = ctx.skills.level(s.type_id);
                } else {
                    science += ctx.skills.level(s.type_id);
                }
            }
        }
        let chance = (base_chance * (1.0 + science as f64 / 30.0 + encryption as f64 / 40.0) * plan.decryptor.probability).min(1.0);
        if chance <= 0.0 {
            return Err(Error::Invalid(format!("{} has no chance of being invented", self.info.name)));
        }

        let runs_per_copy = (if is_t3 { relic_runs } else { self.info.max_runs } + plan.decryptor.runs).max(1);
        let copies = div_ceil(self.runs, runs_per_copy);
        let jobs = (copies as f64 / chance).ceil() as i64;
        let sessions = div_ceil(jobs, plan.lab_lines.max(1));

        // Inputs for a single attempt.
        let mut attempt = Materials::default();
        for m in ctx.db.lab_materials(plan.source_id, self.info.id, activity::INVENTION)? {
            // The source blueprint or relic is priced separately below.
            if m.type_id != plan.source_id {
                attempt.insert(Material::new(m.type_id, m.name, m.group, m.quantity, m.volume, m.price));
            }
        }
        if !plan.decryptor.is_none() {
            let price = ctx.db.price(plan.decryptor.type_id)?;
            attempt.insert(Material::new(plan.decryptor.type_id, plan.decryptor.name.clone(), "Decryptors", 1, 0.1, price));
        }
        let source_price = ctx.db.price(plan.source_id)?;
        attempt.insert(if is_t3 {
            Material::new(plan.source_id, plan.source_name.clone(), "Ancient Relics", 1, 100.0, source_price)
        } else {
            let price = if ctx.settings.ignore_bpc_invention_cost { 0.0 } else { source_price };
            Material::new(plan.source_id, format!("{} Copy", plan.source_name), "Blueprint", 1, 0.1, price)
        });

        let times = |list: &Materials, n: i64| {
            let mut out = Materials::default();
            for m in list.iter() {
                let mut m = m.clone();
                m.set_quantity(m.quantity * n);
                out.insert(m);
            }
            out
        };

        let (base_copy_time, base_invention_time) = ctx.db.lab_times(plan.source_id)?;
        let adv_industry = 1.0 - 0.03 * self.advanced_industry(ctx) as f64;
        let copy_time = if plan.include_copy_time && !is_t3 {
            base_copy_time as f64
                * (1.0 - 0.05 * ctx.skills.level(skill::SCIENCE) as f64)
                * adv_industry
                * plan.copy_facility.time
                * (1.0 - ctx.settings.copy_implant)
                * jobs as f64
        } else {
            0.0
        };
        let time = match (plan.include_time, is_t3) {
            (false, _) => 0.0,
            // Relics have no blueprint row to look a time up from.
            (true, true) => 3600.0 * sessions as f64,
            (true, false) => base_invention_time as f64 * plan.facility.time * adv_industry * sessions as f64,
        };

        let mut copy_attempt = Materials::default();
        if plan.include_copy_cost && !is_t3 {
            for m in ctx.db.lab_materials(plan.source_id, plan.source_id, activity::COPYING)? {
                copy_attempt.insert(Material::new(m.type_id, m.name, m.group, m.quantity, m.volume, m.price));
            }
        }

        self.num_blueprints = copies;
        self.invention = Some(Invention {
            source_name: plan.source_name,
            decryptor: plan.decryptor,
            chance,
            jobs,
            runs_per_copy,
            total_runs: copies * runs_per_copy,
            can_invent,
            cost_per_run: if plan.include_cost { attempt.total_cost() / chance / runs_per_copy as f64 } else { 0.0 },
            materials: if plan.include_cost { times(&attempt, jobs) } else { Materials::default() },
            copy_materials: times(&copy_attempt, jobs),
            copy_time,
            time,
            cost: 0.0,
            copy_cost: 0.0,
            facility: plan.facility.for_item(0, category::BLUEPRINT),
            copy_facility: plan.copy_facility.for_item(0, category::BLUEPRINT),
            is_t3,
        });
        Ok(())
    }

    /// Runs the whole calculation.
    pub fn build(&mut self, ctx: &Context) -> Result<()> {
        if self.num_blueprints == 1 {
            let mut excess = Some(Materials::default());
            self.build_one(ctx, &mut excess, true)
        } else {
            self.build_batches(ctx)
        }
    }

    /// Splits the runs over several blueprints.
    ///
    /// Material rounding is per job, so each blueprint is calculated on its
    /// own. Components are then built once for the combined quantity.
    fn build_batches(&mut self, ctx: &Context) -> Result<()> {
        self.num_blueprints = self.num_blueprints.min(self.runs);
        let max_runs = self.invention.as_ref().map_or(0, |i| i.runs_per_copy);
        let batches = if max_runs == 0 {
            // Unlimited runs: one long job on each line is the most efficient.
            self.num_blueprints = self.num_blueprints.min(self.lines);
            1
        } else {
            div_ceil(self.runs, max_runs * self.lines)
        };
        let (per_job, extra) = (self.runs / self.num_blueprints, self.runs % self.num_blueprints);
        let jobs = (0..self.num_blueprints).map(|i| per_job + i64::from(i < extra));

        let direct: Vec<i64> =
            ctx.db.blueprint_materials(self.info.id)?.iter().filter(|m| m.portion_size.is_some()).map(|m| m.type_id).collect();

        // Jobs with the same run count are identical, so calculate each once.
        let mut done: Vec<Blueprint> = Vec::new();
        for runs in jobs {
            let job = match done.iter().position(|b| b.runs == runs) {
                Some(i) => &done[i],
                None => {
                    let mut job = Blueprint::new(
                        ctx,
                        NewBlueprint {
                            id: self.info.id,
                            runs,
                            me: self.me,
                            te: self.te,
                            num_blueprints: 1,
                            lines: self.lines,
                            facility: self.facility.clone(),
                            additional_costs: 0.0,
                        },
                    )?;
                    job.build_one(ctx, &mut None, true)?;
                    done.push(job);
                    &done[done.len() - 1]
                }
            };
            self.has_components |= job.has_components;
            self.can_build &= job.can_build;
            self.can_build_all &= job.can_build_all;
            for m in job.component_materials.iter().filter(|m| !m.build) {
                self.component_materials.insert(m.clone());
            }
            for item in job.built_items.iter().filter(|b| direct.contains(&b.item_id)) {
                self.built_items.add(item.clone());
            }
            self.direct_materials.extend(&job.direct_materials);
            self.required_skills.extend(&job.required_skills);
            self.production_time = self.production_time.max(job.production_time);
            // Every job is the same blueprint, so the value of one run is too.
            self.item_value = job.item_value;
            self.usage.main_job += job.usage.main_job;
        }

        self.raw_materials = self.direct_materials.clone();
        let mut excess = Some(Materials::default());
        for item in std::mem::take(&mut self.built_items).0 {
            self.build_combined(ctx, item, &mut excess)?;
        }
        self.excess_materials = excess.unwrap_or_default();

        // Components that turned out cheaper to buy.
        if ctx.build_buy {
            let bought = |m: &&Material| !m.build && self.direct_materials.find_type(m.type_id).is_none();
            for m in self.component_materials.iter().filter(bought) {
                self.raw_materials.insert(m.clone());
            }
        }

        let lab_time = self.lab_time();
        self.production_time = self.production_time * batches as f64 + lab_time;
        self.total_time = self.production_time + session_time(&self.component_times, self.lines as usize);
        self.price(ctx, true);
        Ok(())
    }

    /// Builds one component for all of this blueprint's jobs together.
    fn build_combined(&mut self, ctx: &Context, mut item: BuiltItem, excess: &mut Option<Materials>) -> Result<()> {
        let runs = div_ceil(item.quantity, item.portion_size);
        let info = ctx.db.blueprint(item.blueprint_id)?.ok_or_else(|| Error::Invalid(format!("no blueprint for {}", item.name)))?;
        let mut component = Blueprint::new(
            ctx,
            NewBlueprint {
                id: item.blueprint_id,
                runs,
                me: item.me,
                te: item.te,
                num_blueprints: 1,
                lines: self.lines,
                facility: self.component_facility(ctx, info.item_group_id, info.item_category_id).clone(),
                additional_costs: 0.0,
            },
        )?;
        let saved_excess = excess.clone();
        component.build_one(ctx, excess, false)?;

        let market_price = ctx.db.price(item.item_id)?;
        let (_, _, owned) = ctx.blueprint_levels(info.id, info.tech_level, info.item_group_id)?;
        let name = without_runs(&item.name).to_owned();
        let mut material = Material::new(item.item_id, name.clone(), info.item_group.clone(), item.quantity, item.volume, market_price);
        material.me = Some(item.me);
        if ctx.build_buy && !should_build(ctx, &component, market_price, runs, owned) {
            *excess = saved_excess;
            self.component_materials.insert(material);
            return Ok(());
        }

        material.build = true;
        let surplus = component.units() - item.quantity;
        if surplus > 0 {
            let mut m = material.clone();
            m.set_quantity(surplus);
            excess.get_or_insert_default().insert(m);
        }
        if ctx.build_buy {
            material.name = with_runs(&name, runs);
            material.set_price(component.component.cost / item.quantity as f64);
        }
        self.component_materials.insert(material);

        self.component_skills.extend(&component.required_skills);
        self.component_skills.extend(&component.component_skills);
        self.can_build_all &= component.can_build && component.can_build_all;
        self.raw_materials.extend(&component.raw_materials);
        self.component_times.push(component.total_time);
        self.add_component_usage(&component);

        item.runs = runs;
        item.name = with_runs(&name, runs);
        item.materials = component.component_materials.clone();
        item.facility = component.facility.clone();
        self.built_items.add(item);
        for nested in component.built_items.0 {
            self.built_items.add(nested);
        }
        Ok(())
    }

    /// Calculates a single job.
    ///
    /// `excess` holds leftovers shared by the whole build. `owns_excess` is
    /// set on the blueprint whose profit those leftovers count towards.
    fn build_one(&mut self, ctx: &Context, excess: &mut Option<Materials>, owns_excess: bool) -> Result<()> {
        // Restored when a component turns out cheaper to buy.
        let mut saved_excess = Materials::default();
        let mut saved_own_excess = Materials::default();

        for row in ctx.db.blueprint_materials(self.info.id)? {
            if row.category_id == category::SKILL {
                self.required_skills.insert(RequiredSkill { type_id: row.type_id, name: row.name, level: row.quantity });
                continue;
            }
            if (ctx.ignore_t1_item && category::is_t1_base_for_t2(row.category_id))
                || (ctx.ignore_minerals && row.group_id == group::MINERAL)
            {
                continue;
            }
            if let Some(e) = excess.as_ref().filter(|e| !e.is_empty()) {
                saved_excess = e.clone();
            }
            if !self.own_excess.is_empty() {
                saved_own_excess = self.own_excess.clone();
            }

            self.item_value += row.quantity as f64 * row.adjusted_price;

            // required = max(runs, ceil(round(runs * base * modifier, 2)))
            let exact = self.runs as f64 * row.quantity as f64 * self.material_modifier();
            let quantity = self.runs.max(round2(exact).ceil() as i64);
            let mut material = Material::new(row.type_id, row.name.clone(), row.group.clone(), quantity, row.volume, row.price);

            let (needed, leftover) = self.take_excess(excess, row.type_id, quantity);
            if let Some(mut leftover) = leftover {
                if ctx.build_buy {
                    // Its cost is already counted where it was built.
                    leftover.set_price(0.0);
                }
                self.component_materials.insert(leftover);
                continue;
            }

            let source = ctx.db.blueprint_for_item(row.type_id)?;
            let buildable = source.filter(|_| self.may_build(ctx, row.group_id, &row.name));
            let Some((component_id, tech_level)) = buildable else {
                if let Some((id, tech_level)) = source.filter(|_| !group::is_reaction(row.group_id)) {
                    material.me = Some(ctx.blueprint_levels(id, tech_level, row.group_id)?.0);
                }
                self.raw_materials.insert(material.clone());
                self.component_materials.insert(material.clone());
                self.direct_materials.insert(material);
                continue;
            };

            self.has_components = true;
            let portion_size = row.portion_size.unwrap_or(1).max(1);
            let runs = div_ceil(needed, portion_size);
            let (me, te, owned) = ctx.blueprint_levels(component_id, tech_level, row.group_id)?;
            material.me = Some(me);

            let mut component = Blueprint::new(
                ctx,
                NewBlueprint {
                    id: component_id,
                    runs,
                    me,
                    te,
                    num_blueprints: 1,
                    lines: 1,
                    facility: self.component_facility(ctx, row.group_id, row.category_id).clone(),
                    additional_costs: 0.0,
                },
            )?;
            component.build_one(ctx, excess, false)?;

            if ctx.build_buy && !should_build(ctx, &component, row.price, runs, owned) {
                *excess = excess.is_some().then(|| saved_excess.clone());
                self.own_excess = saved_own_excess.clone();
                self.raw_materials.insert(material.clone());
                self.component_materials.insert(material);
                continue;
            }

            self.own_excess.extend(&component.own_excess);
            self.absorb_used_excess(&component);
            self.can_build_all &= component.can_build && component.can_build_all;

            material.build = true;
            let built = component.units();
            let surplus = (quantity < built).then(|| {
                let mut m = material.clone();
                m.set_quantity(built - quantity);
                m
            });
            if ctx.build_buy {
                material.name = with_runs(&material.name, runs);
            }
            if let Some(e) = excess.as_mut() {
                self.spend_excess(e, row.type_id, quantity - built);
            }

            self.component_times.push(component.total_time);
            self.component_skills.extend(&component.required_skills);
            self.component_skills.extend(&component.component_skills);
            self.add_component_usage(&component);
            self.raw_materials.extend(&component.raw_materials);
            if excess.is_some() {
                for nested in component.built_items.iter() {
                    self.built_items.add(nested.clone());
                }
            }

            if ctx.build_buy {
                material.set_price(component.component.cost / quantity as f64);
            }
            self.component_materials.insert(material.clone());
            self.built_items.add(BuiltItem {
                blueprint_id: component_id,
                item_id: row.type_id,
                name: with_runs(&row.name, runs),
                quantity: needed,
                runs,
                portion_size,
                volume: row.volume,
                me,
                te,
                facility: component.facility.clone(),
                materials: component.component_materials.clone(),
            });

            if let Some(surplus) = surplus {
                if let Some(e) = excess.as_mut() {
                    e.insert(surplus.clone());
                }
                self.own_excess.insert(surplus);
            }
        }

        self.can_build = ctx.skills.meets(&self.required_skills);
        self.production_time = self.job_time(ctx);
        self.set_job_cost(ctx);
        self.production_time += self.lab_time();
        self.total_time = self.production_time + session_time(&self.component_times, self.lines as usize);
        if owns_excess {
            self.excess_materials = excess.clone().unwrap_or_default();
        }
        self.price(ctx, owns_excess);
        Ok(())
    }

    /// Whether settings allow building this input at all.
    fn may_build(&self, ctx: &Context, item_group: i64, name: &str) -> bool {
        use ReactionDepth::*;
        if (item_group == group::FUEL_BLOCK && ctx.settings.always_buy_fuel_blocks)
            || (item_group == group::RAM && ctx.settings.always_buy_rams)
        {
            return false;
        }
        let depth = ctx.depth;
        let bp = &self.info.name;
        let own_group = self.info.item_group_id;
        let from_booster = item_group == group::REACTION_BIOCHEMICAL;
        // Composite reactions are the end of the line unless going deeper.
        if matches!(own_group, group::REACTION_COMPOSITE | group::REACTION_MOLECULAR_FORGED) && depth == Advanced {
            return false;
        }
        if (bp.contains("Standard") || bp.contains("Synth")) && depth == Processed && !from_booster {
            return false;
        }
        if (bp.contains("Improved") || bp.contains("Strong")) && depth != Raw && !from_booster {
            return false;
        }
        match item_group {
            group::REACTION_COMPOSITE | group::REACTION_MOLECULAR_FORGED => depth != Advanced,
            group::REACTION_INTERMEDIATE | group::REACTION_POLYMER => depth == Raw,
            group::REACTION_BIOCHEMICAL => {
                name.contains("Improved")
                    || name.contains("Strong")
                    || depth == Raw
                    || (depth == Processed && (name.contains("Standard") || name.contains("Synth")))
            }
            _ => true,
        }
    }

    fn component_facility<'a>(&'a self, ctx: &'a Context, item_group: i64, item_category: i64) -> &'a Facility {
        if group::is_capital_component(item_group) {
            &ctx.capital_components
        } else if group::is_reaction(item_group) {
            &ctx.reactions
        } else if category::is_t1_base_for_t2(item_category) {
            &self.facility
        } else {
            &ctx.components
        }
    }

    /// Covers an input from the build's leftovers.
    ///
    /// Returns how many units still have to be built or bought, and the
    /// leftover used when it covers all of them. A partial cover is only
    /// taken once the rest is known to be built; see `spend_excess`.
    fn take_excess(&mut self, excess: &mut Option<Materials>, type_id: i64, quantity: i64) -> (i64, Option<Material>) {
        let Some(list) = excess.as_mut() else {
            return (quantity, None);
        };
        let Some(mut used) = list.find_type(type_id).cloned() else {
            return (quantity, None);
        };
        if quantity > used.quantity {
            return (quantity - used.quantity, None);
        }
        used.set_quantity(quantity);
        list.remove(&used);
        self.used_excess.insert(used.clone());
        (0, Some(used))
    }

    /// Takes the units that a component's runs left uncovered.
    fn spend_excess(&mut self, excess: &mut Materials, type_id: i64, quantity: i64) {
        if quantity <= 0 {
            return;
        }
        if let Some(mut used) = excess.find_type(type_id).cloned() {
            used.set_quantity(quantity);
            excess.remove(&used);
            self.used_excess.insert(used);
        }
    }

    /// Takes leftovers a component consumed off this blueprint's own excess.
    fn absorb_used_excess(&mut self, component: &Blueprint) {
        for used in component.used_excess.iter() {
            let own = self.own_excess.find_type(used.type_id).map_or(0, |m| m.quantity.min(used.quantity));
            let part = |quantity| {
                let mut m = used.clone();
                m.set_quantity(quantity);
                m
            };
            if own > 0 {
                self.own_excess.remove(&part(own));
            }
            if used.quantity > own {
                self.used_excess.insert(part(used.quantity - own));
            }
        }
    }

    fn add_component_usage(&mut self, component: &Blueprint) {
        let item_group = component.info.item_group_id;
        let total = &mut self.usage;
        if group::is_capital_component(item_group) {
            total.capital_components += component.usage.main_job;
        } else if group::is_reaction(item_group) {
            total.reactions += component.usage.main_job;
        } else {
            total.components += component.usage.main_job;
        }
        total.components += component.usage.components;
        total.capital_components += component.usage.capital_components;
        total.reactions += component.usage.reactions;
    }

    fn is_reaction(&self) -> bool {
        group::is_reaction(self.info.item_group_id)
    }

    fn advanced_industry(&self, ctx: &Context) -> i64 {
        if self.is_reaction() { 0 } else { ctx.skills.level(skill::ADVANCED_INDUSTRY) }
    }

    fn material_modifier(&self) -> f64 {
        let facility = if self.fulcrum_bonus { 0.94 } else { self.facility.material };
        (1.0 - self.me as f64 / 100.0) * facility
    }

    fn lab_time(&self) -> f64 {
        self.invention.as_ref().map_or(0.0, |i| i.time + i.copy_time)
    }

    /// Seconds to run the job, all runs back to back.
    fn job_time(&self, ctx: &Context) -> f64 {
        let level = |id| ctx.skills.level(id) as f64;
        let facility = if self.fulcrum_bonus { 0.3 } else { self.facility.time };
        let mut modifier = (1.0 - self.te as f64 / 100.0)
            * facility
            * (1.0 - ctx.settings.manufacturing_implant)
            * (1.0 - level(skill::INDUSTRY) * 0.04)
            * (1.0 - self.advanced_industry(ctx) as f64 * 0.03);
        for s in self.required_skills.iter() {
            modifier *= match s.type_id {
                skill::MUTAGENIC_STABILIZATION => 1.0 - 0.02 * level(s.type_id),
                skill::ADV_INDUSTRIAL_SHIP_CONSTRUCTION | skill::ADV_CAPITAL_SHIP_CONSTRUCTION => 1.0 - 0.01 * level(s.type_id),
                id if skill::ADV_MANUFACTURING.contains(&id) => 1.0 - 0.01 * level(id),
                _ => 1.0,
            };
        }
        self.info.base_time as f64 * modifier * self.runs as f64
    }

    /// EIV * (cost index * bonuses + facility tax + SCC surcharge + alpha tax)
    fn set_job_cost(&mut self, ctx: &Context) {
        let mut cost = 0.0;
        if self.facility.include_usage {
            let value = round_even(self.item_value * self.runs as f64) as f64;
            let index = self.facility.cost_index * self.facility.cost * self.facility.fw_multiplier();
            let alpha = if ctx.settings.alpha_account { ctx.settings.alpha_tax } else { 0.0 };
            let mut surcharge = ctx.settings.scc_industry_surcharge;
            if self.facility.is_fulcrum() && ctx.settings.pirate_faction_member {
                surcharge *= 0.1;
            }
            cost = value * (index + self.facility.tax + surcharge + alpha);
        }
        self.usage.main_job = cost;
    }

    /// Totals everything into costs, profit and ISK per hour.
    ///
    /// Tax and broker fees only apply when `for_sale`; components are used up.
    fn price(&mut self, ctx: &Context, for_sale: bool) {
        self.taxes = if ctx.tax && for_sale { sales_tax(self.market_value, ctx.skills, ctx.settings) } else { 0.0 };
        self.broker_fees = if for_sale { broker_fee(self.market_value, ctx.fee, ctx.skills, ctx.settings) } else { 0.0 };

        let (runs, item_value) = (self.runs as f64, self.item_value);
        let (mut invention_cost, mut copy_cost) = (0.0, 0.0);
        if let Some(inv) = &mut self.invention {
            // Average cost over many attempts, for just the runs needed.
            let share = runs / inv.total_runs as f64;
            inv.cost = inv.cost_per_run * runs;
            inv.copy_cost = inv.copy_materials.total_cost() * share;
            (invention_cost, copy_cost) = (inv.cost, inv.copy_cost);
            let lab_job = |f: &Facility| {
                if !f.include_usage {
                    return 0.0;
                }
                let gross = item_value * 0.02 * f.cost_index * f.fw_multiplier() * f.cost;
                gross * (1.0 + f.tax) * inv.jobs as f64 * share
            };
            self.usage.invention = lab_job(&inv.facility);
            self.usage.copying = if inv.is_t3 { 0.0 } else { lab_job(&inv.copy_facility) };
        }
        let (sub_jobs, own_jobs) = (self.usage.sub_jobs(), self.usage.total() - self.usage.sub_jobs());

        self.excess_sale = 0.0;
        if ctx.sell_excess {
            let value = self.excess_materials.iter().map(Material::total_cost).sum();
            self.excess_sale = ctx.net_sale(value).max(0.0);
        }

        let shared = invention_cost + copy_cost + self.taxes + self.broker_fees + self.additional_costs + own_jobs;
        let raw_cost = self.raw_materials.total_cost() + shared + sub_jobs - self.excess_sale;
        let mut component_cost = self.component_materials.total_cost() + shared;
        if ctx.build_buy {
            // Built components are priced at cost, job costs included, so
            // only the leftovers remain to be credited.
            component_cost -= self.excess_sale;
        }

        let market_value = self.market_value;
        let totals = |cost: f64, seconds: f64| {
            let profit = market_value - cost;
            Totals {
                cost,
                profit,
                margin: if market_value == 0.0 { 0.0 } else { profit / market_value },
                isk_per_hour: if seconds > 0.0 { profit / seconds * 3600.0 } else { 0.0 },
            }
        };
        self.raw = totals(raw_cost, self.total_time);
        self.component = totals(component_cost, if ctx.build_buy { self.total_time } else { self.production_time });
    }
}

/// Decides between building a component and buying it.
fn should_build(ctx: &Context, component: &Blueprint, market_price: f64, runs: i64, owned: bool) -> bool {
    if let Some(&choice) = ctx.overrides.get(&component.info.item_id) {
        return choice;
    }
    let excess = if ctx.sell_excess { ctx.net_sale(component.own_excess.total_cost()).max(0.0) } else { 0.0 };
    let buy_cost = market_price * component.info.portion_size as f64 * runs as f64;
    let cheaper = buy_cost > component.raw.cost - excess;
    market_price == 0.0 || (cheaper && (ctx.settings.suggest_build_unowned || owned))
}

fn is_pirate_subcapital(db: &Db, item_id: i64) -> Result<bool> {
    let found = db.row(
        "SELECT 1 FROM INVENTORY_TYPES T JOIN INVENTORY_GROUPS G ON G.groupID = T.groupID WHERE T.typeID = ? \
         AND G.categoryID = 6 AND T.factionID IN (500010, 500011) \
         AND G.groupID NOT IN (883, 547, 485, 1538, 513, 902, 30)",
        [item_id],
        |_| Ok(()),
    )?;
    Ok(found.is_some())
}

/// Seconds to run a set of jobs on `lines` production lines.
///
/// Each job goes to the line that frees up first, longest jobs first.
fn session_time(times: &[f64], lines: usize) -> f64 {
    let mut times = times.to_vec();
    times.sort_by(|a, b| b.total_cmp(a));
    let mut busy = vec![0.0_f64; lines.clamp(1, times.len().max(1))];
    for t in times {
        if let Some(line) = busy.iter_mut().min_by(|a, b| a.total_cmp(b)) {
            *line += t;
        }
    }
    busy.into_iter().fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::session_time;

    #[test]
    fn sessions_fill_lines() {
        assert_eq!(session_time(&[], 3), 0.0);
        assert_eq!(session_time(&[5.0, 3.0, 2.0], 1), 10.0);
        assert_eq!(session_time(&[5.0, 3.0, 2.0], 10), 5.0);
        assert_eq!(session_time(&[5.0, 3.0, 2.0], 2), 5.0);
        assert_eq!(session_time(&[4.0, 4.0, 4.0], 2), 8.0);
    }
}
