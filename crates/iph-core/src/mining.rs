//! Mining: what an hour of ore, ice or gas is worth with a given ship.
//!
//! Bonuses come from the game's attributes, each tied to the skill it names, so
//! the same sums work for every ship.

use std::collections::{BTreeMap, BTreeSet, HashMap, hash_map::Entry};

use serde::{Deserialize, Serialize};

use crate::{
    Db, Planner, Result,
    db::Named,
    facility::Purpose,
    fees::{BrokerFee, net_sale},
    ids::{attribute, skill},
    reprocessing::reprocess,
    skills::{RequiredSkill, RequiredSkills, Skills},
};

/// A ship without mining bonuses, such as a battleship fitted with miners.
pub const OTHER_SHIP: i64 = 0;
pub const PORPOISE: i64 = 42244;
pub const ORCA: i64 = 28606;
pub const RORQUAL: i64 = 28352;

const SHIPS: [i64; 17] = [
    32880, // Venture
    89648, // Venture Consortium Issue
    89240, // Pioneer
    89647, // Pioneer Consortium Issue
    89649, // Outrider
    33697, // Prospect
    37135, // Endurance
    17480, // Procurer
    17478, // Retriever
    17476, // Covetor
    22546, // Skiff
    22548, // Mackinaw
    22544, // Hulk
    89607, // Odysseus
    PORPOISE, ORCA, RORQUAL,
];
const VENTURE: i64 = 32880;
const PROCURER: i64 = 17480;

const MINING_LASER: i64 = 54;
const STRIP_MINER: i64 = 464;
const CRYSTAL_MINER: i64 = 483;
const GAS_SCOOP: i64 = 737;
const GAS_HARVESTER: i64 = 4138;
const UPGRADE_GROUP: i64 = 546;
const DRONE_GROUP: i64 = 101;
const DRONE_RIG_GROUP: i64 = 778;
const BARGE_GROUPS: [i64; 2] = [463, 543];
const ABYSSAL: i64 = 15;

const MERCOXIT_RIG: i64 = 32817;
const ICE_RIG: i64 = 32819;
const MICHI: i64 = 20700;
const MINDLINK: i64 = 22559;
const BURST: [i64; 2] = [42528, 43551];
const RANGE_CHARGE: i64 = 42829;
const CYCLE_CHARGE: i64 = 42830;
const HEAVY_WATER: i64 = 16272;

const EDENCOM_CYCLE: f64 = 0.9;
const MAX_DRONES: i64 = 5;

/// Dogma attributes used only here.
mod attr {
    pub const LOW_SLOTS: i64 = 12;
    pub const HI_SLOTS: i64 = 14;
    pub const TURRETS: i64 = 102;
    pub const RIG_SLOTS: i64 = 1137;
    pub const MAX_RANGE: i64 = 54;
    pub const IMPLANT_DURATION: i64 = 66;
    pub const DURATION: i64 = 73;
    pub const AMOUNT: i64 = 77;
    pub const AMOUNT_MULTIPLIER: i64 = 207;
    pub const AMOUNT_BONUS: i64 = 434;
    pub const ICE_CYCLE_BONUS: i64 = 780;
    pub const DRONE_CYCLE_BONUS: i64 = 293;
    pub const BANDWIDTH: i64 = 1271;
    pub const BANDWIDTH_USED: i64 = 1272;
    pub const DRONE_BAY: i64 = 283;
    pub const MINING_HOLD: i64 = 1556;
    pub const FLEET_HANGAR: i64 = 912;
    pub const WASTE_VOLUME: i64 = 3153;
    pub const WASTE_CHANCE: i64 = 3154;
    pub const CHARGE_GROUPS: [i64; 2] = [604, 605];

    pub const CRYSTAL_YIELD: i64 = 782;
    pub const CRYSTAL_WASTE_VOLUME: i64 = 3159;
    pub const CRYSTAL_WASTE_CHANCE: i64 = 3160;
    pub const CRYSTAL_DURATION: i64 = 3161;

    pub const ROLE_ORE_YIELD: i64 = 3177;
    pub const ROLE_ORE_YIELD_DESTROYER: i64 = 5986;
    pub const ROLE_GAS_YIELD: i64 = 3239;
    pub const ROLE_ORE_DURATION: i64 = 3230;
    pub const ROLE_ICE_DURATION: i64 = 3178;
    pub const ROLE_GAS_DURATION: [i64; 2] = [3225, 5952];

    pub const DIRECTOR_BONUS: i64 = 2572;
    pub const MINDLINK_BONUS: i64 = 884;
    pub const BURST_STRENGTH: i64 = 2469;
    pub const CHARGE_BONUS: i64 = 2596;
    pub const CORE_DRONE_ORE: i64 = 2585;
    pub const CORE_DRONE_ICE: i64 = 2586;
    pub const CORE_BURST: i64 = 2587;
    pub const FUEL: i64 = 714;
    pub const FUEL_SAVED: i64 = 885;

    /// (skill, level) pairs.
    pub const REQUIRED: [(i64, i64); 5] = [(182, 277), (183, 278), (184, 279), (1285, 1286), (1289, 1287)];
    pub const FITS_GROUP: [i64; 20] =
        [1298, 1299, 1300, 1301, 1872, 1879, 1880, 1881, 2065, 2396, 2476, 2477, 2478, 2479, 2480, 2481, 2482, 2483, 2484, 2485];
    pub const FITS_TYPE: [i64; 12] = [1302, 1303, 1304, 1305, 1944, 2103, 2463, 2486, 2487, 2488, 2758, 5948];
}

/// Ship bonuses in percent per level, as (attribute, skill).
type Bonuses = &'static [(i64, i64)];
const ORE_YIELD: Bonuses = &[
    (1842, skill::MINING_FRIGATE),
    (3191, skill::EXPEDITION_FRIGATES),
    (3181, skill::MINING_BARGE),
    (3197, skill::EXHUMERS),
    (5820, skill::MINING_DESTROYER),
];
const ORE_DURATION: Bonuses = &[(3193, skill::EXHUMERS)];
const ICE_DURATION: Bonuses =
    &[(3240, skill::MINING_FRIGATE), (3167, skill::EXPEDITION_FRIGATES), (3182, skill::MINING_BARGE), (3194, skill::EXHUMERS)];
const GAS_DURATION: Bonuses = &[
    (3237, skill::MINING_FRIGATE),
    (5822, skill::MINING_DESTROYER),
    (3183, skill::MINING_BARGE),
    (3226, skill::EXHUMERS),
    (5940, skill::EXPEDITION_COMMAND_SHIPS),
];
const HOLD: Bonuses = &[(3187, skill::MINING_BARGE), (3198, skill::EXHUMERS), (3212, skill::INDUSTRIAL_COMMAND_SHIPS)];
const ORE_RANGE: Bonuses = &[(3184, skill::MINING_BARGE), (5821, skill::MINING_DESTROYER)];
const ICE_RANGE: Bonuses = &[(3185, skill::MINING_BARGE)];
const DRONE_ORE_YIELD: Bonuses = &[(3221, skill::INDUSTRIAL_COMMAND_SHIPS), (3223, skill::CAPITAL_INDUSTRIAL_SHIPS)];
const DRONE_ICE_DURATION: Bonuses = &[(3222, skill::INDUSTRIAL_COMMAND_SHIPS), (3224, skill::CAPITAL_INDUSTRIAL_SHIPS)];
const BURST_BONUS: Bonuses = &[(1358, skill::INDUSTRIAL_COMMAND_SHIPS), (1240, skill::CAPITAL_INDUSTRIAL_SHIPS)];
const CORE_FUEL: Bonuses = &[(3204, skill::INDUSTRIAL_COMMAND_SHIPS), (1239, skill::CAPITAL_INDUSTRIAL_SHIPS)];

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
        }
    };
}

choices!(Harvest { Ore => "Ore", Ice => "Ice", Gas => "Gas" });
choices!(
    /// The form in which the harvest is sold.
    Sale { Refined => "Refined", Compressed => "Compressed", Raw => "As mined" }
);
choices!(Security { High => "High sec", Low => "Low sec", Null => "Null sec" });
choices!(Space {
    Amarr => "Amarr",
    Caldari => "Caldari",
    Gallente => "Gallente",
    Minmatar => "Minmatar",
    Triglavian => "Triglavian",
    Moon => "Moon",
    Wormhole => "Wormhole",
});
choices!(Crystal { A1 => "Type A I", B1 => "Type B I", C1 => "Type C I", A2 => "Type A II", B2 => "Type B II", C2 => "Type C II" });
choices!(Rig {
    Empty => "No rig",
    Drone1 => "Drone Mining Augmentor I",
    Drone2 => "Drone Mining Augmentor II",
    Ice => "Ice Harvester Accelerator I",
    Mercoxit => "Deep Core Mining Optimization I",
});
choices!(Module { Off => "None", T1 => "Tech I", T2 => "Tech II" });

impl Harvest {
    /// The skill that marks a module as being for this harvest.
    fn skill(self) -> i64 {
        match self {
            Self::Ore => skill::MINING,
            Self::Ice => skill::ICE_HARVESTING,
            Self::Gas => skill::GAS_CLOUD_HARVESTING,
        }
    }

    fn implants(self) -> [i64; 3] {
        match self {
            Self::Ore => [27102, 22534, 22535],
            Self::Ice => [27103, 22570, 22571],
            Self::Gas => [27240, 27238, 27239],
        }
    }
}

impl Module {
    fn pick(self, choices: [i64; 2]) -> Option<i64> {
        match self {
            Self::Off => None,
            Self::T1 => Some(choices[0]),
            Self::T2 => Some(choices[1]),
        }
    }
}

/// One miner's ship and fitting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub ship: i64,
    /// Chosen by `fit` when it is not one the ship can use.
    pub laser: i64,
    pub lasers: i64,
    pub upgrade: Option<i64>,
    pub upgrades: i64,
    pub implant: Option<i64>,
    /// Michi's Excavation Augmentor, for ore.
    pub michi: bool,
    pub rigs: [Rig; 3],
    pub drone: Option<i64>,
    pub drones: i64,
    /// Seconds per cycle as shown in the game, in place of the calculated time.
    pub cycle: Option<f64>,
}

impl Setup {
    pub fn new(ship: i64) -> Self {
        Self {
            ship,
            laser: 0,
            // More than any ship has, so that `fit` fills every slot.
            lasers: 99,
            upgrade: None,
            upgrades: 99,
            implant: None,
            michi: false,
            rigs: [Rig::Empty; 3],
            drone: None,
            drones: MAX_DRONES,
            cycle: None,
        }
    }
}

impl Default for Setup {
    fn default() -> Self {
        Self::new(VENTURE)
    }
}

/// A fleet mate giving mining bursts. Their skills are entered separately.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Booster {
    pub ship: i64,
    pub ship_skill: u8,
    pub director: u8,
    pub mindlink: bool,
    pub cycle: Module,
    pub range: Module,
    pub core: Module,
    pub reconfiguration: u8,
    pub drone: Option<i64>,
    pub drones: i64,
    /// Level of every mining drone skill.
    pub drone_skill: u8,
    pub rigs: [Rig; 3],
}

impl Default for Booster {
    fn default() -> Self {
        Self {
            ship: PORPOISE,
            ship_skill: 5,
            director: 5,
            mindlink: false,
            cycle: Module::T1,
            range: Module::Off,
            core: Module::Off,
            reconfiguration: 5,
            drone: None,
            drones: MAX_DRONES,
            drone_skill: 5,
            rigs: [Rig::Empty; 3],
        }
    }
}

impl Booster {
    fn skills(&self) -> Skills {
        [
            (skill::INDUSTRIAL_COMMAND_SHIPS, self.ship_skill),
            (skill::CAPITAL_INDUSTRIAL_SHIPS, self.ship_skill),
            (skill::MINING_DIRECTOR, self.director),
            (skill::INDUSTRIAL_RECONFIGURATION, self.reconfiguration),
            (skill::CAPITAL_INDUSTRIAL_RECONFIGURATION, self.reconfiguration),
            (skill::DRONES, 5),
            (skill::DRONE_INTERFACING, self.drone_skill),
            (skill::MINING_DRONE_OPERATION, self.drone_skill),
            (skill::MINING_DRONE_SPECIALIZATION, self.drone_skill),
            (skill::ICE_DRONE_OPERATION, self.drone_skill),
            (skill::ICE_DRONE_SPECIALIZATION, self.drone_skill),
        ]
        .into_iter()
        .collect()
    }

    fn core(&self) -> Option<i64> {
        self.core.pick(match self.ship {
            PORPOISE => [62590, 62591],
            ORCA => [58945, 58950],
            RORQUAL => [28583, 42890],
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub harvest: Harvest,
    pub ore: Setup,
    pub ice: Setup,
    pub gas: Setup,
    pub miners: i64,
    pub security: BTreeSet<Security>,
    pub spaces: BTreeSet<Space>,
    /// Wormhole classes, 1 to 6.
    pub classes: BTreeSet<i64>,
    /// Richer kinds, such as Concentrated Veldspar.
    pub rich: bool,
    /// Ores found only near A0 stars.
    pub a0: bool,
    pub edencom: bool,
    /// Ignored by miners that take none. With none chosen, they go without.
    pub crystals: BTreeSet<Crystal>,
    pub sales: BTreeSet<Sale>,
    pub tax: bool,
    pub fee: BrokerFee,
    /// Someone else empties the hold, so mining never stops.
    pub hauled: bool,
    pub round_trip: i64,
    /// m³ carried per trip; the ship's own hold if `None`.
    pub hold: Option<f64>,
    pub boosted: bool,
    pub booster: Booster,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            harvest: Harvest::Ore,
            ore: Setup::new(VENTURE),
            ice: Setup::new(PROCURER),
            gas: Setup::new(VENTURE),
            miners: 1,
            security: [Security::High].into(),
            spaces: Space::ALL.iter().copied().filter(|&s| s != Space::Wormhole).collect(),
            classes: (1..=6).collect(),
            rich: false,
            a0: false,
            edencom: false,
            crystals: BTreeSet::new(),
            sales: [Sale::Refined].into(),
            tax: true,
            fee: BrokerFee::None,
            hauled: true,
            round_trip: 60,
            hold: None,
            boosted: false,
            booster: Booster::default(),
        }
    }
}

/// Something that can be fitted, and whether the skills allow it.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: i64,
    pub name: String,
    pub usable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub ore_id: i64,
    pub name: String,
    /// Moon rarity, such as "R64", or where an unusual ore is found.
    pub note: &'static str,
    pub sale: Sale,
    pub crystal: Option<Crystal>,
    /// False when the crystal needs skills that are missing.
    pub usable: bool,
    /// After taxes and fees.
    pub unit_value: f64,
    /// Fraction recovered, when refined.
    pub refine_rate: Option<f64>,
    pub cycle: f64,
    /// Chance of each cycle destroying ore as well, and how much of it
    /// compared with the yield. This empties the rock but costs no income.
    pub waste_chance: f64,
    pub waste_volume: f64,
    /// For the whole fleet.
    pub units_per_hour: f64,
    pub drone_units_per_hour: f64,
    pub isk_per_hour: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mining {
    /// Best ISK per hour first.
    pub rows: Vec<Row>,
    /// Seconds, before crystals.
    pub cycle: f64,
    /// Metres.
    pub range: f64,
    /// m³ carried per trip.
    pub hold: f64,
    /// m³ an hour for each ship while mining, before crystals.
    pub laser_yield: f64,
    pub drone_yield: f64,
    pub booster_yield: f64,
    /// ISK an hour for the booster's industrial core.
    pub fuel_cost: f64,
    /// Skills the ship and its fitting need, such as "Mining Barge 1".
    pub missing: Vec<String>,
}

/// The attributes of one type; absent ones read as 0.
#[derive(Default)]
struct Attributes(HashMap<i64, f64>);

impl Attributes {
    fn get(&self, id: i64) -> f64 {
        self.0.get(&id).copied().unwrap_or(0.0)
    }

    /// Multiplier from a percentage.
    fn percent(&self, id: i64) -> f64 {
        1.0 + self.get(id) / 100.0
    }

    /// Multiplier from a percentage per skill level.
    fn per_level(&self, id: i64, level: i64) -> f64 {
        1.0 + self.get(id) / 100.0 * level as f64
    }

    fn bonuses(&self, bonuses: Bonuses, skills: &Skills) -> f64 {
        bonuses.iter().map(|&(id, skill)| self.per_level(id, skills.level(skill))).product()
    }
}

struct Ore {
    id: i64,
    name: String,
    volume: f64,
    batch: i64,
    belt: String,
}

impl Db {
    fn attributes(&self, type_id: i64) -> Result<Attributes> {
        let rows = self.rows("SELECT attributeID, value FROM TYPE_ATTRIBUTES WHERE typeID = ?", [type_id], |r| {
            Ok((r.get(0)?, r.get::<_, Option<f64>>(1)?.unwrap_or(0.0)))
        })?;
        Ok(Attributes(rows.into_iter().collect()))
    }

    /// Skills needed to use an item.
    pub fn required_skills(&self, type_id: i64) -> Result<RequiredSkills> {
        let a = self.attributes(type_id)?;
        let mut skills = RequiredSkills::default();
        for (id, level) in attr::REQUIRED {
            let type_id = a.get(id) as i64;
            if type_id != 0 {
                let name = self.type_name(type_id)?.unwrap_or_default();
                skills.insert(RequiredSkill { type_id, name, level: a.get(level) as i64 });
            }
        }
        Ok(skills)
    }

    fn choice(&self, skills: &Skills, Named { id, name }: Named) -> Result<Choice> {
        Ok(Choice { id, usable: skills.meets(&self.required_skills(id)?), name })
    }

    fn choices(&self, skills: &Skills, items: Vec<Named>) -> Result<Vec<Choice>> {
        items.into_iter().map(|item| self.choice(skills, item)).collect()
    }

    fn names(&self, ids: &[i64]) -> Result<Vec<Named>> {
        ids.iter().map(|&id| Ok(Named { id, name: self.type_name(id)?.unwrap_or_default() })).collect()
    }

    /// Published items of a group that have an attribute, by name.
    fn items_with(&self, group: i64, attribute: i64) -> Result<Vec<Named>> {
        self.rows(
            "SELECT T.typeID, T.typeName FROM INVENTORY_TYPES T JOIN TYPE_ATTRIBUTES A ON A.typeID = T.typeID AND A.attributeID = ?2 \
             WHERE T.groupID = ?1 AND T.published <> 0 AND COALESCE(T.metaGroupID, 1) <> ?3 ORDER BY T.typeName",
            [group, attribute, ABYSSAL],
            |r| Ok(Named { id: r.get(0)?, name: r.get(1)? }),
        )
    }

    fn group_of(&self, type_id: i64) -> Result<i64> {
        Ok(self.row("SELECT groupID FROM INVENTORY_TYPES WHERE typeID = ?", [type_id], |r| r.get(0))?.unwrap_or(0))
    }

    /// Ships that can harvest something.
    pub fn mining_ships(&self, harvest: Harvest, skills: &Skills) -> Result<Vec<Choice>> {
        let mut ships = Vec::new();
        for ship in self.choices(skills, self.names(&SHIPS)?)? {
            if !self.miners(harvest, ship.id)?.is_empty() || !self.mining_drones(harvest, ship.id, skills)?.is_empty() {
                ships.push(ship);
            }
        }
        if !self.miners(harvest, OTHER_SHIP)?.is_empty() {
            ships.push(Choice { id: OTHER_SHIP, name: "Other ship".into(), usable: true });
        }
        Ok(ships)
    }

    /// Mining modules a ship can use.
    fn miners(&self, harvest: Harvest, ship: i64) -> Result<Vec<Named>> {
        let group = self.group_of(ship)?;
        let barge = BARGE_GROUPS.contains(&group);
        if !barge && ship != OTHER_SHIP && self.attributes(ship)?.get(attr::TURRETS) == 0.0 {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for module_group in [MINING_LASER, STRIP_MINER, CRYSTAL_MINER, GAS_SCOOP, GAS_HARVESTER] {
            for module in self.items_with(module_group, attr::AMOUNT)? {
                let a = self.attributes(module.id)?;
                let only: Vec<i64> =
                    attr::FITS_GROUP.iter().chain(&attr::FITS_TYPE).map(|&id| a.get(id) as i64).filter(|&n| n != 0).collect();
                // Barges have no turrets, so take only what is made for them.
                let fits = if only.is_empty() { !barge } else { only.contains(&group) || only.contains(&ship) };
                if fits && a.get(attr::REQUIRED[0].0) as i64 == harvest.skill() {
                    found.push(module);
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    pub fn mining_modules(&self, harvest: Harvest, ship: i64, skills: &Skills) -> Result<Vec<Choice>> {
        self.choices(skills, self.miners(harvest, ship)?)
    }

    pub fn mining_upgrades(&self, harvest: Harvest, skills: &Skills) -> Result<Vec<Choice>> {
        let bonus = match harvest {
            Harvest::Ore => attr::AMOUNT_BONUS,
            Harvest::Ice => attr::ICE_CYCLE_BONUS,
            Harvest::Gas => return Ok(Vec::new()),
        };
        self.choices(skills, self.items_with(UPGRADE_GROUP, bonus)?)
    }

    pub fn mining_implants(&self, harvest: Harvest, skills: &Skills) -> Result<Vec<Choice>> {
        self.choices(skills, self.names(&harvest.implants())?)
    }

    /// Drones that harvest something, of which the ship can use at least one.
    pub fn mining_drones(&self, harvest: Harvest, ship: i64, skills: &Skills) -> Result<Vec<Choice>> {
        let operation = match harvest {
            Harvest::Ore => skill::MINING_DRONE_OPERATION,
            Harvest::Ice => skill::ICE_DRONE_OPERATION,
            Harvest::Gas => return Ok(Vec::new()),
        };
        let mut found = Vec::new();
        // Old drones without waste figures can no longer be bought.
        for drone in self.items_with(DRONE_GROUP, attr::WASTE_CHANCE)? {
            if self.attributes(drone.id)?.get(attr::REQUIRED[0].0) as i64 == operation && self.max_drones(ship, drone.id)? > 0 {
                found.push(drone);
            }
        }
        self.choices(skills, found)
    }

    /// How many of a drone a ship can control and carry.
    pub fn max_drones(&self, ship: i64, drone: i64) -> Result<i64> {
        if ship == OTHER_SHIP {
            return Ok(MAX_DRONES);
        }
        let (s, d) = (self.attributes(ship)?, self.attributes(drone)?);
        let volume: Option<f64> = self.row("SELECT volume FROM INVENTORY_TYPES WHERE typeID = ?", [drone], |r| r.get(0))?;
        let by_bandwidth = s.get(attr::BANDWIDTH) / d.get(attr::BANDWIDTH_USED).max(1.0);
        let by_bay = s.get(attr::DRONE_BAY) / volume.unwrap_or(0.0).max(1.0);
        Ok(MAX_DRONES.min(by_bandwidth as i64).min(by_bay as i64))
    }

    /// (miners, upgrades, rigs) a ship has room for.
    pub fn mining_slots(&self, harvest: Harvest, ship: i64, skills: &Skills) -> Result<(i64, i64, usize)> {
        let a = self.attributes(ship)?;
        let (mut lasers, upgrades, rigs) = if ship == OTHER_SHIP {
            (8, 8, 3)
        } else if BARGE_GROUPS.contains(&self.group_of(ship)?) {
            (a.get(attr::HI_SLOTS) as i64, a.get(attr::LOW_SLOTS) as i64, a.get(attr::RIG_SLOTS) as usize)
        } else {
            (a.get(attr::TURRETS) as i64, a.get(attr::LOW_SLOTS) as i64, a.get(attr::RIG_SLOTS) as usize)
        };
        if harvest == Harvest::Gas && !BARGE_GROUPS.contains(&self.group_of(ship)?) {
            // Each level allows one more scoop.
            lasers = lasers.min(skills.level(skill::GAS_CLOUD_HARVESTING).max(1));
        }
        Ok((lasers, upgrades, rigs.min(3)))
    }

    /// Rigs that do something on a ship. Rigs come in the ship's size.
    pub fn mining_rigs(&self, harvest: Harvest, ship: i64) -> Result<Vec<Rig>> {
        let medium = self.attributes(ship)?.get(attribute::RIG_SIZE) == 2.0;
        let lasers = !self.miners(harvest, ship)?.is_empty();
        Ok(match harvest {
            Harvest::Gas => vec![Rig::Empty],
            Harvest::Ore if medium && lasers => vec![Rig::Empty, Rig::Drone1, Rig::Drone2, Rig::Mercoxit],
            Harvest::Ice if medium && lasers => vec![Rig::Empty, Rig::Drone1, Rig::Drone2, Rig::Ice],
            _ => vec![Rig::Empty, Rig::Drone1, Rig::Drone2],
        })
    }

    /// Whether a module can be loaded with mining crystals.
    pub fn takes_crystals(&self, module: i64) -> Result<bool> {
        Ok(self.attributes(module)?.get(attr::CHARGE_GROUPS[0]) != 0.0)
    }

    fn ores(&self, options: &Options) -> Result<Vec<Ore>> {
        let rows = self.rows(
            "SELECT O.ORE_ID, O.ORE_NAME, O.ORE_VOLUME, O.UNITS_TO_REFINE, O.BELT_TYPE, O.HIGH_YIELD_ORE, L.SYSTEM_SECURITY, L.SPACE \
             FROM ORES O JOIN ORE_LOCATIONS L ON L.ORE_ID = O.ORE_ID WHERE O.COMPRESSED = 0",
            [],
            |r| {
                let ore = Ore { id: r.get(0)?, name: r.get(1)?, volume: r.get(2)?, batch: r.get(3)?, belt: r.get(4)? };
                Ok((ore, r.get::<_, i64>(5)?, r.get::<_, String>(6)?, r.get::<_, String>(7)?))
            },
        )?;
        let mut ores = BTreeMap::new();
        for (ore, richness, security, space) in rows {
            let harvest = match ore.belt.as_str() {
                "Ice" => Harvest::Ice,
                "Gas" => Harvest::Gas,
                _ => Harvest::Ore,
            };
            // Wormholes have a class in place of a security level.
            let place = match security.strip_prefix('C').and_then(|class| class.parse().ok()) {
                Some(class) => options.spaces.contains(&Space::Wormhole) && options.classes.contains(&class),
                None => {
                    options.security.iter().any(|s| s.label().eq_ignore_ascii_case(&security))
                        && options.spaces.iter().any(|s| s.label() == space)
                }
            };
            if place && harvest == options.harvest && (richness <= 0 || options.rich) && (ore.belt != "A0 Ore" || options.a0) {
                ores.insert(ore.id, ore);
            }
        }
        Ok(ores.into_values().collect())
    }

    fn compressed(&self, ore: &str) -> Result<Option<i64>> {
        // An exact match, since only that uses the index.
        self.row("SELECT typeID FROM INVENTORY_TYPES WHERE typeName = 'Compressed ' || ? AND published <> 0", [ore], |r| r.get(0))
    }

    /// The crystal of a kind made for an ore, if the module takes it.
    fn crystal(&self, kind: Crystal, ore_skill: i64, module: &Attributes) -> Result<Option<i64>> {
        self.row(
            "SELECT T.typeID FROM INVENTORY_TYPES T JOIN TYPE_ATTRIBUTES A ON A.typeID = T.typeID AND A.attributeID = 182 \
             WHERE T.groupID IN (?1, ?2) AND A.value = ?3 AND T.published <> 0 AND T.typeName LIKE '% ' || ?4",
            rusqlite::params![
                module.get(attr::CHARGE_GROUPS[0]) as i64,
                module.get(attr::CHARGE_GROUPS[1]) as i64,
                ore_skill,
                kind.label()
            ],
            |r| r.get(0),
        )
    }

    /// Bonus of a ship's drone rigs, whose size follows the ship's.
    fn drone_rigs(&self, ship: &Attributes, rigs: &[Rig], bonus: i64) -> Result<f64> {
        let mut total = 1.0;
        for rig in &rigs[..rigs.len().min(ship.get(attr::RIG_SLOTS) as usize)] {
            let tech = match rig {
                Rig::Drone1 => 1,
                Rig::Drone2 => 2,
                _ => continue,
            };
            let value: Option<f64> = self.row(
                "SELECT B.value FROM INVENTORY_TYPES T JOIN TYPE_ATTRIBUTES S ON S.typeID = T.typeID AND S.attributeID = ? \
                 JOIN TYPE_ATTRIBUTES B ON B.typeID = T.typeID AND B.attributeID = ? \
                 WHERE T.groupID = ? AND T.metaGroupID = ? AND S.value = ?",
                [attribute::RIG_SIZE, bonus, DRONE_RIG_GROUP, tech, ship.get(attribute::RIG_SIZE) as i64],
                |r| r.get(0),
            )?;
            total *= 1.0 + value.unwrap_or(0.0) / 100.0;
        }
        Ok(total)
    }

    /// m³ an hour from drones.
    fn drone_yield(&self, fit: &DroneFit) -> Result<f64> {
        let Some(id) = fit.drone else { return Ok(0.0) };
        let (ship, drone) = (self.attributes(fit.ship)?, self.attributes(id)?);
        let count = fit.count.min(self.max_drones(fit.ship, id)?).min(fit.skills.level(skill::DRONES).max(1));
        let skill = |id: i64, bonus: i64| -> Result<f64> { Ok(self.attributes(id)?.per_level(bonus, fit.skills.level(id))) };
        // Specialization helps only the drones that need it.
        let specialized = |id: i64| attr::REQUIRED.iter().any(|&(a, _)| drone.get(a) as i64 == id);
        let core = |id: i64| fit.core.as_ref().map_or(1.0, |c| c.percent(id));

        let mut amount = drone.get(attr::AMOUNT);
        let mut cycle = drone.get(attr::DURATION) / 1000.0;
        match fit.harvest {
            Harvest::Ore => {
                amount *= skill(skill::DRONE_INTERFACING, attr::AMOUNT_BONUS)?
                    * skill(skill::MINING_DRONE_OPERATION, attr::AMOUNT_BONUS)?
                    * ship.bonuses(DRONE_ORE_YIELD, fit.skills)
                    * self.drone_rigs(&ship, fit.rigs, attr::AMOUNT_BONUS)?
                    * core(attr::CORE_DRONE_ORE);
                if specialized(skill::MINING_DRONE_SPECIALIZATION) {
                    amount *= skill(skill::MINING_DRONE_SPECIALIZATION, attr::AMOUNT_BONUS)?;
                }
            }
            Harvest::Ice => {
                cycle *= skill(skill::ICE_DRONE_OPERATION, attr::DRONE_CYCLE_BONUS)?
                    * ship.bonuses(DRONE_ICE_DURATION, fit.skills)
                    * self.drone_rigs(&ship, fit.rigs, attr::DRONE_CYCLE_BONUS)?
                    * core(attr::CORE_DRONE_ICE);
                if specialized(skill::ICE_DRONE_SPECIALIZATION) {
                    cycle *= skill(skill::ICE_DRONE_SPECIALIZATION, attr::DRONE_CYCLE_BONUS)?;
                }
            }
            Harvest::Gas => return Ok(0.0),
        }
        Ok(count as f64 * amount * 3600.0 / cycle)
    }

    /// m³ a ship carries home: its mining hold and fleet hangar.
    fn mining_hold(&self, ship: i64, skills: &Skills) -> Result<f64> {
        let a = self.attributes(ship)?;
        Ok(a.get(attr::MINING_HOLD) * a.bonuses(HOLD, skills) + a.get(attr::FLEET_HANGAR))
    }
}

struct DroneFit<'a> {
    harvest: Harvest,
    ship: i64,
    drone: Option<i64>,
    count: i64,
    rigs: &'a [Rig],
    skills: &'a Skills,
    core: Option<Attributes>,
}

/// What a booster gives the fleet.
struct Boost {
    /// Added to 1 to give the multiplier.
    cycle: f64,
    range: f64,
    /// m³ an hour from its own drones.
    drones: f64,
    /// ISK an hour.
    fuel: f64,
}

impl Booster {
    fn boost(&self, db: &Db, harvest: Harvest) -> Result<Boost> {
        let skills = self.skills();
        let ship = db.attributes(self.ship)?;
        let core = self.core().map(|id| db.attributes(id)).transpose()?;
        let director = db.attributes(skill::MINING_DIRECTOR)?.per_level(attr::DIRECTOR_BONUS, skills.level(skill::MINING_DIRECTOR));
        let mindlink = if self.mindlink { db.attributes(MINDLINK)?.percent(attr::MINDLINK_BONUS) } else { 1.0 };
        let shared = director * mindlink * ship.bonuses(BURST_BONUS, &skills) * core.as_ref().map_or(1.0, |c| c.percent(attr::CORE_BURST));
        let burst = |module: Module, charge: i64| -> Result<f64> {
            let Some(id) = module.pick(BURST) else { return Ok(0.0) };
            Ok(db.attributes(charge)?.get(attr::CHARGE_BONUS) / 100.0 * db.attributes(id)?.get(attr::BURST_STRENGTH) * shared)
        };
        let fuel = match &core {
            Some(core) => {
                let trained = core.get(attr::REQUIRED[0].0) as i64;
                let saved = db.attributes(trained)?.get(attr::FUEL_SAVED) * skills.level(trained) as f64;
                let per_cycle = (core.get(attr::FUEL) - saved).max(0.0) * ship.bonuses(CORE_FUEL, &skills);
                per_cycle * 3_600_000.0 / core.get(attr::DURATION) * db.price(HEAVY_WATER)?
            }
            None => 0.0,
        };
        Ok(Boost {
            cycle: burst(self.cycle, CYCLE_CHARGE)?,
            range: burst(self.range, RANGE_CHARGE)?,
            fuel,
            drones: db.drone_yield(&DroneFit {
                harvest,
                ship: self.ship,
                drone: self.drone,
                count: self.drones,
                rigs: &self.rigs,
                skills: &skills,
                core,
            })?,
        })
    }
}

/// The value of one unit after taxes and fees, and the refining rate.
struct Value {
    sale: Sale,
    each: f64,
    rate: Option<f64>,
}

impl Options {
    pub fn setup(&self) -> &Setup {
        match self.harvest {
            Harvest::Ore => &self.ore,
            Harvest::Ice => &self.ice,
            Harvest::Gas => &self.gas,
        }
    }

    pub fn setup_mut(&mut self) -> &mut Setup {
        match self.harvest {
            Harvest::Ore => &mut self.ore,
            Harvest::Ice => &mut self.ice,
            Harvest::Gas => &mut self.gas,
        }
    }

    /// Replaces anything the chosen ship cannot use, picking the best T1 or T2
    /// miner that the skills allow.
    pub fn fit(&mut self, db: &Db, skills: &Skills) -> Result<()> {
        let harvest = self.harvest;
        if harvest == Harvest::Gas && self.sales.iter().all(|&s| s == Sale::Refined) {
            // Gas cannot be refined, so it would have no way to be sold.
            self.sales.insert(Sale::Raw);
        }
        let setup = self.setup_mut();
        let modules = db.mining_modules(harvest, setup.ship, skills)?;
        if !modules.iter().any(|m| m.id == setup.laser) {
            let mut best = (0, f64::NEG_INFINITY);
            for module in &modules {
                let a = db.attributes(module.id)?;
                let tech: Option<i64> =
                    db.row("SELECT COALESCE(metaGroupID, 1) FROM INVENTORY_TYPES WHERE typeID = ?", [module.id], |r| r.get(0))?;
                if matches!(tech, Some(1 | 2)) && !module.name.starts_with("Civilian") {
                    let rate = a.get(attr::AMOUNT) / a.get(attr::DURATION).max(1.0);
                    // With no usable miner, offer the one that needs least training.
                    let levels: i64 = db.required_skills(module.id)?.iter().map(|s| s.level).sum();
                    let score = if module.usable { rate } else { -rate - levels as f64 };
                    if score > best.1 {
                        best = (module.id, score);
                    }
                }
            }
            setup.laser = best.0;
        }
        let (lasers, upgrades, rig_slots) = db.mining_slots(harvest, setup.ship, skills)?;
        setup.lasers = if modules.is_empty() { 0 } else { setup.lasers.clamp(1, lasers.max(1)) };
        setup.upgrades = setup.upgrades.clamp(0, upgrades);
        let known = |list: Vec<Choice>, id: Option<i64>| id.filter(|id| list.iter().any(|c| c.id == *id));
        setup.upgrade = known(db.mining_upgrades(harvest, skills)?, setup.upgrade);
        setup.implant = known(db.mining_implants(harvest, skills)?, setup.implant);
        setup.drone = known(db.mining_drones(harvest, setup.ship, skills)?, setup.drone);
        if let Some(drone) = setup.drone {
            setup.drones = setup.drones.clamp(1, db.max_drones(setup.ship, drone)?.max(1));
        }
        let rigs = db.mining_rigs(harvest, setup.ship)?;
        for (slot, rig) in setup.rigs.iter_mut().enumerate() {
            if slot >= rig_slots || !rigs.contains(rig) {
                *rig = Rig::Empty;
            }
        }
        let ship = self.booster.ship;
        self.booster.drone = known(db.mining_drones(harvest, ship, skills)?, self.booster.drone);
        if let Some(drone) = self.booster.drone {
            self.booster.drones = self.booster.drones.clamp(1, db.max_drones(ship, drone)?.max(1));
        }
        Ok(())
    }

    /// Works out every ore that matches. Call `fit` first after a change.
    pub fn calculate(&self, db: &Db, planner: &Planner) -> Result<Mining> {
        let (setup, skills) = (self.setup(), &planner.skills);
        let ship = db.attributes(setup.ship)?;
        let laser = db.attributes(setup.laser)?;
        let boost = match self.boosted {
            true => self.booster.boost(db, self.harvest)?,
            false => Boost { cycle: 0.0, range: 0.0, drones: 0.0, fuel: 0.0 },
        };
        // m³ and seconds per cycle for one ship, before crystals.
        let amount = laser.get(attr::AMOUNT) * setup.lasers as f64 * self.yield_bonus(db, &ship, skills)?;
        let cycle = laser.get(attr::DURATION) / 1000.0 * (1.0 + boost.cycle) * self.duration_bonus(db, &ship, skills)?;
        let mines = amount > 0.0 && cycle > 0.0;
        let drones = db.drone_yield(&DroneFit {
            harvest: self.harvest,
            ship: setup.ship,
            drone: setup.drone,
            count: setup.drones,
            rigs: &setup.rigs,
            skills,
            core: None,
        })?;
        let range = laser.get(attr::MAX_RANGE)
            * (1.0 + boost.range)
            * match self.harvest {
                Harvest::Ore => ship.bonuses(ORE_RANGE, skills),
                Harvest::Ice => ship.bonuses(ICE_RANGE, skills),
                Harvest::Gas => 1.0,
            };
        let mut mining = Mining {
            rows: Vec::new(),
            cycle: if mines { setup.cycle.unwrap_or(cycle) } else { 0.0 },
            range: if mines { range } else { 0.0 },
            hold: match self.hold {
                Some(hold) => hold,
                None => db.mining_hold(setup.ship, skills)?,
            },
            laser_yield: if mines { amount / setup.cycle.unwrap_or(cycle) * 3600.0 } else { 0.0 },
            drone_yield: drones,
            booster_yield: boost.drones,
            fuel_cost: boost.fuel,
            missing: self.missing_skills(db, skills)?,
        };
        if mining.laser_yield + mining.drone_yield + mining.booster_yield <= 0.0 {
            return Ok(mining);
        }

        let deep_core = attr::REQUIRED.iter().any(|&(id, _)| laser.get(id) as i64 == skill::DEEP_CORE_MINING);
        let crystals: Vec<_> = if self.crystals.is_empty() || laser.get(attr::CHARGE_GROUPS[0]) == 0.0 {
            vec![None]
        } else {
            self.crystals.iter().copied().map(Some).collect()
        };
        // By kind and ore skill: many ores share a crystal.
        let mut known: HashMap<_, Option<(Attributes, bool)>> = HashMap::new();
        let mut plant = None;
        for ore in db.ores(self)? {
            let ore_skill = db.attribute(ore.id, attribute::REPROCESSING_SKILL_TYPE)?.unwrap_or(0.0) as i64;
            let mercoxit = ore_skill == skill::MERCOXIT_PROCESSING;
            if mercoxit && !deep_core {
                continue;
            }
            let values = self.values(db, planner, &ore, &mut plant)?;
            let mut done = BTreeSet::new();
            for &wanted in &crystals {
                let found = match wanted {
                    Some(kind) => {
                        let crystal = match known.entry((kind, ore_skill)) {
                            Entry::Occupied(entry) => entry.into_mut(),
                            Entry::Vacant(entry) => entry.insert(match db.crystal(kind, ore_skill, &laser)? {
                                Some(id) => Some((db.attributes(id)?, skills.meets(&db.required_skills(id)?))),
                                None => None,
                            }),
                        };
                        crystal.as_ref().map(|crystal| (kind, crystal))
                    }
                    None => None,
                };
                // Without a matching crystal every choice gives the same row.
                if !done.insert(found.map(|(kind, _)| kind)) {
                    continue;
                }
                let mut multiplier = 1.0;
                let mut this_cycle = cycle;
                let (mut waste_chance, mut waste_volume) = (laser.get(attr::WASTE_CHANCE), laser.get(attr::WASTE_VOLUME));
                let mut usable = true;
                if let Some((_, (crystal, skilled))) = found {
                    multiplier = crystal.get(attr::CRYSTAL_YIELD);
                    if mercoxit && setup.rigs.contains(&Rig::Mercoxit) {
                        multiplier += db.attributes(MERCOXIT_RIG)?.get(attr::AMOUNT_BONUS) / 100.0;
                    }
                    this_cycle *= crystal.0.get(&attr::CRYSTAL_DURATION).copied().unwrap_or(1.0);
                    waste_chance += crystal.get(attr::CRYSTAL_WASTE_CHANCE);
                    waste_volume += crystal.get(attr::CRYSTAL_WASTE_VOLUME);
                    usable = *skilled;
                }
                let this_cycle = setup.cycle.unwrap_or(this_cycle);
                let lasers = if mines { amount * multiplier / this_cycle * 3600.0 } else { 0.0 };
                // Neither lasers nor drones work while the ship is away.
                let mining_time = self.time_mining(lasers + drones, mining.hold, ore.volume);
                let fleet_drones = drones * mining_time * self.miners as f64 + boost.drones;
                let units = (lasers * mining_time * self.miners as f64 + fleet_drones) / ore.volume;
                mining.rows.extend(values.iter().map(|value| Row {
                    ore_id: ore.id,
                    name: ore.name.clone(),
                    note: note(&ore.belt),
                    sale: value.sale,
                    crystal: found.map(|(kind, _)| kind),
                    usable,
                    unit_value: value.each,
                    refine_rate: value.rate,
                    cycle: if mines { this_cycle } else { 0.0 },
                    waste_chance: waste_chance.min(100.0) / 100.0,
                    waste_volume,
                    units_per_hour: units,
                    drone_units_per_hour: fleet_drones / ore.volume,
                    isk_per_hour: units * value.each - boost.fuel,
                }));
            }
        }
        mining.rows.sort_by(|a, b| b.isk_per_hour.total_cmp(&a.isk_per_hour));
        Ok(mining)
    }

    /// Share of the time spent mining and not hauling.
    fn time_mining(&self, rate: f64, hold: f64, volume: f64) -> f64 {
        if self.hauled {
            return 1.0;
        }
        // Only whole units fit.
        let load = (hold / volume).floor() * volume;
        if load <= 0.0 || rate <= 0.0 {
            return 0.0;
        }
        let filling = load / rate * 3600.0;
        filling / (filling + self.round_trip.max(0) as f64)
    }

    fn values(&self, db: &Db, planner: &Planner, ore: &Ore, plant: &mut Option<crate::facility::Facility>) -> Result<Vec<Value>> {
        // Enough that rounding and minimum fees do not matter.
        let units = ore.batch.max(1) * 10_000;
        let sell = |price: f64| net_sale(price * units as f64, self.tax, self.fee, &planner.skills, &planner.settings) / units as f64;
        let mut values = Vec::new();
        for &sale in &self.sales {
            let (each, rate) = match sale {
                // Gas is used as it is.
                Sale::Refined if self.harvest == Harvest::Gas => continue,
                Sale::Refined => {
                    if plant.is_none() {
                        *plant = Some(planner.facility(db, Purpose::Reprocessing)?);
                    }
                    let Some(plant) = plant else { continue };
                    let result = reprocess(db, plant, &planner.skills, &planner.settings, ore.id, units, self.tax, self.fee)?;
                    (result.net_value / units as f64, Some(result.rate))
                }
                Sale::Compressed => match db.compressed(&ore.name)? {
                    Some(id) => (sell(db.price(id)?), None),
                    None => continue,
                },
                Sale::Raw => (sell(db.price(ore.id)?), None),
            };
            values.push(Value { sale, each, rate });
        }
        Ok(values)
    }

    fn yield_bonus(&self, db: &Db, ship: &Attributes, skills: &Skills) -> Result<f64> {
        let setup = self.setup();
        Ok(match self.harvest {
            Harvest::Ore => {
                let mut bonus = ship.bonuses(ORE_YIELD, skills) * ship.percent(attr::ROLE_ORE_YIELD_DESTROYER);
                // The Prospect has both of these, for the same bonus.
                bonus *= match ship.get(attr::ROLE_ORE_YIELD) {
                    0.0 => ship.0.get(&attr::AMOUNT_MULTIPLIER).copied().unwrap_or(1.0),
                    _ => ship.percent(attr::ROLE_ORE_YIELD),
                };
                for id in [skill::MINING, skill::ASTROGEOLOGY] {
                    bonus *= db.attributes(id)?.per_level(attr::AMOUNT_BONUS, skills.level(id));
                }
                for implant in setup.implant.into_iter().chain(setup.michi.then_some(MICHI)) {
                    bonus *= db.attributes(implant)?.percent(attr::AMOUNT_BONUS);
                }
                if let Some(upgrade) = setup.upgrade {
                    bonus *= db.attributes(upgrade)?.percent(attr::AMOUNT_BONUS).powi(setup.upgrades as i32);
                }
                bonus
            }
            Harvest::Ice => 1.0,
            Harvest::Gas => ship.percent(attr::ROLE_GAS_YIELD),
        })
    }

    fn duration_bonus(&self, db: &Db, ship: &Attributes, skills: &Skills) -> Result<f64> {
        let setup = self.setup();
        Ok(match self.harvest {
            Harvest::Ore => {
                let edencom = if self.edencom { EDENCOM_CYCLE } else { 1.0 };
                ship.bonuses(ORE_DURATION, skills) * ship.percent(attr::ROLE_ORE_DURATION) * edencom
            }
            Harvest::Ice => {
                let trained = db.attributes(skill::ICE_HARVESTING)?;
                let mut bonus = ship.bonuses(ICE_DURATION, skills)
                    * ship.percent(attr::ROLE_ICE_DURATION)
                    * trained.per_level(attr::ICE_CYCLE_BONUS, skills.level(skill::ICE_HARVESTING));
                if let Some(implant) = setup.implant {
                    bonus *= db.attributes(implant)?.percent(attr::ICE_CYCLE_BONUS);
                }
                if let Some(upgrade) = setup.upgrade {
                    bonus *= db.attributes(upgrade)?.percent(attr::ICE_CYCLE_BONUS).powi(setup.upgrades as i32);
                }
                if setup.rigs.contains(&Rig::Ice) {
                    bonus *= db.attributes(ICE_RIG)?.percent(attr::ICE_CYCLE_BONUS);
                }
                bonus
            }
            Harvest::Gas => {
                let mut bonus = ship.bonuses(GAS_DURATION, skills);
                for role in attr::ROLE_GAS_DURATION {
                    bonus *= ship.percent(role);
                }
                if let Some(implant) = setup.implant {
                    bonus *= db.attributes(implant)?.percent(attr::IMPLANT_DURATION);
                }
                bonus
            }
        })
    }

    fn missing_skills(&self, db: &Db, skills: &Skills) -> Result<Vec<String>> {
        let setup = self.setup();
        let laser = (setup.lasers > 0).then_some(setup.laser);
        let upgrade = setup.upgrade.filter(|_| setup.upgrades > 0);
        let michi = (setup.michi && self.harvest == Harvest::Ore).then_some(MICHI);
        let mut needed = RequiredSkills::default();
        for id in [Some(setup.ship), laser, upgrade, setup.drone, setup.implant, michi].into_iter().flatten() {
            needed.extend(&db.required_skills(id)?);
        }
        Ok(needed.iter().filter(|s| skills.level(s.type_id) < s.level).map(|s| format!("{} {}", s.name, s.level)).collect())
    }
}

fn note(belt: &str) -> &'static str {
    match belt {
        "Ubiquitous Moon Asteroids" => "R4",
        "Common Moon Asteroids" => "R8",
        "Uncommon Moon Asteroids" => "R16",
        "Rare Moon Asteroids" => "R32",
        "Exceptional Moon Asteroids" => "R64",
        "A0 Ore" => "A0 star",
        _ => "",
    }
}
