use serde::{Deserialize, Serialize};

/// Program-wide settings. Every rate is a fraction, so 0.045 is 4.5%. Defaults are those of the original program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Before the Accounting skill.
    pub base_sales_tax: f64,
    /// Before Broker Relations and standings.
    pub base_broker_fee: f64,
    pub scc_broker_surcharge: f64,
    pub scc_industry_surcharge: f64,
    pub alpha_account: bool,
    pub alpha_tax: f64,
    pub structure_tax: f64,
    pub station_tax: f64,
    pub broker_faction_standing: f64,
    pub broker_corp_standing: f64,
    /// Standing with the corporation owning the reprocessing station.
    pub reprocessing_standing: f64,
    pub default_me: i64,
    pub default_te: i64,
    pub always_buy_fuel_blocks: bool,
    pub always_buy_rams: bool,
    /// In build/buy, consider building items whose blueprint is not owned.
    pub suggest_build_unowned: bool,
    pub ignore_bpc_invention_cost: bool,
    pub manufacturing_implant: f64,
    pub copy_implant: f64,
    pub refining_implant: f64,
    /// Member of the Guristas or Sansha militia, for the Fulcrum surcharge.
    pub pirate_faction_member: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_sales_tax: 0.045,
            base_broker_fee: 0.03,
            scc_broker_surcharge: 0.005,
            scc_industry_surcharge: 0.04,
            alpha_account: false,
            alpha_tax: 0.0025,
            structure_tax: 0.0,
            station_tax: 0.0025,
            broker_faction_standing: 5.0,
            broker_corp_standing: 5.0,
            reprocessing_standing: 0.0,
            default_me: 0,
            default_te: 0,
            always_buy_fuel_blocks: false,
            always_buy_rams: false,
            suggest_build_unowned: true,
            ignore_bpc_invention_cost: true,
            manufacturing_implant: 0.0,
            copy_implant: 0.0,
            refining_implant: 0.0,
            pirate_faction_member: false,
        }
    }
}
