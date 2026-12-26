//! Downloads Jita prices, adjusted prices and cost indices into a database.
//!
//! cargo run --release --example update_prices -- <database>

use iph_core::{Db, ids, market};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: update_prices <database>")?;
    let mut db = Db::open(path)?;
    let agent = market::agent();
    db.save_adjusted_prices(&market::fetch_adjusted_prices(&agent)?)?;
    db.save_cost_indices(&market::fetch_cost_indices(&agent)?)?;
    let items = db.market_items()?;
    let stats = market::fetch_market(&agent, ids::SYSTEM_JITA, &items, |_| ())?;
    let saved = db.save_market_prices(&stats, market::PriceKind::MinSell, ids::SYSTEM_JITA)?;
    println!("{saved} of {} items priced; coverage {:?}", items.len(), db.price_coverage()?);
    Ok(())
}
