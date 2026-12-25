#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

#[doc(hidden)]
pub mod __private;
mod database;
mod error;

pub use database::{Database, DatabaseName, Session, Transaction};
pub use error::{Error, Result};
pub use futures_core::Stream;
pub use sporm_macros::{DatabaseName, FromRow, database};
/// The database driver, for pool options, custom types, and direct queries.
pub use sqlx;
#[cfg(feature = "mysql")]
pub use sqlx::MySql;
pub use sqlx::Postgres;
