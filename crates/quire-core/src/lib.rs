//! Quire core library: domain models, database, vault I/O, validation, resolve, render.

pub mod db;
pub mod error;
pub mod intake;
pub mod models;
pub mod paths;
pub mod pipeline;
pub mod render;
pub mod repo;
pub mod resolve;
pub mod selection;
pub mod settings;
pub mod snapshot;
pub mod validate;
pub mod vault_toml;

pub use db::{data_version, get_data_version, init_pool, seed_default_template, DEFAULT_TEMPLATE};
pub use error::CoreError;
pub use intake::*;
pub use models::*;
pub use paths::QuirePaths;
pub use pipeline::*;
pub use render::*;
pub use repo::*;
pub use resolve::*;
pub use selection::*;
pub use settings::*;
pub use snapshot::{EntryWithHighlights, SnapshotHighlight, VaultSnapshot};
pub use sqlx;
pub use validate::*;
pub use vault_toml::*;
