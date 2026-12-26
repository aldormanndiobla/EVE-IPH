//! Sales tax and broker fees.

use serde::{Deserialize, Serialize};

use crate::{ids::skill, settings::Settings, skills::Skills};

const MINIMUM_BROKER_FEE: f64 = 100.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum BrokerFee {
    #[default]
    None,
    /// NPC station rate from skills and standings.
    Standard,
    /// Fixed fraction, as set by an Upwell structure's owner.
    Fixed(f64),
}

pub fn sales_tax(price: f64, skills: &Skills, settings: &Settings) -> f64 {
    let accounting = skills.level(skill::ACCOUNTING) as f64;
    settings.base_sales_tax * (1.0 - accounting * 0.11) * price
}

pub fn broker_fee(price: f64, fee: BrokerFee, skills: &Skills, settings: &Settings) -> f64 {
    let amount = match fee {
        BrokerFee::None => return 0.0,
        BrokerFee::Standard => {
            let rate = settings.base_broker_fee
                - 0.003 * skills.level(skill::BROKER_RELATIONS) as f64
                - 0.0003 * settings.broker_faction_standing
                - 0.0002 * settings.broker_corp_standing;
            rate * price
        }
        BrokerFee::Fixed(rate) => (rate + settings.scc_broker_surcharge) * price,
    };
    amount.max(MINIMUM_BROKER_FEE)
}

/// What is left of a sale after tax and fees.
pub fn net_sale(price: f64, tax: bool, fee: BrokerFee, skills: &Skills, settings: &Settings) -> f64 {
    if price <= 0.0 {
        return 0.0;
    }
    let tax = if tax { sales_tax(price, skills, settings) } else { 0.0 };
    price - tax - broker_fee(price, fee, skills, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} != {b}");
    }

    #[test]
    fn taxes_and_fees() {
        let settings = Settings::default();
        let none = Skills::default();
        let max: Skills = [(skill::ACCOUNTING, 5), (skill::BROKER_RELATIONS, 5)].into_iter().collect();
        close(sales_tax(1e6, &none, &settings), 45_000.0);
        close(sales_tax(1e6, &max, &settings), 20_250.0);
        // 3% - 0.3% * 5 - 0.03% * 5 - 0.02% * 5 = 1.25%
        close(broker_fee(1e6, BrokerFee::Standard, &max, &settings), 12_500.0);
        close(broker_fee(1e6, BrokerFee::Fixed(0.01), &max, &settings), 15_000.0);
        close(broker_fee(10.0, BrokerFee::Standard, &max, &settings), 100.0);
        close(broker_fee(1e6, BrokerFee::None, &max, &settings), 0.0);
        close(net_sale(-5.0, true, BrokerFee::Standard, &max, &settings), 0.0);
    }
}
