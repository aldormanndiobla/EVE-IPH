//! Industry calculations for EVE Online, ported from the VB.NET program
//! "EVE Isk per Hour". See `PORTING.md` for how the modules map to the
//! original files and where behaviour intentionally differs.

pub mod blueprint;
pub mod datacores;
pub mod db;
pub mod decryptor;
pub mod facility;
pub mod fees;
pub mod format;
pub mod ids;
pub mod manufacturing;
pub mod market;
pub mod material;
pub mod mining;
pub mod planner;
pub mod reprocessing;
pub mod settings;
pub mod shopping;
pub mod skills;

pub use blueprint::Blueprint;
pub use db::Db;
pub use planner::{BlueprintRequest, Planner};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("network error: {0}")]
    Http(Box<ureq::Error>),
    #[error("unexpected data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        Error::Http(Box::new(e))
    }
}

pub type Result<T> = std::result::Result<T, Error>;
