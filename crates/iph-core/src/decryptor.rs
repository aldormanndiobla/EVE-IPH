use serde::{Deserialize, Serialize};

use crate::{Db, Result, ids::group};

/// Blueprint copies come out of invention at ME 2 and TE 4.
pub const BASE_INVENTED_ME: i64 = 2;
pub const BASE_INVENTED_TE: i64 = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decryptor {
    pub type_id: i64,
    pub name: String,
    pub me: i64,
    pub te: i64,
    pub runs: i64,
    pub probability: f64,
}

impl Decryptor {
    pub fn none() -> Self {
        Self { type_id: 0, name: "None".into(), me: 0, te: 0, runs: 0, probability: 1.0 }
    }

    pub fn is_none(&self) -> bool {
        self.type_id == 0
    }
}

impl Db {
    pub fn decryptors(&self) -> Result<Vec<Decryptor>> {
        self.rows(
            "SELECT T.typeID, T.typeName, \
             (SELECT value FROM TYPE_ATTRIBUTES WHERE typeID = T.typeID AND attributeID = 1113), \
             (SELECT value FROM TYPE_ATTRIBUTES WHERE typeID = T.typeID AND attributeID = 1114), \
             (SELECT value FROM TYPE_ATTRIBUTES WHERE typeID = T.typeID AND attributeID = 1124), \
             (SELECT value FROM TYPE_ATTRIBUTES WHERE typeID = T.typeID AND attributeID = 1112) \
             FROM INVENTORY_TYPES T WHERE T.groupID = ? ORDER BY T.typeName",
            [group::DECRYPTOR],
            |r| {
                let modifier = |i| r.get::<_, Option<f64>>(i).map(|v| v.unwrap_or(0.0) as i64);
                Ok(Decryptor {
                    type_id: r.get(0)?,
                    name: r.get(1)?,
                    me: modifier(2)?,
                    te: modifier(3)?,
                    runs: modifier(4)?,
                    probability: r.get::<_, Option<f64>>(5)?.unwrap_or(1.0),
                })
            },
        )
    }
}
