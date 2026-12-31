mod error;
#[allow(dead_code)] // TODO: remove once Db uses the WAL
mod wal;
pub use error::{Error, Result};
