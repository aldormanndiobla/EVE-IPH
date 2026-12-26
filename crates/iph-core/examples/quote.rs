//! Prices one blueprint from the command line.
//!
//! cargo run --release --example quote -- <database> <blueprint name> [runs] [--buildbuy]

use iph_core::{BlueprintRequest, Db, Planner, format};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, name, rest @ ..] = &args[..] else {
        return Err("usage: quote <database> <blueprint name> [runs] [--buildbuy]".into());
    };
    let db = Db::open(path)?;
    let mut planner = Planner::new(&db)?;
    planner.set_all_skills(&db, 5)?;
    let request = BlueprintRequest {
        blueprint_id: db.type_id(name)?.ok_or("no such blueprint")?,
        runs: rest.iter().find_map(|a| a.parse().ok()).unwrap_or(1),
        build_buy: rest.iter().any(|a| a == "--buildbuy"),
        ..Default::default()
    };
    let bp = planner.calculate(&db, &request)?;
    println!("{} x{} at {}", bp.info.name, bp.runs, bp.facility.name);
    for (title, list) in [("Components", &bp.component_materials), ("Raw materials", &bp.raw_materials)] {
        println!("\n{title}");
        for m in list.sorted_by_cost() {
            println!("  {:<50} {:>14} {:>20}", m.name, format::integer(m.quantity), format::isk(m.total_cost()));
        }
    }
    println!("\nusage {:?}\nmarket {}", bp.usage, format::isk(bp.market_value));
    println!("raw {:?}\ncomponent {:?}\ntime {}", bp.raw, bp.component, format::duration(bp.total_time));
    Ok(())
}
