//! Where a job runs, and the bonuses, taxes and cost index that apply there.

use std::collections::BTreeMap;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::{
    Db, Error, Result,
    ids::{self, activity, attribute, category, group, skill},
    settings::Settings,
    skills::Skills,
};

/// Upwell structures refine at 50% before structure, rig and skill bonuses.
const BASE_REFINE_RATE: f64 = 0.5;

/// What a facility is used for. Each purpose has its own saved facility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Purpose {
    Manufacturing,
    Components,
    CapitalComponents,
    Capitals,
    Supercapitals,
    T3Cruisers,
    T3Destroyers,
    Subsystems,
    Boosters,
    Reactions,
    Copying,
    Invention,
    T3Invention,
    Reprocessing,
}

impl Purpose {
    pub const ALL: [Purpose; 14] = [
        Self::Manufacturing,
        Self::Components,
        Self::CapitalComponents,
        Self::Capitals,
        Self::Supercapitals,
        Self::T3Cruisers,
        Self::T3Destroyers,
        Self::Subsystems,
        Self::Boosters,
        Self::Reactions,
        Self::Copying,
        Self::Invention,
        Self::T3Invention,
        Self::Reprocessing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Manufacturing => "Manufacturing",
            Self::Components => "Components",
            Self::CapitalComponents => "Capital components",
            Self::Capitals => "Capital ships",
            Self::Supercapitals => "Supercapitals",
            Self::T3Cruisers => "T3 cruisers",
            Self::T3Destroyers => "T3 destroyers",
            Self::Subsystems => "Subsystems",
            Self::Boosters => "Boosters and implants",
            Self::Reactions => "Reactions",
            Self::Copying => "Copying",
            Self::Invention => "Invention",
            Self::T3Invention => "T3 invention",
            Self::Reprocessing => "Reprocessing",
        }
    }

    pub fn activity(self) -> i64 {
        match self {
            Self::Reactions => activity::REACTIONS,
            Self::Copying => activity::COPYING,
            Self::Invention | Self::T3Invention => activity::INVENTION,
            Self::Reprocessing => activity::REPROCESSING,
            _ => activity::MANUFACTURING,
        }
    }

    /// `PRODUCTION_TYPE` in the original's SAVED_FACILITIES table.
    fn production_type(self) -> i64 {
        match self {
            Self::Manufacturing => 1,
            Self::Components => 2,
            Self::CapitalComponents => 3,
            Self::Capitals => 4,
            Self::Supercapitals => 5,
            Self::T3Cruisers => 6,
            Self::Subsystems => 7,
            Self::Boosters => 8,
            Self::Copying => 9,
            Self::Invention => 10,
            Self::Reactions => 11,
            Self::T3Invention => 12,
            Self::T3Destroyers => 13,
            Self::Reprocessing => 17,
        }
    }

    /// The facility that builds items of this group and category.
    pub fn for_item(item_group: i64, item_category: i64) -> Self {
        match item_group {
            g if group::is_reaction(g) => Self::Reactions,
            group::SUPERCARRIER | group::TITAN => Self::Supercapitals,
            group::CARRIER | group::DREADNOUGHT | group::CAPITAL_INDUSTRIAL_SHIP | group::FORCE_AUXILIARY => Self::Capitals,
            group::STRATEGIC_CRUISER => Self::T3Cruisers,
            group::TACTICAL_DESTROYER => Self::T3Destroyers,
            group::PROTECTIVE_COMPONENT => Self::Components,
            _ => match item_category {
                category::SUBSYSTEM => Self::Subsystems,
                category::IMPLANT => Self::Boosters,
                category::COMPONENT if group::is_capital_component(item_group) => Self::CapitalComponents,
                category::COMPONENT => Self::Components,
                _ => Self::Manufacturing,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Site {
    Station(i64),
    Structure { type_id: i64, rigs: Vec<i64> },
}

/// A user's choice of facility. `None` overrides use the calculated value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FacilityConfig {
    pub site: Site,
    pub system_id: i64,
    #[serde(default)]
    pub tax: Option<f64>,
    #[serde(default)]
    pub material: Option<f64>,
    #[serde(default)]
    pub time: Option<f64>,
    #[serde(default)]
    pub cost: Option<f64>,
    /// Faction warfare upgrade level of the system, 0 to 5.
    #[serde(default)]
    pub fw_level: u8,
    pub include_usage: bool,
}

pub type FacilityConfigs = BTreeMap<Purpose, FacilityConfig>;

#[derive(Debug, Clone, PartialEq)]
struct RigBonus {
    attribute: i64,
    activity: i64,
    group: Option<i64>,
    category: Option<i64>,
    bonus: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefineKind {
    Ore,
    MoonOre,
    Ice,
    Scrap,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facility {
    pub id: i64,
    pub name: String,
    pub system_name: String,
    pub purpose: Purpose,
    pub cost_index: f64,
    pub tax: f64,
    pub material: f64,
    pub time: f64,
    pub cost: f64,
    pub fw_level: u8,
    pub include_usage: bool,
    base: (f64, f64, f64),
    overridden: (bool, bool, bool),
    rig_bonuses: Vec<RigBonus>,
}

impl Facility {
    pub fn load(db: &Db, purpose: Purpose, config: &FacilityConfig, skills: &Skills, settings: &Settings) -> Result<Self> {
        let activity = purpose.activity();
        let (system_name, security): (String, f64) = db
            .row("SELECT solarSystemName, security FROM SOLAR_SYSTEMS WHERE solarSystemID = ?", [config.system_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .ok_or_else(|| Error::Invalid(format!("{}: unknown solar system", purpose.label())))?;
        let cost_index = db
            .row(
                "SELECT COST_INDEX FROM INDUSTRY_SYSTEMS_COST_INDICIES WHERE SOLAR_SYSTEM_ID = ? AND ACTIVITY_ID = ?",
                [config.system_id, activity],
                |r| r.get(0),
            )?
            .unwrap_or(0.0);

        let mut rig_bonuses = Vec::new();
        let (id, name, tax, base) = match &config.site {
            Site::Station(id) => {
                let (name, rate, tax): (String, f64, f64) = db
                    .row(
                        "SELECT STATION_NAME, REPROCESSING_EFFICIENCY, REPROCESSING_TAX_RATE FROM STATIONS WHERE STATION_ID = ?",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )?
                    .ok_or_else(|| Error::Invalid(format!("{}: choose a station", purpose.label())))?;
                if purpose == Purpose::Reprocessing {
                    (*id, name, station_refining_tax(tax, skills, settings), (rate, 1.0, 1.0))
                } else {
                    (*id, name, settings.station_tax, (1.0, 1.0, 1.0))
                }
            }
            Site::Structure { type_id, rigs } => {
                let (name, me, te, cost): (String, f64, f64, f64) = db
                    .row(
                        "SELECT UPWELL_STRUCTURE_NAME, MATERIAL_MULTIPLIER, TIME_MULTIPLIER, COST_MULTIPLIER \
                         FROM UPWELL_STRUCTURES WHERE UPWELL_STRUCTURE_TYPE_ID = ? AND ACTIVITY_ID = ?",
                        [*type_id, activity],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )?
                    .ok_or_else(|| Error::Invalid(format!("{}: that structure cannot run this activity", purpose.label())))?;
                let me = if purpose == Purpose::Reprocessing { BASE_REFINE_RATE * (1.0 + me) } else { me };
                for rig in rigs {
                    rig_bonuses.extend(load_rig(db, *rig, security)?);
                }
                (*type_id, name, settings.structure_tax, (me, te, cost))
            }
        };

        Ok(Self {
            id,
            name,
            system_name,
            purpose,
            cost_index,
            tax: config.tax.unwrap_or(tax),
            material: config.material.unwrap_or(base.0),
            time: config.time.unwrap_or(base.1),
            cost: config.cost.unwrap_or(base.2),
            fw_level: config.fw_level,
            include_usage: config.include_usage,
            base,
            overridden: (config.material.is_some(), config.time.is_some(), config.cost.is_some()),
            rig_bonuses,
        })
    }

    /// This facility with its multipliers set for building one kind of item.
    pub fn for_item(&self, item_group: i64, item_category: i64) -> Self {
        let mut f = self.clone();
        if f.rig_bonuses.is_empty() {
            return f;
        }
        let material = if group::is_capital_component(item_group) {
            self.rig_bonus(attribute::THUKKER_RIG_MATERIAL_BONUS, item_group, item_category)
        } else {
            None
        }
        .or_else(|| self.rig_bonus(attribute::RIG_MATERIAL_BONUS, item_group, item_category));
        if !self.overridden.0 {
            f.material = self.base.0 * (1.0 - material.unwrap_or(0.0));
        }
        if !self.overridden.1 {
            f.time = self.base.1 * (1.0 - self.rig_bonus(attribute::RIG_TIME_BONUS, item_group, item_category).unwrap_or(0.0));
        }
        if !self.overridden.2 {
            f.cost = self.base.2 * (1.0 - self.rig_bonus(attribute::RIG_COST_BONUS, item_group, item_category).unwrap_or(0.0));
        }
        f
    }

    /// First matching rig wins; bonuses of the same kind do not stack.
    fn rig_bonus(&self, attribute: i64, item_group: i64, item_category: i64) -> Option<f64> {
        let activity = self.purpose.activity();
        let lab_job = matches!(activity, activity::COPYING | activity::INVENTION | activity::RESEARCH_TIME | activity::RESEARCH_MATERIAL);
        let (item_group, item_category) = if lab_job { (0, category::BLUEPRINT) } else { (item_group, item_category) };
        self.rig_bonuses
            .iter()
            .find(|b| {
                b.activity == activity
                    && b.attribute == attribute
                    && match b.group {
                        Some(g) => g == item_group,
                        None => b.category == Some(item_category),
                    }
            })
            .map(|b| b.bonus)
    }

    /// Yield before skills and implants.
    pub fn refine_rate(&self, kind: RefineKind) -> f64 {
        let item_group = match kind {
            RefineKind::Scrap => return self.base.0.min(BASE_REFINE_RATE),
            _ if self.overridden.0 => return self.material,
            RefineKind::Ore => group::ARKONOR,
            RefineKind::MoonOre => group::COMMON_MOON_ASTEROIDS,
            RefineKind::Ice => group::ICE,
        };
        match self.rig_bonus(attribute::REFINING_YIELD_MULTIPLIER, item_group, category::ASTEROID) {
            Some(b) if b > 0.0 => b * 100.0 * (self.material / BASE_REFINE_RATE),
            _ => self.material,
        }
    }

    /// Share of the job cost left after faction warfare upgrades.
    pub fn fw_multiplier(&self) -> f64 {
        1.0 - f64::from(self.fw_level.min(5)) / 10.0
    }

    pub(crate) fn is_fulcrum(&self) -> bool {
        self.id == ids::FULCRUM_STATION
    }
}

fn station_refining_tax(rate: f64, skills: &Skills, settings: &Settings) -> f64 {
    let base = settings.reprocessing_standing;
    let standing = base + (10.0 - base) * 0.04 * skills.level(skill::CONNECTIONS) as f64;
    (rate * (1.0 - 0.75 * standing / 5.0)).max(0.0)
}

fn load_rig(db: &Db, rig: i64, security: f64) -> Result<Vec<RigBonus>> {
    let security_attribute = if security <= 0.0 {
        attribute::NULL_SEC_MODIFIER
    } else if security < 0.45 {
        attribute::LOW_SEC_MODIFIER
    } else {
        attribute::HI_SEC_MODIFIER
    };
    // A rig without a modifier for this security band gives no bonus there.
    let Some(modifier) = db.attribute(rig, security_attribute)? else {
        return Ok(Vec::new());
    };
    db.rows(
        "SELECT A.attributeID, E.activityID, E.groupID, E.categoryID, ABS(A.value * ?2 / 100) \
         FROM ENGINEERING_RIG_BONUSES E JOIN TYPE_ATTRIBUTES A ON A.typeID = E.typeID \
         WHERE E.typeID = ?1 AND A.value <> 0 AND A.attributeID IN (717, 2593, 2594, 2595, 2653)",
        rusqlite::params![rig, modifier],
        |r| Ok(RigBonus { attribute: r.get(0)?, activity: r.get(1)?, group: r.get(2)?, category: r.get(3)?, bonus: r.get(4)? }),
    )
}

/// The facilities the original program starts with.
pub fn default_configs(db: &Db) -> Result<FacilityConfigs> {
    let mut stmt = db.conn.prepare(
        "SELECT FACILITY_ID, FACILITY_TYPE, SOLAR_SYSTEM_ID, INCLUDE_ACTIVITY_USAGE FROM SAVED_FACILITIES \
         WHERE CHARACTER_ID = 0 AND FACILITY_VIEW = 0 AND PRODUCTION_TYPE = ?",
    )?;
    let mut configs = FacilityConfigs::new();
    for purpose in Purpose::ALL {
        let config = stmt
            .query_row([purpose.production_type()], |r| {
                let id = r.get(0)?;
                let site = match r.get::<_, i64>(1)? {
                    0 => Site::Station(id),
                    _ => Site::Structure { type_id: id, rigs: Vec::new() },
                };
                Ok(FacilityConfig {
                    site,
                    system_id: r.get(2)?,
                    tax: None,
                    material: None,
                    time: None,
                    cost: None,
                    fw_level: 0,
                    include_usage: r.get(3)?,
                })
            })
            .optional()?;
        configs.insert(
            purpose,
            config.ok_or_else(|| Error::Invalid(format!("the database has no default facility for {}", purpose.label())))?,
        );
    }
    Ok(configs)
}
