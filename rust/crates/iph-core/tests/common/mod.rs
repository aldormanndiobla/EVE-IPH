//! Tests run against a copy of the real database, named by EVE_IPH_TEST_DB.
//! Prices are replaced with fixed ones so that results do not change.

use std::path::{Path, PathBuf};

use iph_core::{Db, Planner};

pub struct TestDb {
    pub db: Db,
    path: PathBuf,
}

#[allow(dead_code)]
impl TestDb {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

/// `None` when no database is configured, in which case tests are skipped.
pub fn open(test: &str) -> Option<(TestDb, Planner)> {
    let Some(source) = std::env::var_os("EVE_IPH_TEST_DB") else {
        eprintln!("skipped: set EVE_IPH_TEST_DB to a copy of the program's database");
        return None;
    };
    let path = std::env::temp_dir().join(format!("iph-test-{}-{test}.sqlite", std::process::id()));
    std::fs::copy(Path::new(&source), &path).expect("copy test database");
    let conn = rusqlite::Connection::open(&path).unwrap();
    // Spread prices so that some components are cheaper to build and some to buy.
    conn.execute_batch(
        "PRAGMA journal_mode = MEMORY; PRAGMA synchronous = OFF;
         DELETE FROM INDUSTRY_SYSTEMS_COST_INDICIES;
         INSERT INTO INDUSTRY_SYSTEMS_COST_INDICIES SELECT solarSystemID, solarSystemName, a.column1, '', 0.05
           FROM SOLAR_SYSTEMS, (VALUES (1), (3), (4), (5), (8), (11)) a;
         DELETE FROM OWNED_BLUEPRINTS;
         UPDATE ITEM_PRICES_FACT SET PRICE = 1000 + (ITEM_ID * 7919) % 900001, ADJUSTED_PRICE = 500 + (ITEM_ID * 104729) % 50021;
         UPDATE ITEM_PRICES_FACT SET PRICE = 5, ADJUSTED_PRICE = 4 WHERE ITEM_ID = 34;
         UPDATE ITEM_PRICES_FACT SET PRICE = 10, ADJUSTED_PRICE = 9 WHERE ITEM_ID = 35;
         UPDATE ITEM_PRICES_FACT SET PRICE = 60, ADJUSTED_PRICE = 50 WHERE ITEM_ID = 36;
         UPDATE ITEM_PRICES_FACT SET PRICE = 100, ADJUSTED_PRICE = 90 WHERE ITEM_ID = 37;
         UPDATE ITEM_PRICES_FACT SET PRICE = 1000000 WHERE ITEM_ID = 587;",
    )
    .unwrap();
    drop(conn);
    let db = Db::open(&path).unwrap();
    let planner = Planner::new(&db).unwrap();
    Some((TestDb { db, path }, planner))
}

#[track_caller]
#[allow(dead_code)]
pub fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0), "{a} != {b}");
}
