//! Testable core of Sonic Sounds. No HTTP and no browser code lives here.

pub mod compat;
pub mod db;
pub mod finalize;
pub mod invoke;
pub mod mmx;
pub mod paths;
pub mod production;
pub mod runner;
pub mod singleton;
pub mod storage;
pub mod sweepers;
pub mod tags;

pub use serde_json::{Map, Value, json};

/// One database row or JSON object.
pub type Row = Map<String, Value>;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
