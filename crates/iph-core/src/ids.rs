//! Type, group and attribute IDs from the EVE static data.

pub mod group {
    pub const TITAN: i64 = 30;
    pub const DREADNOUGHT: i64 = 485;
    pub const CARRIER: i64 = 547;
    pub const SUPERCARRIER: i64 = 659;
    pub const CAPITAL_INDUSTRIAL_SHIP: i64 = 883;
    pub const FORCE_AUXILIARY: i64 = 1538;
    pub const STRATEGIC_CRUISER: i64 = 963;
    pub const TACTICAL_DESTROYER: i64 = 1305;

    pub const REACTION_INTERMEDIATE: i64 = 428;
    pub const REACTION_COMPOSITE: i64 = 429;
    pub const REACTION_POLYMER: i64 = 974;
    pub const REACTION_BIOCHEMICAL: i64 = 712;
    pub const REACTION_MOLECULAR_FORGED: i64 = 4096;

    pub const CAPITAL_COMPONENT: i64 = 873;
    pub const ADV_CAPITAL_COMPONENT: i64 = 913;
    /// Not in the static data; the original program assigns it by hand.
    pub const PROTECTIVE_COMPONENT: i64 = -3;

    pub const MINERAL: i64 = 18;
    pub const RAM: i64 = 332;
    pub const FUEL_BLOCK: i64 = 1136;
    pub const DECRYPTOR: i64 = 1304;

    pub const ICE: i64 = 465;
    pub const ARKONOR: i64 = 450;
    pub const COMMON_MOON_ASTEROIDS: i64 = 1920;

    /// Blueprint groups holding reaction formulas.
    pub const REACTION_BLUEPRINTS: [i64; 4] = [1888, 1889, 1890, 4097];

    pub fn is_reaction(item_group: i64) -> bool {
        matches!(
            item_group,
            REACTION_INTERMEDIATE | REACTION_COMPOSITE | REACTION_POLYMER | REACTION_BIOCHEMICAL | REACTION_MOLECULAR_FORGED
        )
    }

    pub fn is_capital_component(item_group: i64) -> bool {
        matches!(item_group, CAPITAL_COMPONENT | ADV_CAPITAL_COMPONENT)
    }
}

pub mod category {
    pub const SHIP: i64 = 6;
    pub const MODULE: i64 = 7;
    pub const CHARGE: i64 = 8;
    pub const BLUEPRINT: i64 = 9;
    pub const SKILL: i64 = 16;
    pub const COMPONENT: i64 = 17;
    pub const DRONE: i64 = 18;
    pub const IMPLANT: i64 = 20;
    pub const ASTEROID: i64 = 25;
    pub const SUBSYSTEM: i64 = 32;

    /// Categories whose T1 items are the base of a T2 build.
    pub fn is_t1_base_for_t2(category: i64) -> bool {
        matches!(category, SHIP | MODULE | CHARGE | DRONE)
    }
}

pub mod skill {
    pub const INDUSTRY: i64 = 3380;
    pub const REPROCESSING: i64 = 3385;
    pub const ADVANCED_INDUSTRY: i64 = 3388;
    pub const REPROCESSING_EFFICIENCY: i64 = 3389;
    pub const SCIENCE: i64 = 3402;
    pub const CONNECTIONS: i64 = 3359;
    pub const NEGOTIATION: i64 = 3356;
    pub const DIPLOMACY: i64 = 3357;
    pub const RESEARCH_PROJECT_MANAGEMENT: i64 = 12179;
    pub const BROKER_RELATIONS: i64 = 3446;
    pub const SCRAPMETAL_PROCESSING: i64 = 12196;
    pub const ACCOUNTING: i64 = 16622;
    pub const ADV_INDUSTRIAL_SHIP_CONSTRUCTION: i64 = 3396;
    pub const ADV_CAPITAL_SHIP_CONSTRUCTION: i64 = 77725;
    pub const MUTAGENIC_STABILIZATION: i64 = 81896;

    pub const MINING: i64 = 3386;
    pub const ASTROGEOLOGY: i64 = 3410;
    pub const DEEP_CORE_MINING: i64 = 11395;
    pub const ICE_HARVESTING: i64 = 16281;
    pub const GAS_CLOUD_HARVESTING: i64 = 25544;
    pub const MERCOXIT_PROCESSING: i64 = 12189;
    pub const MINING_FRIGATE: i64 = 32918;
    pub const EXPEDITION_FRIGATES: i64 = 33856;
    pub const MINING_DESTROYER: i64 = 89241;
    pub const EXPEDITION_COMMAND_SHIPS: i64 = 89609;
    pub const MINING_BARGE: i64 = 17940;
    pub const EXHUMERS: i64 = 22551;
    pub const INDUSTRIAL_COMMAND_SHIPS: i64 = 29637;
    pub const CAPITAL_INDUSTRIAL_SHIPS: i64 = 28374;
    pub const MINING_DIRECTOR: i64 = 22552;
    pub const INDUSTRIAL_RECONFIGURATION: i64 = 58956;
    pub const CAPITAL_INDUSTRIAL_RECONFIGURATION: i64 = 28585;
    pub const DRONES: i64 = 3436;
    pub const DRONE_INTERFACING: i64 = 3442;
    pub const MINING_DRONE_OPERATION: i64 = 3438;
    pub const MINING_DRONE_SPECIALIZATION: i64 = 22541;
    pub const ICE_DRONE_OPERATION: i64 = 43702;
    pub const ICE_DRONE_SPECIALIZATION: i64 = 43703;

    /// Science and construction skills that cut T2/T3 job time by 1% per level.
    pub const ADV_MANUFACTURING: [i64; 21] = [
        3398, 3397, 3395, 11444, 11454, 11448, 11453, 11450, 11446, 11433, 11443, 11447, 11452, 11445, 11529, 11451, 11441, 11455, 11449,
        81050, 3400,
    ];
}

pub mod attribute {
    pub const REFINING_YIELD_MULTIPLIER: i64 = 717;
    pub const REPROCESSING_SKILL_TYPE: i64 = 790;
    pub const RIG_SIZE: i64 = 1547;
    pub const HI_SEC_MODIFIER: i64 = 2355;
    pub const LOW_SEC_MODIFIER: i64 = 2356;
    pub const NULL_SEC_MODIFIER: i64 = 2357;
    pub const RIG_TIME_BONUS: i64 = 2593;
    pub const RIG_MATERIAL_BONUS: i64 = 2594;
    pub const RIG_COST_BONUS: i64 = 2595;
    pub const THUKKER_RIG_MATERIAL_BONUS: i64 = 2653;
}

pub mod activity {
    pub const MANUFACTURING: i64 = 1;
    pub const RESEARCH_TIME: i64 = 3;
    pub const RESEARCH_MATERIAL: i64 = 4;
    pub const COPYING: i64 = 5;
    pub const INVENTION: i64 = 8;
    pub const REACTIONS: i64 = 11;
    pub const REPROCESSING: i64 = -2;
}

/// The Fulcrum, whose facility bonuses only apply to pirate ships.
pub const FULCRUM_STATION: i64 = 60015187;
pub const REGION_THE_FORGE: i64 = 10000002;
pub const SYSTEM_JITA: i64 = 30000142;
