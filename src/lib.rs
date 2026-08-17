//! tg-export — core library
//!
//! Provides Telegram history export with rate-limit awareness,
//! takeout support, and parallel fetching.

pub mod config;
pub mod export;
pub mod session;
pub mod types;

#[cfg(feature = "gui")]
pub mod gui;

pub use config::Config;
pub use export::{ExportProgress, ExportResult, Exporter};
pub use types::{ExportState, MediaInfo, MessageRecord};
