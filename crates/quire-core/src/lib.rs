//! Quire core library: domain models, database, vault I/O, validation, resolve, render.

pub mod db;
pub mod error;
pub mod paths;

pub use db::{data_version, init_pool};
pub use error::CoreError;
pub use paths::QuirePaths;
