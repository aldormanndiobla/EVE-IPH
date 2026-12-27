//! Access to the SQLite database published with the original program.

use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, Params, Row, params};

use crate::{
    Result,
    ids::{activity, attribute, category},
    skills::{RequiredSkill, RequiredSkills},
};

/// Owner ID the original uses for blueprints shared by all characters.
pub(crate) const SHARED_OWNER: i64 = 0;

pub struct Db {
    pub(crate) conn: Connection,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintInfo {
    pub id: i64,
    pub name: String,
    pub group_id: i64,
    pub item_id: i64,
    pub item_name: String,
    pub item_group_id: i64,
    pub item_group: String,
    pub item_category_id: i64,
    pub tech_level: i64,
    pub portion_size: i64,
    pub base_time: i64,
    pub max_runs: i64,
    /// Volume of one run's output.
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintSummary {
    pub id: i64,
    pub name: String,
    pub item_group: String,
    pub tech_level: i64,
}

/// One input row of a blueprint, joined with its price.
#[derive(Debug, Clone)]
pub struct BlueprintMaterial {
    pub type_id: i64,
    pub name: String,
    pub group: String,
    pub group_id: i64,
    pub category_id: i64,
    pub quantity: i64,
    pub volume: f64,
    pub price: f64,
    pub adjusted_price: f64,
    /// Set when the material can itself be built.
    pub portion_size: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnedBlueprint {
    pub me: i64,
    pub te: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PriceRow {
    pub type_id: i64,
    pub name: String,
    pub group: String,
    pub price: f64,
    pub adjusted_price: f64,
    pub price_type: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub id: i64,
    pub name: String,
}

fn named(r: &Row) -> rusqlite::Result<Named> {
    Ok(Named { id: r.get(0)?, name: r.get(1)? })
}

/// Escapes LIKE wildcards and wraps the text for a substring match.
fn contains(text: &str) -> String {
    let mut out = String::from("%");
    for c in text.trim().chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl Db {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        // Without CREATE, a wrong path is an error and not a new empty database.
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Self { conn: Connection::open_with_flags(path, flags)? };
        db.conn.set_prepared_statement_cache_capacity(64);
        db.conn.busy_timeout(std::time::Duration::from_secs(10))?;
        db.version()?;
        Ok(db)
    }

    pub(crate) fn rows<T>(&self, sql: &str, p: impl Params, f: impl FnMut(&Row) -> rusqlite::Result<T>) -> Result<Vec<T>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt.query_map(p, f)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub(crate) fn row<T>(&self, sql: &str, p: impl Params, f: impl FnOnce(&Row) -> rusqlite::Result<T>) -> Result<Option<T>> {
        Ok(self.conn.prepare_cached(sql)?.query_row(p, f).optional()?)
    }

    pub fn version(&self) -> Result<String> {
        let v = self.row("SELECT VERSION_NUMBER FROM DB_VERSION", [], |r| r.get(0))?;
        Ok(v.unwrap_or_default())
    }

    pub fn type_name(&self, type_id: i64) -> Result<Option<String>> {
        self.row("SELECT typeName FROM INVENTORY_TYPES WHERE typeID = ?", [type_id], |r| r.get(0))
    }

    pub fn type_id(&self, name: &str) -> Result<Option<i64>> {
        self.row("SELECT typeID FROM INVENTORY_TYPES WHERE typeName = ? COLLATE NOCASE ORDER BY published DESC LIMIT 1", [name], |r| {
            r.get(0)
        })
    }

    pub(crate) fn attribute(&self, type_id: i64, attribute_id: i64) -> Result<Option<f64>> {
        self.row("SELECT value FROM TYPE_ATTRIBUTES WHERE typeID = ? AND attributeID = ?", [type_id, attribute_id], |r| r.get(0))
    }

    // ---- Blueprints ----

    pub fn blueprint(&self, id: i64) -> Result<Option<BlueprintInfo>> {
        self.row(
            "SELECT BP.BLUEPRINT_ID, BT.typeName, BP.BLUEPRINT_GROUP_ID, BP.ITEM_ID, IT.typeName, BP.ITEM_GROUP_ID, \
             IG.groupName, BP.ITEM_CATEGORY_ID, BP.TECH_LEVEL, BP.PORTION_SIZE, BP.BASE_PRODUCTION_TIME, \
             BP.MAX_PRODUCTION_LIMIT, IT.packagedVolume \
             FROM ALL_BLUEPRINTS_FACT BP JOIN INVENTORY_TYPES BT ON BT.typeID = BP.BLUEPRINT_ID \
             JOIN INVENTORY_TYPES IT ON IT.typeID = BP.ITEM_ID \
             JOIN INVENTORY_GROUPS IG ON IG.groupID = BP.ITEM_GROUP_ID WHERE BP.BLUEPRINT_ID = ?",
            [id],
            |r| {
                let portion_size: i64 = r.get(9)?;
                let unit_volume: Option<f64> = r.get(12)?;
                Ok(BlueprintInfo {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    group_id: r.get(2)?,
                    item_id: r.get(3)?,
                    item_name: r.get(4)?,
                    item_group_id: r.get(5)?,
                    item_group: r.get(6)?,
                    item_category_id: r.get(7)?,
                    tech_level: r.get(8)?,
                    portion_size,
                    base_time: r.get(10)?,
                    max_runs: r.get(11)?,
                    volume: unit_volume.map_or(10.0, |v| v * portion_size as f64),
                })
            },
        )
    }

    /// Blueprints whose name contains `text`, best matches first.
    pub fn search_blueprints(&self, text: &str, tech_level: Option<i64>, limit: usize) -> Result<Vec<BlueprintSummary>> {
        self.rows(
            "SELECT BP.BLUEPRINT_ID, BT.typeName, IG.groupName, BP.TECH_LEVEL FROM ALL_BLUEPRINTS_FACT BP \
             JOIN INVENTORY_TYPES BT ON BT.typeID = BP.BLUEPRINT_ID \
             JOIN INVENTORY_GROUPS IG ON IG.groupID = BP.ITEM_GROUP_ID \
             WHERE BT.typeName LIKE ?1 ESCAPE '\\' AND (?2 IS NULL OR BP.TECH_LEVEL = ?2) \
             ORDER BY instr(lower(BT.typeName), lower(?3)), BT.typeName LIMIT ?4",
            params![contains(text), tech_level, text.trim(), limit as i64],
            |r| Ok(BlueprintSummary { id: r.get(0)?, name: r.get(1)?, item_group: r.get(2)?, tech_level: r.get(3)? }),
        )
    }

    pub fn is_blueprint(&self, type_id: i64) -> Result<bool> {
        let found = self.row(
            "SELECT 1 FROM INVENTORY_TYPES T JOIN INVENTORY_GROUPS G ON G.groupID = T.groupID WHERE T.typeID = ? AND G.categoryID = ?",
            [type_id, category::BLUEPRINT],
            |_| Ok(()),
        )?;
        Ok(found.is_some())
    }

    pub fn blueprint_ids(&self) -> Result<Vec<i64>> {
        self.rows("SELECT BLUEPRINT_ID FROM ALL_BLUEPRINTS_FACT ORDER BY BLUEPRINT_ID", [], |r| r.get(0))
    }

    /// Manufacturing or reaction inputs, required skills included.
    pub fn blueprint_materials(&self, blueprint_id: i64) -> Result<Vec<BlueprintMaterial>> {
        self.rows(
            "SELECT M.MATERIAL_ID, M.MATERIAL, G.groupName, M.MATERIAL_GROUP_ID, M.MATERIAL_CATEGORY_ID, M.QUANTITY, \
             M.MATERIAL_VOLUME, P.PRICE, P.ADJUSTED_PRICE, BP.PORTION_SIZE \
             FROM ALL_BLUEPRINT_MATERIALS_FACT M JOIN INVENTORY_TYPES T ON T.typeID = M.MATERIAL_ID \
             JOIN INVENTORY_GROUPS G ON G.groupID = T.groupID \
             LEFT JOIN ITEM_PRICES_FACT P ON P.ITEM_ID = M.MATERIAL_ID \
             LEFT JOIN ALL_BLUEPRINTS_FACT BP ON BP.ITEM_ID = M.MATERIAL_ID \
             WHERE M.BLUEPRINT_ID = ? AND M.ACTIVITY IN (1, 11) ORDER BY M.rowid",
            [blueprint_id],
            |r| {
                Ok(BlueprintMaterial {
                    type_id: r.get(0)?,
                    name: r.get(1)?,
                    group: r.get(2)?,
                    group_id: r.get(3)?,
                    category_id: r.get(4)?,
                    quantity: r.get(5)?,
                    volume: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                    price: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                    adjusted_price: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                    portion_size: r.get(9)?,
                })
            },
        )
    }

    /// The blueprint that makes an item: (blueprint ID, tech level).
    pub fn blueprint_for_item(&self, item_id: i64) -> Result<Option<(i64, i64)>> {
        self.row("SELECT BLUEPRINT_ID, TECH_LEVEL FROM ALL_BLUEPRINTS_FACT WHERE ITEM_ID = ?", [item_id], |r| Ok((r.get(0)?, r.get(1)?)))
    }

    pub fn owned_blueprint(&self, blueprint_id: i64) -> Result<Option<OwnedBlueprint>> {
        self.row(
            "SELECT ME, TE FROM OWNED_BLUEPRINTS WHERE USER_ID = ? AND BLUEPRINT_ID = ? AND OWNED <> 0",
            [SHARED_OWNER, blueprint_id],
            |r| Ok(OwnedBlueprint { me: r.get(0)?, te: r.get(1)? }),
        )
    }

    /// Records a blueprint as owned, or forgets it when `owned` is `None`.
    pub fn set_owned_blueprint(&mut self, blueprint_id: i64, owned: Option<OwnedBlueprint>) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM OWNED_BLUEPRINTS WHERE USER_ID = ? AND BLUEPRINT_ID = ?", [SHARED_OWNER, blueprint_id])?;
        if let Some(OwnedBlueprint { me, te }) = owned {
            tx.execute(
                "INSERT INTO OWNED_BLUEPRINTS (USER_ID, ITEM_ID, LOCATION_ID, BLUEPRINT_ID, BLUEPRINT_NAME, QUANTITY, ME, TE, \
                 RUNS, BP_TYPE, OWNED, SCANNED) SELECT ?1, 0, 0, typeID, typeName, 1, ?3, ?4, -1, -1, 1, 0 \
                 FROM INVENTORY_TYPES WHERE typeID = ?2",
                [SHARED_OWNER, blueprint_id, me, te],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Invention and copying ----

    /// T1 blueprints or relics that can invent a blueprint.
    pub fn invention_sources(&self, blueprint_id: i64) -> Result<Vec<Named>> {
        self.rows(
            "SELECT T.typeID, T.typeName FROM INDUSTRY_ACTIVITY_PRODUCTS P JOIN INVENTORY_TYPES T ON T.typeID = P.blueprintTypeID \
             WHERE P.productTypeID = ? AND P.activityID = 8 ORDER BY P.quantity DESC, T.typeID",
            [blueprint_id],
            named,
        )
    }

    /// (runs, base probability) of inventing `product_id` from `source_id`.
    pub fn invention_odds(&self, source_id: i64, product_id: i64) -> Result<Option<(i64, f64)>> {
        self.row(
            "SELECT quantity, probability FROM INDUSTRY_ACTIVITY_PRODUCTS WHERE blueprintTypeID = ? AND productTypeID = ? AND activityID = 8",
            [source_id, product_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// Non-skill inputs of a copy or invention job, as priced materials.
    pub fn lab_materials(&self, source_id: i64, product_id: i64, activity_id: i64) -> Result<Vec<BlueprintMaterial>> {
        self.rows(
            "SELECT M.MATERIAL_ID, M.MATERIAL, C.categoryName, M.MATERIAL_GROUP_ID, M.MATERIAL_CATEGORY_ID, M.QUANTITY, \
             M.MATERIAL_VOLUME, P.PRICE FROM ALL_BLUEPRINT_MATERIALS_FACT M \
             JOIN INVENTORY_CATEGORIES C ON C.categoryID = M.MATERIAL_CATEGORY_ID \
             LEFT JOIN ITEM_PRICES_FACT P ON P.ITEM_ID = M.MATERIAL_ID \
             WHERE M.BLUEPRINT_ID = ? AND M.PRODUCT_ID = ? AND M.ACTIVITY = ? AND M.MATERIAL_CATEGORY_ID <> ?",
            [source_id, product_id, activity_id, category::SKILL],
            |r| {
                Ok(BlueprintMaterial {
                    type_id: r.get(0)?,
                    name: r.get(1)?,
                    group: r.get(2)?,
                    group_id: r.get(3)?,
                    category_id: r.get(4)?,
                    quantity: r.get(5)?,
                    volume: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                    price: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                    adjusted_price: 0.0,
                    portion_size: None,
                })
            },
        )
    }

    pub fn invention_skills(&self, source_id: i64, product_id: i64) -> Result<RequiredSkills> {
        let rows = self.rows(
            "SELECT MATERIAL_ID, MATERIAL, QUANTITY FROM ALL_BLUEPRINT_MATERIALS_FACT \
             WHERE BLUEPRINT_ID = ? AND PRODUCT_ID = ? AND ACTIVITY = ? AND MATERIAL_CATEGORY_ID = ?",
            [source_id, product_id, activity::INVENTION, category::SKILL],
            |r| Ok(RequiredSkill { type_id: r.get(0)?, name: r.get(1)?, level: r.get(2)? }),
        )?;
        let mut skills = RequiredSkills::default();
        rows.into_iter().for_each(|s| skills.insert(s));
        Ok(skills)
    }

    /// (copy time, invention time) in seconds for a T1 blueprint.
    pub fn lab_times(&self, blueprint_id: i64) -> Result<(i64, i64)> {
        let times =
            self.row("SELECT BASE_COPY_TIME, BASE_INVENTION_TIME FROM ALL_BLUEPRINTS_FACT WHERE BLUEPRINT_ID = ?", [blueprint_id], |r| {
                Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get::<_, Option<i64>>(1)?.unwrap_or(0)))
            })?;
        Ok(times.unwrap_or_default())
    }

    // ---- Prices ----

    pub fn price(&self, type_id: i64) -> Result<f64> {
        let p = self.row("SELECT PRICE FROM ITEM_PRICES_FACT WHERE ITEM_ID = ?", [type_id], |r| r.get(0))?;
        Ok(p.unwrap_or(0.0))
    }

    pub fn adjusted_price(&self, type_id: i64) -> Result<f64> {
        let p = self.row("SELECT ADJUSTED_PRICE FROM ITEM_PRICES_FACT WHERE ITEM_ID = ?", [type_id], |r| r.get(0))?;
        Ok(p.unwrap_or(0.0))
    }

    pub fn set_price(&self, type_id: i64, price: f64) -> Result<()> {
        self.conn.execute("UPDATE ITEM_PRICES_FACT SET PRICE = ?, PRICE_TYPE = 'User' WHERE ITEM_ID = ?", params![price, type_id])?;
        Ok(())
    }

    pub fn search_prices(&self, text: &str, limit: usize) -> Result<Vec<PriceRow>> {
        self.rows(
            "SELECT ITEM_ID, ITEM_NAME, ITEM_GROUP, PRICE, ADJUSTED_PRICE, PRICE_TYPE FROM ITEM_PRICES \
             WHERE ITEM_NAME LIKE ?1 ESCAPE '\\' ORDER BY instr(lower(ITEM_NAME), lower(?2)), ITEM_NAME LIMIT ?3",
            params![contains(text), text.trim(), limit as i64],
            |r| {
                Ok(PriceRow {
                    type_id: r.get(0)?,
                    name: r.get(1)?,
                    group: r.get(2)?,
                    price: r.get(3)?,
                    adjusted_price: r.get(4)?,
                    price_type: r.get(5)?,
                })
            },
        )
    }

    /// (items with a market price, items with an adjusted price, cost indices).
    pub fn price_coverage(&self) -> Result<(i64, i64, i64)> {
        let n = self.row(
            "SELECT (SELECT COUNT(*) FROM ITEM_PRICES_FACT WHERE PRICE > 0), \
             (SELECT COUNT(*) FROM ITEM_PRICES_FACT WHERE ADJUSTED_PRICE > 0), \
             (SELECT COUNT(*) FROM INDUSTRY_SYSTEMS_COST_INDICIES)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(n.unwrap_or_default())
    }

    // ---- Skills ----

    /// Skills that change the results of the supported calculations.
    pub fn industry_skills(&self) -> Result<Vec<(String, Named)>> {
        self.rows(
            "SELECT G.groupName, T.typeID, T.typeName FROM INVENTORY_TYPES T JOIN INVENTORY_GROUPS G ON G.groupID = T.groupID \
             WHERE T.published = 1 AND G.categoryID = 16 AND (T.typeID IN (3446, 16622, 3359, 3356, 3357, 12179) \
             OR T.typeID IN (SELECT RESEARCH_TYPE_ID FROM RESEARCH_AGENTS) \
             OR T.typeID IN (SELECT MATERIAL_ID FROM ALL_BLUEPRINT_MATERIALS_FACT WHERE MATERIAL_CATEGORY_ID = 16) \
             OR T.typeID IN (3385, 3389, 12196, 3388, 3402) \
             OR T.typeID IN (3386, 3410, 11395, 16281, 25544, 22578, 32918, 33856, 89241, 89609, 17940, 22551, 29637, 28374) \
             OR T.typeID IN (3436, 3442, 3438, 22541, 43702, 43703, 3411, 20533, 3456, 33097, 33095, 37615) \
             OR T.typeID IN (SELECT CAST(value AS INTEGER) FROM TYPE_ATTRIBUTES WHERE attributeID = ?)) \
             ORDER BY G.groupName, T.typeName",
            [attribute::REPROCESSING_SKILL_TYPE],
            |r| Ok((r.get(0)?, Named { id: r.get(1)?, name: r.get(2)? })),
        )
    }

    // ---- Places ----

    pub fn search_systems(&self, text: &str, limit: usize) -> Result<Vec<Named>> {
        self.rows(
            "SELECT solarSystemID, solarSystemName FROM SOLAR_SYSTEMS WHERE solarSystemName LIKE ?1 ESCAPE '\\' \
             ORDER BY instr(lower(solarSystemName), lower(?2)), solarSystemName LIMIT ?3",
            params![contains(text), text.trim(), limit as i64],
            named,
        )
    }

    pub fn system_name(&self, id: i64) -> Result<Option<String>> {
        self.row("SELECT solarSystemName FROM SOLAR_SYSTEMS WHERE solarSystemID = ?", [id], |r| r.get(0))
    }

    pub fn stations_in(&self, system_id: i64) -> Result<Vec<Named>> {
        self.rows("SELECT STATION_ID, STATION_NAME FROM STATIONS WHERE SOLAR_SYSTEM_ID = ? ORDER BY STATION_NAME", [system_id], named)
    }

    pub fn structures_for(&self, activity_id: i64) -> Result<Vec<Named>> {
        self.rows(
            "SELECT DISTINCT UPWELL_STRUCTURE_TYPE_ID, UPWELL_STRUCTURE_NAME FROM UPWELL_STRUCTURES WHERE ACTIVITY_ID = ? \
             ORDER BY UPWELL_STRUCTURE_TYPE_ID",
            [activity_id],
            named,
        )
    }

    /// Rigs that affect an activity and fit the size of a structure.
    pub fn rigs_for(&self, activity_id: i64, structure: i64) -> Result<Vec<Named>> {
        self.rows(
            "SELECT DISTINCT T.typeID, T.typeName FROM ENGINEERING_RIG_BONUSES E JOIN INVENTORY_TYPES T ON T.typeID = E.typeID \
             JOIN TYPE_ATTRIBUTES R ON R.typeID = T.typeID AND R.attributeID = ?2 \
             JOIN TYPE_ATTRIBUTES S ON S.attributeID = ?2 AND S.typeID = ?3 AND S.value = R.value \
             WHERE E.activityID = ?1 ORDER BY T.typeName",
            [activity_id, attribute::RIG_SIZE, structure],
            named,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::contains;

    #[test]
    fn like_patterns_are_escaped() {
        assert_eq!(contains(" 50%_a "), "%50\\%\\_a%");
    }
}
