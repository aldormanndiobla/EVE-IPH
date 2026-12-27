//! The user's settings, saved as JSON next to the database.

use std::path::{Path, PathBuf};

use iph_core::{BlueprintRequest, Db, Planner, Result, facility::default_configs, ids, market::PriceKind, shopping::ShoppingList};
use serde::{Deserialize, Serialize};

use crate::manufacturing::ListSettings;

#[derive(Debug, Clone)]
pub struct Paths {
    pub database: PathBuf,
    pub profile: PathBuf,
}

impl Paths {
    /// `EVE_IPH_DB` chooses a different database; the profile stays put.
    pub fn find() -> std::result::Result<Self, String> {
        let dirs = directories::ProjectDirs::from("", "", "eve-iph").ok_or("could not find your home folder")?;
        let folder = dirs.data_dir();
        let database = std::env::var_os("EVE_IPH_DB").map_or_else(|| folder.join("eveiph.sqlite"), PathBuf::from);
        Ok(Self { database, profile: folder.join("profile.json") })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub planner: Planner,
    pub request: BlueprintRequest,
    pub shopping: ShoppingList,
    pub price_kind: PriceKind,
    pub price_location: i64,
    pub manufacturing: ListSettings,
    pub mining: iph_core::mining::Options,
    pub datacores: iph_core::datacores::Options,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            planner: Planner::default(),
            request: BlueprintRequest::default(),
            shopping: ShoppingList::default(),
            price_kind: PriceKind::default(),
            price_location: ids::SYSTEM_JITA,
            manufacturing: ListSettings::default(),
            mining: Default::default(),
            datacores: Default::default(),
        }
    }
}

impl Profile {
    /// Reads the saved profile. One that cannot be read is moved aside, not
    /// overwritten, and the reason is returned with a fresh profile.
    pub fn load(path: &Path, db: &Db) -> Result<(Self, Option<String>)> {
        let mut problem = None;
        let mut profile = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                let aside = path.with_extension("unreadable.json");
                problem = Some(match std::fs::rename(path, &aside) {
                    Ok(()) => format!("Your settings could not be read ({e}). They were moved to {}.", aside.display()),
                    Err(_) => format!("Your settings could not be read ({e})."),
                });
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        for (purpose, config) in default_configs(db)? {
            profile.planner.facilities.entry(purpose).or_insert(config);
        }
        Ok((profile, problem))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Replace the file in one step so a crash cannot leave half of it.
        let partial = path.with_extension("json.part");
        std::fs::write(&partial, serde_json::to_vec_pretty(self)?)?;
        Ok(std::fs::rename(partial, path)?)
    }
}
