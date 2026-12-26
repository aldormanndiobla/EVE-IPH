//! Prices and cost indices from ESI and the Fuzzwork market API.

use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

use rusqlite::params;
use serde::{Deserialize, Deserializer, Serialize};
use ureq::Agent;

use crate::{Db, Error, Result, ids::activity};

const ESI: &str = "https://esi.evetech.net/latest";
const FUZZWORK: &str = "https://market.fuzzwork.co.uk/aggregates/";
/// Where the original program publishes its database.
const DATABASE: &str = "https://raw.githubusercontent.com/EVEIPH/LatestFiles/master/EVEIPH%20DB.sqlite";
/// Keeps request URLs under Fuzzwork's length limit.
const ITEMS_PER_REQUEST: usize = 100;
/// `PRICE_SOURCE` value the original stores for Fuzzwork prices.
const SOURCE_FUZZWORK: i64 = 2;

const USER_AGENT: &str = concat!("eve-iph-rust/", env!("CARGO_PKG_VERSION"));

pub fn agent() -> Agent {
    Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).user_agent(USER_AGENT).build().into()
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AdjustedPrice {
    pub type_id: i64,
    #[serde(default)]
    pub adjusted_price: f64,
    #[serde(default)]
    pub average_price: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SystemIndices {
    pub solar_system_id: i64,
    pub cost_indices: Vec<CostIndex>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CostIndex {
    pub activity: String,
    pub cost_index: f64,
}

/// Fuzzwork sends its numbers as strings.
fn number<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Number(f64),
        Text(String),
    }
    match Value::deserialize(d)? {
        Value::Number(n) => Ok(n),
        Value::Text(t) => t.parse().map_err(serde::de::Error::custom),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderStats {
    #[serde(deserialize_with = "number")]
    pub weighted_average: f64,
    #[serde(deserialize_with = "number")]
    pub max: f64,
    #[serde(deserialize_with = "number")]
    pub min: f64,
    #[serde(deserialize_with = "number")]
    pub median: f64,
    #[serde(deserialize_with = "number")]
    pub percentile: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
pub struct ItemStats {
    pub buy: OrderStats,
    pub sell: OrderStats,
}

/// Which market statistic to use as an item's price.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriceKind {
    #[default]
    MinSell,
    SellPercentile,
    MedianSell,
    MaxBuy,
    BuyPercentile,
    MedianBuy,
}

impl PriceKind {
    pub const ALL: [PriceKind; 6] =
        [Self::MinSell, Self::SellPercentile, Self::MedianSell, Self::MaxBuy, Self::BuyPercentile, Self::MedianBuy];

    pub fn label(self) -> &'static str {
        match self {
            Self::MinSell => "Min Sell",
            Self::SellPercentile => "Percentile Sell",
            Self::MedianSell => "Median Sell",
            Self::MaxBuy => "Max Buy",
            Self::BuyPercentile => "Percentile Buy",
            Self::MedianBuy => "Median Buy",
        }
    }

    pub fn pick(self, stats: &ItemStats) -> f64 {
        match self {
            Self::MinSell => stats.sell.min,
            Self::SellPercentile => stats.sell.percentile,
            Self::MedianSell => stats.sell.median,
            Self::MaxBuy => stats.buy.max,
            Self::BuyPercentile => stats.buy.percentile,
            Self::MedianBuy => stats.buy.median,
        }
    }
}

pub fn fetch_adjusted_prices(agent: &Agent) -> Result<Vec<AdjustedPrice>> {
    Ok(agent.get(format!("{ESI}/markets/prices/?datasource=tranquility")).call()?.body_mut().read_json()?)
}

pub fn fetch_cost_indices(agent: &Agent) -> Result<Vec<SystemIndices>> {
    Ok(agent.get(format!("{ESI}/industry/systems/?datasource=tranquility")).call()?.body_mut().read_json()?)
}

/// Market statistics for items in a region or solar system.
pub fn fetch_market(agent: &Agent, location: i64, items: &[i64], mut progress: impl FnMut(usize)) -> Result<HashMap<i64, ItemStats>> {
    let mut stats = HashMap::with_capacity(items.len());
    for (i, chunk) in items.chunks(ITEMS_PER_REQUEST).enumerate() {
        let ids = chunk.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        // Fuzzwork accepts solar system IDs as the region too.
        let page: HashMap<i64, ItemStats> =
            agent.get(format!("{FUZZWORK}?region={location}&types={ids}")).call()?.body_mut().read_json()?;
        stats.extend(page);
        progress(((i + 1) * ITEMS_PER_REQUEST).min(items.len()));
    }
    Ok(stats)
}

/// Downloads the program's database to `path`, which must not exist yet: an
/// existing one holds the user's prices and blueprints.
pub fn download_database(path: &Path, mut progress: impl FnMut(u64)) -> Result<()> {
    if path.exists() {
        return Err(Error::Invalid(format!("{} already exists", path.display())));
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // No overall time limit: this is a large file and connections vary.
    let agent: Agent = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let partial = path.with_extension("part");
    let mut reader = agent.get(DATABASE).call()?.into_body().into_reader();
    let mut file = File::create(&partial)?;
    let (mut buffer, mut done) = (vec![0; 1 << 20], 0);
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        file.write_all(&buffer[..n])?;
        done += n as u64;
        progress(done);
    }
    file.sync_all()?;
    drop(file);
    // Opening it checks that it really is the database.
    Db::open(&partial)?;
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// One day of an item's sales in a region.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct HistoryDay {
    /// As YYYY-MM-DD.
    pub date: String,
    pub average: f64,
    pub highest: f64,
    pub lowest: f64,
    pub order_count: i64,
    pub volume: i64,
}

/// ESI allows this many history requests a minute.
pub const HISTORY_PER_MINUTE: u32 = 300;

/// About a year of sales. ESI refuses items that cannot be traded, which is
/// the same as having no sales.
pub fn fetch_history(agent: &Agent, region: i64, item: i64) -> Result<Vec<HistoryDay>> {
    match agent.get(format!("{ESI}/markets/{region}/history/?datasource=tranquility&type_id={item}")).call() {
        Ok(mut response) => Ok(response.body_mut().read_json()?),
        Err(ureq::Error::StatusCode(400 | 404)) => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

fn activity_id(name: &str) -> Option<i64> {
    Some(match name {
        "manufacturing" => activity::MANUFACTURING,
        "researching_time_efficiency" => activity::RESEARCH_TIME,
        "researching_material_efficiency" => activity::RESEARCH_MATERIAL,
        "copying" => activity::COPYING,
        "invention" => activity::INVENTION,
        "reaction" => activity::REACTIONS,
        _ => return None,
    })
}

impl Db {
    /// Items sold on the market, which are the ones worth pricing.
    pub fn market_items(&self) -> Result<Vec<i64>> {
        self.rows(
            "SELECT P.ITEM_ID FROM ITEM_PRICES_FACT P JOIN INVENTORY_TYPES T ON T.typeID = P.ITEM_ID \
             WHERE T.marketGroupID IS NOT NULL AND P.ITEM_CATEGORY_ID <> 9 ORDER BY P.ITEM_ID",
            [],
            |r| r.get(0),
        )
    }

    pub fn save_adjusted_prices(&mut self, prices: &[AdjustedPrice]) -> Result<()> {
        if prices.is_empty() {
            return Err(Error::Invalid("ESI returned no adjusted prices".into()));
        }
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE ITEM_PRICES_FACT SET ADJUSTED_PRICE = 0, AVERAGE_PRICE = 0", [])?;
        {
            let mut stmt = tx.prepare("UPDATE ITEM_PRICES_FACT SET ADJUSTED_PRICE = ?, AVERAGE_PRICE = ? WHERE ITEM_ID = ?")?;
            for p in prices {
                stmt.execute(params![p.adjusted_price, p.average_price, p.type_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Updates the systems listed and leaves any others as they were.
    pub fn save_cost_indices(&mut self, systems: &[SystemIndices]) -> Result<()> {
        if systems.is_empty() {
            return Err(Error::Invalid("ESI returned no cost indices".into()));
        }
        let tx = self.conn.transaction()?;
        {
            let mut delete = tx.prepare("DELETE FROM INDUSTRY_SYSTEMS_COST_INDICIES WHERE SOLAR_SYSTEM_ID = ? AND ACTIVITY_ID = ?")?;
            let mut insert = tx.prepare(
                "INSERT INTO INDUSTRY_SYSTEMS_COST_INDICIES (SOLAR_SYSTEM_ID, SOLAR_SYSTEM_NAME, ACTIVITY_ID, ACTIVITY_NAME, COST_INDEX) \
                 VALUES (?1, COALESCE((SELECT solarSystemName FROM SOLAR_SYSTEMS WHERE solarSystemID = ?1), 'Unknown'), ?2, \
                 COALESCE((SELECT activityName FROM INDUSTRY_ACTIVITIES WHERE activityID = ?2), 'Unknown'), ?3)",
            )?;
            for system in systems {
                for index in &system.cost_indices {
                    if let Some(id) = activity_id(&index.activity) {
                        delete.execute([system.solar_system_id, id])?;
                        insert.execute(params![system.solar_system_id, id, index.cost_index])?;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The items whose sales history is missing or out of date.
    pub fn history_due(&self, region: i64, items: impl IntoIterator<Item = i64>) -> Result<Vec<i64>> {
        let mut due = Vec::new();
        for item in items {
            let current = self.row(
                "SELECT 1 FROM MARKET_HISTORY_UPDATE_CACHE WHERE TYPE_ID = ? AND REGION_ID = ? AND CACHE_DATE > datetime('now')",
                [item, region],
                |_| Ok(()),
            )?;
            let marketable =
                self.row("SELECT 1 FROM INVENTORY_TYPES WHERE typeID = ? AND marketGroupID IS NOT NULL", [item], |_| Ok(()))?;
            if current.is_none() && marketable.is_some() {
                due.push(item);
            }
        }
        Ok(due)
    }

    /// Replaces an item's sales history. It is current until ESI's next daily
    /// update at 11:05 UTC, which is 665 minutes into the day.
    pub fn save_history(&mut self, region: i64, item: i64, days: &[HistoryDay]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM MARKET_HISTORY WHERE TYPE_ID = ? AND REGION_ID = ?", [item, region])?;
        tx.execute("DELETE FROM MARKET_HISTORY_UPDATE_CACHE WHERE TYPE_ID = ? AND REGION_ID = ?", [item, region])?;
        {
            let mut insert = tx.prepare_cached("INSERT INTO MARKET_HISTORY VALUES (?, ?, ? || ' 00:00:00', ?, ?, ?, ?, ?)")?;
            for d in days {
                insert.execute(params![item, region, d.date, d.lowest, d.highest, d.average, d.order_count, d.volume])?;
            }
        }
        tx.execute(
            "INSERT INTO MARKET_HISTORY_UPDATE_CACHE VALUES (?, ?, \
             datetime('now', '-665 minutes', 'start of day', '+1 day', '+665 minutes'))",
            [item, region],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Saves market prices, skipping items with no orders of the chosen kind
    /// so that a price already known is not lost. Returns how many changed.
    pub fn save_market_prices(&mut self, stats: &HashMap<i64, ItemStats>, kind: PriceKind, location: i64) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut saved = 0;
        {
            let mut stmt = tx
                .prepare("UPDATE ITEM_PRICES_FACT SET PRICE = ?, PRICE_TYPE = ?, RegionORSystem = ?, PRICE_SOURCE = ? WHERE ITEM_ID = ?")?;
            for (id, item) in stats {
                let price = kind.pick(item);
                if price > 0.0 {
                    saved += stmt.execute(params![price, kind.label(), location, SOURCE_FUZZWORK, id])?;
                }
            }
        }
        tx.commit()?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fuzzwork_numbers_as_strings() {
        let json = r#"{"34":{"buy":{"weightedAverage":"2.89","max":"3.65","min":"0.01","stddev":"1.1","median":"3.2","volume":"10","orderCount":"39","percentile":"3.6"},
            "sell":{"weightedAverage":4.3,"max":"9.0","min":"3.69","stddev":"1","median":"4.63","volume":"1","orderCount":"77","percentile":"3.8"}}}"#;
        let stats: HashMap<i64, ItemStats> = serde_json::from_str(json).unwrap();
        assert_eq!(PriceKind::MinSell.pick(&stats[&34]), 3.69);
        assert_eq!(PriceKind::MaxBuy.pick(&stats[&34]), 3.65);
    }

    #[test]
    fn adjusted_price_is_optional() {
        let p: Vec<AdjustedPrice> = serde_json::from_str(r#"[{"type_id":18,"average_price":27.45}]"#).unwrap();
        assert_eq!(p[0].adjusted_price, 0.0);
    }
}
