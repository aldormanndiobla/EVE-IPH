//! Calculates many blueprints at once, to find what is worth building.

use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use serde::{Deserialize, Serialize};

use crate::{
    Blueprint, BlueprintRequest, Db, Planner, Result,
    blueprint::{ReactionDepth, Totals},
    db::SHARED_OWNER,
    decryptor::{BASE_INVENTED_ME, BASE_INVENTED_TE, Decryptor},
    fees::BrokerFee,
    format::div_ceil,
    planner::DecryptorChoice,
};

/// Declares a set of choices with their labels.
macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label),+ }
            }
        }
    };
}

choices!(Tech { T1 => "T1", T2 => "T2", T3 => "T3", Storyline => "Storyline", Pirate => "Pirate", Navy => "Navy" });

choices!(Kind {
    Ships => "Ships",
    Modules => "Modules",
    Rigs => "Rigs",
    Ammo => "Ammo and charges",
    Drones => "Drones and fighters",
    Subsystems => "Subsystems",
    Boosters => "Boosters and implants",
    Components => "Components",
    Reactions => "Reactions",
    Deployables => "Deployables",
    Structures => "Structures",
    StructureModules => "Structure modules",
    StructureRigs => "Structure rigs",
    Celestials => "Celestials",
    Other => "Everything else",
});

choices!(Race {
    Amarr => "Amarr",
    Caldari => "Caldari",
    Gallente => "Gallente",
    Minmatar => "Minmatar",
    Pirate => "Pirate",
    Other => "Other",
});

choices!(Size { Small => "Small", Medium => "Medium", Large => "Large", ExtraLarge => "Extra large" });

choices!(
    /// Quality of the relic a T3 blueprint is invented from.
    Relic { Intact => "Intact", Malfunctioning => "Malfunctioning", Wrecked => "Wrecked" }
);

choices!(Scope { All => "All blueprints", Owned => "Owned blueprints", Favorites => "Favourites" });

choices!(
    /// How the materials are obtained.
    Compare { Components => "Components", Raw => "Raw materials", BuildBuy => "Build or buy" }
);

choices!(
    /// Whether the user has what a build needs to start from.
    Ownership { No => "No", Inventable => "Can invent", Yes => "Yes" }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Decryptors {
    /// A row for each decryptor type ID; 0 is no decryptor.
    Each(BTreeSet<i64>),
    /// Only the most profitable.
    BestProfit,
    /// Only the best for ISK per hour.
    BestIskPerHour,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub scope: Scope,
    /// With owned blueprints, also T2 that can be invented from them.
    pub include_inventable: bool,
    /// With owned blueprints, also every T3 blueprint.
    pub include_t3: bool,
    pub tech: BTreeSet<Tech>,
    pub kinds: BTreeSet<Kind>,
    pub races: BTreeSet<Race>,
    pub sizes: BTreeSet<Size>,
    /// Only T1 blueprints sold by NPCs.
    pub npc_blueprints: bool,
    /// Item group, or every group.
    pub group: Option<String>,
    /// Words to look for, as described at `matches_text`.
    pub text: String,

    pub runs: i64,
    pub lines: i64,
    pub lab_lines: i64,
    pub num_blueprints: i64,
    /// Use as many invented copies as the runs need.
    pub auto_blueprints: bool,
    /// Levels for T1 blueprints that are not owned.
    pub me: i64,
    pub te: i64,
    pub decryptors: Decryptors,
    pub decryptors_for_t2: bool,
    pub decryptors_for_t3: bool,
    pub relics: BTreeSet<Relic>,

    /// `None` compares buying components with buying raw materials.
    pub compare: Option<Compare>,
    pub depth: ReactionDepth,
    pub tax: bool,
    pub fee: BrokerFee,
    pub sell_excess: bool,
    pub ignore_invention: bool,
    pub ignore_minerals: bool,
    pub ignore_t1_item: bool,
    /// Add the price set for each blueprint to its cost.
    pub include_blueprint_cost: bool,
    pub only_can_build: bool,
    pub only_can_invent: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scope: Scope::All,
            include_inventable: true,
            include_t3: true,
            tech: Tech::ALL.iter().copied().collect(),
            kinds: Kind::ALL.iter().copied().collect(),
            races: Race::ALL.iter().copied().collect(),
            sizes: Size::ALL.iter().copied().collect(),
            npc_blueprints: false,
            group: None,
            text: String::new(),
            runs: 1,
            lines: 1,
            lab_lines: 1,
            num_blueprints: 1,
            auto_blueprints: true,
            me: 0,
            te: 0,
            decryptors: Decryptors::Each([0].into()),
            decryptors_for_t2: true,
            decryptors_for_t3: true,
            relics: [Relic::Wrecked].into(),
            compare: None,
            depth: ReactionDepth::Advanced,
            tax: true,
            fee: BrokerFee::None,
            sell_excess: true,
            ignore_invention: false,
            ignore_minerals: false,
            ignore_t1_item: false,
            include_blueprint_cost: false,
            only_can_build: false,
            only_can_invent: false,
        }
    }
}

/// A blueprint as the list describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub blueprint_id: i64,
    pub item_id: i64,
    pub item: String,
    pub group: String,
    pub category: String,
    pub tech: Tech,
    pub kind: Kind,
    pub race: Race,
    pub size: Size,
    pub favorite: bool,
    npc: bool,
    /// ME and TE, if owned.
    owned: Option<(i64, i64)>,
    inventable: bool,
    max_runs: i64,
    additional_costs: f64,
}

/// One way to build a blueprint.
#[derive(Debug, Clone, PartialEq)]
struct Variant {
    request: BlueprintRequest,
    /// Decryptor and relic used.
    inputs: String,
}

/// Something to calculate. Several variants compete for one place in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    listed: Listed,
    ownership: Ownership,
    variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub listed: Listed,
    pub ownership: Ownership,
    pub inputs: String,
    pub compare: Compare,
    /// Recalculates this row.
    pub request: BlueprintRequest,
    pub me: i64,
    pub te: i64,
    pub num_blueprints: i64,
    /// Units made.
    pub units: i64,
    pub totals: Totals,
    pub market_value: f64,
    pub job_costs: f64,
    pub taxes: f64,
    pub broker_fees: f64,
    pub invention_cost: f64,
    pub copy_cost: f64,
    pub invention_chance: Option<f64>,
    pub time: f64,
    pub volume: f64,
    pub can_build: bool,
    pub can_invent: bool,
}

impl Row {
    fn new(job: &Job, variant: &Variant, bp: &Blueprint, compare: Compare) -> Self {
        let components = compare == Compare::Components;
        let invention = bp.invention.as_ref().filter(|_| variant.request.include_invention_cost);
        // Buying components means the jobs that make them are not run.
        let not_run = if components { bp.usage.sub_jobs() } else { 0.0 };
        Self {
            listed: job.listed.clone(),
            ownership: job.ownership,
            inputs: variant.inputs.clone(),
            compare,
            request: variant.request.clone(),
            me: bp.me,
            te: bp.te,
            num_blueprints: bp.num_blueprints,
            units: bp.units(),
            totals: if components { bp.component } else { bp.raw },
            market_value: bp.market_value,
            job_costs: bp.usage.total() - not_run,
            taxes: bp.taxes,
            broker_fees: bp.broker_fees,
            invention_cost: invention.map_or(0.0, |i| i.cost),
            copy_cost: invention.map_or(0.0, |i| i.copy_cost),
            invention_chance: bp.invention.as_ref().map(|i| i.chance),
            time: if components { bp.production_time } else { bp.total_time },
            volume: bp.info.volume * bp.runs as f64,
            can_build: bp.can_build,
            can_invent: bp.invention.as_ref().is_none_or(|i| i.can_invent),
        }
    }

    /// Share of the money spent that comes back as profit.
    pub fn return_on_cost(&self) -> f64 {
        if self.totals.cost > 0.0 { self.totals.profit / self.totals.cost } else { 0.0 }
    }

    /// Average daily sales over what the lines could make in a day. Above 1,
    /// the market takes more than you can build.
    pub fn sales_ratio(&self, sales: &Sales) -> Option<f64> {
        let made_per_day = self.units as f64 * 86_400.0 / self.time;
        (made_per_day.is_finite() && made_per_day > 0.0).then(|| sales.per_day() / made_per_day)
    }
}

/// What sold in a region over a period.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sales {
    /// Days with any sales.
    pub days: i64,
    pub volume: i64,
    pub orders: i64,
    /// Change along the trend line of the average price, over the last price.
    pub trend: f64,
}

impl Sales {
    pub fn per_day(&self) -> f64 {
        if self.days > 0 { self.volume as f64 / self.days as f64 } else { 0.0 }
    }

    fn new(days: &[(f64, i64, i64)]) -> Self {
        Self {
            days: days.len() as i64,
            volume: days.iter().map(|d| d.1).sum(),
            orders: days.iter().map(|d| d.2).sum(),
            trend: trend(days.iter().map(|d| d.0)),
        }
    }
}

/// Fits a straight line through daily prices by least squares.
fn trend(prices: impl ExactSizeIterator<Item = f64>) -> f64 {
    let n = prices.len() as f64;
    if n < 2.0 {
        return 0.0;
    }
    let (mut x_sum, mut y_sum, mut xy_sum, mut xx_sum) = (0.0, 0.0, 0.0, 0.0);
    for (i, y) in prices.enumerate() {
        let x = (i + 1) as f64;
        x_sum += x;
        y_sum += y;
        xy_sum += x * y;
        xx_sum += x * x;
    }
    let slope = (n * xy_sum - x_sum * y_sum) / (n * xx_sum - x_sum * x_sum);
    let start = (y_sum - slope * x_sum) / n;
    let today = slope * n + start;
    if today == 0.0 { 0.0 } else { slope * n / today }
}

/// Whether a name or group fits a search. Commas separate alternatives, and
/// everything after "not" is left out: "mining crystal not rig, jaspet".
fn matches_text(search: &str, name: &str, group: &str) -> bool {
    let search = format!(" {} ", search.to_lowercase());
    let (wanted, unwanted) = search.split_once(" not ").unwrap_or((&search, ""));
    let (name, group) = (name.to_lowercase(), group.to_lowercase());
    let terms = |list: &str| -> Vec<String> { list.split(',').map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).collect() };
    let found = |t: &String| name.contains(t) || group.contains(t);
    let wanted = terms(wanted);
    (wanted.is_empty() || wanted.iter().any(found)) && !terms(unwanted).iter().any(found)
}

fn kind(category: &str, group: &str, blueprint_group: &str) -> Kind {
    match category {
        _ if blueprint_group.ends_with("Reaction Formulas") => Kind::Reactions,
        _ if group == "Station Components" => Kind::Structures,
        _ if group.contains("Components") => Kind::Components,
        _ if blueprint_group == "Rig Blueprint" => Kind::Rigs,
        "Ship" => Kind::Ships,
        "Module" => Kind::Modules,
        "Charge" => Kind::Ammo,
        "Drone" | "Fighter" => Kind::Drones,
        "Subsystem" => Kind::Subsystems,
        "Implant" => Kind::Boosters,
        "Deployable" => Kind::Deployables,
        "Starbase" | "Structure" => Kind::Structures,
        "Structure Module" => Kind::StructureModules,
        "Structure Rigs" => Kind::StructureRigs,
        "Celestial" | "Orbitals" | "Sovereignty Structures" | "Station" | "Accessories" => Kind::Celestials,
        _ => Kind::Other,
    }
}

impl Db {
    /// Every blueprint in the game, in the order the list shows them.
    pub fn listed_blueprints(&self) -> Result<Vec<Listed>> {
        self.rows(
            "SELECT BP.BLUEPRINT_ID, BP.ITEM_ID, BP.ITEM_NAME, BP.ITEM_GROUP, BP.ITEM_CATEGORY, BP.BLUEPRINT_GROUP, BP.ITEM_TYPE, \
             COALESCE(BP.RACE_ID, 0), BP.SIZE_GROUP, BP.FAVORITE, BT.marketGroupID IS NOT NULL, O.ME, O.TE, BP.MAX_PRODUCTION_LIMIT, \
             COALESCE(BP.ADDITIONAL_COSTS, 0), EXISTS (SELECT 1 FROM INDUSTRY_ACTIVITY_PRODUCTS P \
             JOIN OWNED_BLUEPRINTS S ON S.BLUEPRINT_ID = P.blueprintTypeID AND S.USER_ID = ?1 AND S.OWNED <> 0 \
             WHERE P.activityID = 8 AND P.productTypeID = BP.BLUEPRINT_ID) \
             FROM ALL_BLUEPRINTS BP JOIN INVENTORY_TYPES BT ON BT.typeID = BP.BLUEPRINT_ID \
             LEFT JOIN OWNED_BLUEPRINTS O ON O.BLUEPRINT_ID = BP.BLUEPRINT_ID AND O.USER_ID = ?1 AND O.OWNED <> 0 \
             WHERE BP.IGNORE = 0 ORDER BY BP.ITEM_GROUP, BP.ITEM_NAME",
            [SHARED_OWNER],
            |r| {
                let (group, category, blueprint_group): (String, String, String) = (r.get(3)?, r.get(4)?, r.get(5)?);
                let (me, te): (Option<i64>, Option<i64>) = (r.get(11)?, r.get(12)?);
                Ok(Listed {
                    blueprint_id: r.get(0)?,
                    item_id: r.get(1)?,
                    item: r.get(2)?,
                    kind: kind(&category, &group, &blueprint_group),
                    group,
                    category,
                    tech: match r.get(6)? {
                        2 => Tech::T2,
                        14 => Tech::T3,
                        3 => Tech::Storyline,
                        15 => Tech::Pirate,
                        16 => Tech::Navy,
                        _ => Tech::T1,
                    },
                    race: match r.get(7)? {
                        1 => Race::Caldari,
                        2 => Race::Minmatar,
                        4 => Race::Amarr,
                        8 => Race::Gallente,
                        15 => Race::Pirate,
                        _ => Race::Other,
                    },
                    size: match r.get::<_, String>(8)?.as_str() {
                        "S" => Size::Small,
                        "M" => Size::Medium,
                        "L" => Size::Large,
                        _ => Size::ExtraLarge,
                    },
                    favorite: r.get(9)?,
                    npc: r.get(10)?,
                    owned: me.zip(te),
                    max_runs: r.get(13)?,
                    additional_costs: r.get(14)?,
                    inventable: r.get(15)?,
                })
            },
        )
    }

    pub fn is_favorite(&self, blueprint_id: i64) -> Result<bool> {
        let found = self.row("SELECT FAVORITE FROM ALL_BLUEPRINTS_FACT WHERE BLUEPRINT_ID = ?", [blueprint_id], |r| r.get(0))?;
        Ok(found.unwrap_or(false))
    }

    pub fn set_favorite(&self, blueprint_id: i64, favorite: bool) -> Result<()> {
        self.conn
            .execute("UPDATE ALL_BLUEPRINTS_FACT SET FAVORITE = ? WHERE BLUEPRINT_ID = ?", rusqlite::params![favorite, blueprint_id])?;
        Ok(())
    }

    /// Sales of items in a region over the last `days` full days. Items with
    /// no history are left out.
    pub fn sales(&self, region: i64, days: i64, items: impl IntoIterator<Item = i64>) -> Result<HashMap<i64, Sales>> {
        let mut found = HashMap::new();
        for item in items {
            let history = self.rows(
                "SELECT AVG_PRICE, TOTAL_VOLUME_FILLED, TOTAL_ORDERS_FILLED FROM MARKET_HISTORY WHERE TYPE_ID = ?1 AND REGION_ID = ?2 \
                 AND PRICE_HISTORY_DATE >= date('now', ?3) AND PRICE_HISTORY_DATE < date('now') ORDER BY PRICE_HISTORY_DATE",
                rusqlite::params![item, region, format!("-{days} days")],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if !history.is_empty() {
                found.insert(item, Sales::new(&history));
            }
        }
        Ok(found)
    }
}

impl Options {
    fn wants(&self, bp: &Listed) -> bool {
        self.tech.contains(&bp.tech)
            && self.kinds.contains(&bp.kind)
            && self.races.contains(&bp.race)
            && self.sizes.contains(&bp.size)
            && (!self.npc_blueprints || (bp.npc && bp.tech == Tech::T1))
            && self.group.as_ref().is_none_or(|g| *g == bp.group)
            && (self.scope != Scope::Favorites || bp.favorite)
            && matches_text(&self.text, &bp.item, &bp.group)
    }

    fn request(&self, db: &Db, bp: &Listed, me: i64, te: i64) -> Result<BlueprintRequest> {
        let price = if self.include_blueprint_cost { db.price(bp.blueprint_id)? } else { 0.0 };
        Ok(BlueprintRequest {
            blueprint_id: bp.blueprint_id,
            runs: self.runs,
            me,
            te,
            num_blueprints: self.num_blueprints,
            lines: self.lines,
            lab_lines: self.lab_lines,
            invent: false,
            include_invention_cost: !self.ignore_invention,
            include_copy_cost: !self.ignore_invention,
            include_lab_fees: !self.ignore_invention,
            build_buy: self.compare == Some(Compare::BuildBuy),
            depth: self.depth,
            sell_excess: self.sell_excess,
            tax: self.tax,
            fee: self.fee,
            ignore_minerals: self.ignore_minerals,
            ignore_t1_item: self.ignore_t1_item,
            additional_costs: bp.additional_costs + price,
            ..Default::default()
        })
    }

    /// Everything the filters let through, ready to calculate.
    pub fn jobs(&self, db: &Db) -> Result<Vec<Job>> {
        let decryptors = db.decryptors()?;
        let mut jobs = Vec::new();
        for bp in db.listed_blueprints()?.into_iter().filter(|bp| self.wants(bp)) {
            let from_owned = self.scope == Scope::Owned;
            let polarized = bp.item.contains("Polarized");
            let invented = matches!(bp.tech, Tech::T2 | Tech::T3) && !polarized;
            let sources = if invented { db.invention_sources(bp.blueprint_id)? } else { Vec::new() };

            // As researched, bought, or in the case of T2 and T3, owned.
            let researchable = bp.tech == Tech::T1 && bp.kind != Kind::Reactions;
            let levels = match bp.owned {
                Some(levels) if researchable || invented => Some(levels),
                None if researchable => Some((self.me, self.te)),
                None if invented && sources.is_empty() => Some((BASE_INVENTED_ME, BASE_INVENTED_TE)),
                None if invented => None,
                _ => Some((0, 0)),
            };
            if let Some((me, te)) = levels
                && (bp.owned.is_some() || !from_owned)
            {
                let variant = Variant { request: self.request(db, &bp, me, te)?, inputs: String::new() };
                let ownership = if bp.owned.is_some() { Ownership::Yes } else { Ownership::No };
                jobs.push(Job { listed: bp.clone(), ownership, variants: vec![variant] });
            }

            let include = match bp.tech {
                Tech::T3 => self.include_t3,
                _ => self.include_inventable && bp.inventable,
            };
            if sources.is_empty() || (from_owned && !include) {
                continue;
            }
            let ownership = if bp.inventable { Ownership::Inventable } else { Ownership::No };
            let sources = match bp.tech {
                Tech::T3 => sources.iter().filter(|s| self.relics.iter().any(|r| s.name.contains(r.label()))).collect(),
                _ => vec![&sources[0]],
            };
            for source in sources {
                let runs = match bp.tech {
                    Tech::T3 => db.invention_odds(source.id, bp.blueprint_id)?.map_or(bp.max_runs, |odds| odds.0),
                    _ => bp.max_runs,
                };
                let variant = |decryptor: &Decryptor| -> Result<Variant> {
                    let mut request = self.request(db, &bp, 0, 0)?;
                    request.invent = true;
                    request.invention_source = Some(source.id);
                    if self.auto_blueprints {
                        request.num_blueprints = div_ceil(self.runs, (runs + decryptor.runs).max(1));
                    }
                    let mut inputs = Vec::new();
                    if !decryptor.is_none() {
                        request.decryptor = DecryptorChoice::Specific(decryptor.type_id);
                        inputs.push(decryptor.name.as_str());
                    }
                    if bp.tech == Tech::T3 {
                        inputs.push(&source.name);
                    }
                    Ok(Variant { inputs: inputs.join(", "), request })
                };
                let allowed = if bp.tech == Tech::T3 { self.decryptors_for_t3 } else { self.decryptors_for_t2 };
                let all = || std::iter::once(Decryptor::none()).chain(decryptors.iter().cloned());
                match &self.decryptors {
                    _ if !allowed => jobs.push(Job { listed: bp.clone(), ownership, variants: vec![variant(&Decryptor::none())?] }),
                    Decryptors::Each(chosen) => {
                        for d in all().filter(|d| chosen.contains(&d.type_id)) {
                            jobs.push(Job { listed: bp.clone(), ownership, variants: vec![variant(&d)?] });
                        }
                    }
                    _ => jobs.push(Job { listed: bp.clone(), ownership, variants: all().map(|d| variant(&d)).collect::<Result<_>>()? }),
                }
            }
        }
        Ok(jobs)
    }

    fn calculate(&self, db: &Db, planner: &Planner, job: &Job) -> Result<Vec<Row>> {
        let mut best: Vec<Row> = Vec::new();
        for variant in &job.variants {
            let bp = planner.calculate(db, &variant.request)?;
            let can_invent = bp.invention.as_ref().is_none_or(|i| i.can_invent);
            if (self.only_can_build && !bp.can_build) || (self.only_can_invent && !can_invent) {
                continue;
            }
            let compared = match self.compare {
                Some(compare) => vec![compare],
                None if bp.has_components => vec![Compare::Components, Compare::Raw],
                None => vec![Compare::Raw],
            };
            for compare in compared {
                let row = Row::new(job, variant, &bp, compare);
                let score = |r: &Row| match self.decryptors {
                    Decryptors::BestIskPerHour => r.totals.isk_per_hour,
                    _ => r.totals.profit,
                };
                match best.iter_mut().find(|r| r.compare == compare) {
                    Some(old) if score(&row) > score(old) => *old = row,
                    Some(_) => {}
                    None => best.push(row),
                }
            }
        }
        Ok(best)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scan {
    pub rows: Vec<Row>,
    /// Items that could not be calculated, and why.
    pub failures: Vec<(String, String)>,
    pub cancelled: bool,
}

/// Calculates jobs on several threads, each with its own connection.
///
/// `progress` is given the number finished. Setting `cancel` stops early and
/// returns what was done.
pub fn run(
    database: &Path,
    planner: &Planner,
    options: &Options,
    jobs: &[Job],
    threads: usize,
    cancel: &AtomicBool,
    progress: impl Fn(usize) + Sync,
) -> Result<Scan> {
    type Outcome = (usize, Result<Vec<Row>>);
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let outcomes: Mutex<Vec<Outcome>> = Mutex::default();
    let work = || -> Result<()> {
        let db = Db::open(database)?;
        let mut mine = Vec::new();
        while !cancel.load(Ordering::Relaxed) {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(i) else { break };
            mine.push((i, options.calculate(&db, planner, job)));
            progress(done.fetch_add(1, Ordering::Relaxed) + 1);
        }
        outcomes.lock().unwrap_or_else(PoisonError::into_inner).append(&mut mine);
        Ok(())
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.clamp(1, jobs.len().max(1))).map(|_| scope.spawn(work)).collect();
        workers.into_iter().try_for_each(|w| w.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })?;

    let mut outcomes = outcomes.into_inner().unwrap_or_else(PoisonError::into_inner);
    outcomes.sort_by_key(|(i, _)| *i);
    let mut scan = Scan { cancelled: outcomes.len() < jobs.len(), ..Default::default() };
    for (i, outcome) in outcomes {
        match outcome {
            Ok(rows) => scan.rows.extend(rows),
            Err(e) => scan.failures.push((jobs[i].listed.item.clone(), e.to_string())),
        }
    }
    Ok(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text() {
        let fits = |search, name| matches_text(search, name, "Mining Crystal");
        assert!(fits("", "Anything"));
        assert!(fits("hulk, veldspar", "Veldspar Crystal"));
        assert!(!fits("hulk, skiff", "Veldspar Crystal"));
        assert!(fits("mining crystal not rig, jaspet", "Veldspar Crystal"));
        assert!(!fits("mining crystal NOT rig, jaspet", "Jaspet Crystal"));
        assert!(!fits("not veldspar", "Veldspar Crystal"));
        // Part of a word is not the word "not".
        assert!(fits("nothing, veldspar", "Veldspar Crystal"));
    }

    #[test]
    fn price_trend() {
        // The original's worked example: a slope of 1.75 from 1.33 to 6.58.
        let expected = 5.25 / (1.75 * 3.0 + (14.5 - 10.5) / 3.0);
        assert!((trend([3.0, 5.0, 6.5].into_iter()) - expected).abs() < 1e-12);
        assert_eq!(trend([5.0; 4].into_iter()), 0.0);
        assert_eq!(trend([5.0].into_iter()), 0.0);
    }

    #[test]
    fn sales_ratio_compares_demand_with_output() {
        let sales = Sales::new(&[(1.0, 30, 3), (1.0, 50, 2)]);
        assert_eq!((sales.per_day(), sales.orders), (40.0, 5));
    }
}
