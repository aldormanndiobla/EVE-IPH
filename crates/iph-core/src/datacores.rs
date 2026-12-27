//! Datacores from research agents, and which agents pay best.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::{
    Db, Planner, Result,
    db::Named,
    fees::{BrokerFee, net_sale},
    ids::skill,
    skills::Skills,
};

/// What an agent charges to hand over one datacore.
const REDEEM_COST: f64 = 10_000.0;
const POINTS_PER_CORE: f64 = 100.0;

/// The highest buy order, by region or solar system and then item.
pub type LocalPrices = HashMap<(i64, i64), f64>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriceFrom {
    #[default]
    Stored,
    Region,
    System,
}

impl PriceFrom {
    pub const ALL: &[Self] = &[Self::Stored, Self::Region, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stored => "Stored prices",
            Self::Region => "Best buy order in the agent's region",
            Self::System => "Best buy order in the agent's system",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Standings before skills, by the ID of an agent, corporation or faction.
    pub standings: BTreeMap<i64, f64>,
    pub hidden_fields: BTreeSet<i64>,
    pub hidden_corporations: BTreeSet<i64>,
    /// Factions whose space is left out.
    pub hidden_space: BTreeSet<i64>,
    pub region: Option<i64>,
    pub high_sec: bool,
    /// Low and null security.
    pub low_sec: bool,
    /// Lists agents who will not work for you as well.
    pub unusable: bool,
    pub price: PriceFrom,
    pub tax: bool,
    pub fee: BrokerFee,
    /// The field each chosen agent researches.
    pub chosen: BTreeMap<i64, i64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            standings: BTreeMap::new(),
            hidden_fields: BTreeSet::new(),
            hidden_corporations: BTreeSet::new(),
            hidden_space: BTreeSet::new(),
            region: None,
            high_sec: true,
            low_sec: false,
            unusable: false,
            price: PriceFrom::default(),
            tax: true,
            fee: BrokerFee::None,
            chosen: BTreeMap::new(),
        }
    }
}

/// An agent and one field they research.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub agent: Named,
    pub level: i64,
    pub corporation: Named,
    pub faction: Named,
    /// The science skill, which is also the field.
    pub field: Named,
    pub datacore_id: i64,
    pub station: String,
    pub security: f64,
    pub system_id: i64,
    pub region: Named,
    /// The faction that holds the region.
    pub space: Option<i64>,
    /// With the agent, after skills.
    pub standing: f64,
    /// What stops you using the agent, if anything.
    pub needs: Option<String>,
    /// Of one datacore, before fees. None when it is not known.
    pub price: Option<f64>,
    pub cores_per_day: f64,
    pub isk_per_hour: f64,
    /// Among the best you can run at once.
    pub best: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Datacores {
    /// Best first.
    pub rows: Vec<Row>,
    /// The chosen agents, whether or not the filters show them.
    pub chosen: Vec<Row>,
    /// How many agents you can use at once.
    pub limit: usize,
}

impl Datacores {
    pub fn best_per_hour(&self) -> f64 {
        self.rows.iter().filter(|r| r.best).map(|r| r.isk_per_hour).sum()
    }

    pub fn chosen_per_hour(&self) -> f64 {
        self.chosen.iter().map(|r| r.isk_per_hour).sum()
    }
}

/// What the lists of filters offer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lists {
    pub fields: Vec<Named>,
    pub corporations: Vec<Named>,
    /// Those the agents belong to.
    pub factions: Vec<Named>,
    /// Those whose space the agents are in.
    pub spaces: Vec<Named>,
    pub regions: Vec<Named>,
}

/// A standing after Connections, or Diplomacy when it is negative.
pub fn effective_standing(base: f64, skills: &Skills) -> f64 {
    let level = match base {
        b if b > 0.0 => skills.level(skill::CONNECTIONS),
        b if b < 0.0 => skills.level(skill::DIPLOMACY),
        _ => return 0.0,
    };
    base + (10.0 - base) * 0.04 * level as f64
}

/// The standing an agent of a level asks for.
fn required_standing(level: i64) -> f64 {
    match level {
        ..=1 => 0.0,
        2 => 1.0,
        3 => 3.0,
        4 => 5.0,
        _ => 7.0,
    }
}

impl Options {
    pub fn calculate(&self, db: &Db, planner: &Planner, local: &LocalPrices) -> Result<Datacores> {
        let skills = &planner.skills;
        let standing = |id| effective_standing(self.standings.get(&id).copied().unwrap_or(0.0), skills);
        let mut stored = HashMap::new();
        let mut all = db.research_agents()?;
        for row in &mut all {
            let (corporation, faction) = (standing(row.corporation.id), standing(row.faction.id));
            row.standing = standing(row.agent.id);
            let trained = skills.level(row.field.id);
            let required = required_standing(row.level);
            row.needs = if trained == 0 {
                Some(format!("You have not trained {}.", row.field.name))
            } else if row.standing.max(corporation).max(faction) < required {
                Some(format!("Needs a standing of {required:.1} with the agent, corporation or faction."))
            } else if corporation < required - 2.0 {
                Some(format!("Needs a standing of {:.1} with the corporation.", required - 2.0))
            } else {
                None
            };

            let quality = 20.0 + 5.0 * skills.level(skill::NEGOTIATION) as f64 + row.standing;
            let points = ((trained + row.level) as f64).powi(2) * (1.0 + quality / 100.0);
            row.cores_per_day = points / POINTS_PER_CORE;
            let price = match self.price {
                PriceFrom::Stored => match stored.get(&row.datacore_id) {
                    Some(&price) => price,
                    None => *stored.entry(row.datacore_id).or_insert(db.price(row.datacore_id)?),
                },
                PriceFrom::Region => local.get(&(row.region.id, row.datacore_id)).copied().unwrap_or(0.0),
                PriceFrom::System => local.get(&(row.system_id, row.datacore_id)).copied().unwrap_or(0.0),
            };
            if price > 0.0 {
                row.price = Some(price);
                let value = net_sale(price, self.tax, self.fee, skills, &planner.settings) - REDEEM_COST;
                row.isk_per_hour = value * row.cores_per_day / 24.0;
            }
        }
        all.sort_by(|a, b| b.isk_per_hour.total_cmp(&a.isk_per_hour));

        let chosen = all.iter().filter(|r| self.chosen.get(&r.agent.id) == Some(&r.field.id)).cloned().collect();
        let mut rows: Vec<_> = all.into_iter().filter(|r| self.shows(r)).collect();
        let limit = 1 + skills.level(skill::RESEARCH_PROJECT_MANAGEMENT) as usize;
        let mut used = BTreeSet::new();
        for row in &mut rows {
            // An agent researches one field at a time.
            if used.len() < limit && row.needs.is_none() && row.isk_per_hour > 0.0 {
                row.best = used.insert(row.agent.id);
            }
        }
        Ok(Datacores { rows, chosen, limit })
    }

    fn shows(&self, row: &Row) -> bool {
        // The game rounds security to one place, so 0.45 is high.
        let high = row.security >= 0.45;
        (if high { self.high_sec } else { self.low_sec })
            && (self.unusable || row.needs.is_none())
            && self.region.is_none_or(|id| id == row.region.id)
            && !self.hidden_fields.contains(&row.field.id)
            && !self.hidden_corporations.contains(&row.corporation.id)
            && row.space.is_none_or(|id| !self.hidden_space.contains(&id))
    }
}

/// Two datacores are spelled differently from their skills.
fn datacore_name(field: &str) -> String {
    let field = field.replace("Amarr ", "Amarrian ").replace("Gallente ", "Gallentean ");
    format!("Datacore - {field}")
}

impl Db {
    /// Every agent and field, without prices or standings. Fields that no
    /// longer give datacores are left out.
    fn research_agents(&self) -> Result<Vec<Row>> {
        let fields = self.rows("SELECT DISTINCT RESEARCH_TYPE_ID, RESEARCH_TYPE FROM RESEARCH_AGENTS", [], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut datacores = HashMap::new();
        for (id, name) in fields {
            let sql = "SELECT typeID FROM INVENTORY_TYPES WHERE typeName = ? AND published <> 0";
            if let Some(core) = self.row(sql, [datacore_name(&name)], |r| r.get::<_, i64>(0))? {
                datacores.insert(id, core);
            }
        }
        let mut rows = self.rows(
            "SELECT A.AGENT_ID, A.AGENT_NAME, A.LEVEL, A.CORPORATION_ID, A.CORPORATION_NAME, F.factionID, A.FACTION, \
             A.RESEARCH_TYPE_ID, A.RESEARCH_TYPE, A.STATION, A.SECURITY, A.SOLAR_SYSTEM_ID, A.REGION_ID, A.REGION_NAME, R.factionID \
             FROM RESEARCH_AGENTS A LEFT JOIN FACTIONS F ON F.factionName = A.FACTION LEFT JOIN REGIONS R ON R.regionID = A.REGION_ID",
            [],
            |r| {
                let field = Named { id: r.get(7)?, name: r.get(8)? };
                Ok(Row {
                    agent: Named { id: r.get(0)?, name: r.get(1)? },
                    level: r.get(2)?,
                    corporation: Named { id: r.get(3)?, name: r.get(4)? },
                    faction: Named { id: r.get::<_, Option<i64>>(5)?.unwrap_or(0), name: r.get(6)? },
                    datacore_id: datacores.get(&field.id).copied().unwrap_or(0),
                    field,
                    station: r.get(9)?,
                    security: r.get(10)?,
                    system_id: r.get(11)?,
                    region: Named { id: r.get(12)?, name: r.get(13)? },
                    space: r.get(14)?,
                    standing: 0.0,
                    needs: None,
                    price: None,
                    cores_per_day: 0.0,
                    isk_per_hour: 0.0,
                    best: false,
                })
            },
        )?;
        rows.retain(|r| r.datacore_id != 0);
        Ok(rows)
    }

    pub fn research_lists(&self) -> Result<Lists> {
        let rows = self.research_agents()?;
        let factions: HashMap<i64, String> =
            self.rows("SELECT factionID, factionName FROM FACTIONS", [], |r| Ok((r.get(0)?, r.get(1)?)))?.into_iter().collect();
        let list = |pick: &dyn Fn(&Row) -> Option<Named>| {
            // By name, which also removes repeats.
            let found: BTreeMap<String, i64> = rows.iter().filter_map(pick).map(|n| (n.name, n.id)).collect();
            found.into_iter().map(|(name, id)| Named { id, name }).collect()
        };
        Ok(Lists {
            fields: list(&|r| Some(r.field.clone())),
            corporations: list(&|r| Some(r.corporation.clone())),
            factions: list(&|r| Some(r.faction.clone())),
            spaces: list(&|r| r.space.and_then(|id| Some(Named { id, name: factions.get(&id)?.clone() }))),
            regions: list(&|r| Some(r.region.clone())),
        })
    }
}
