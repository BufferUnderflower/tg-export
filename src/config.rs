//! Export configuration — all knobs for CLI and GUI.

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};

/// Full export configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Telegram API ID (from my.telegram.org).
    pub api_id: i32,
    /// Telegram API hash.
    pub api_hash: String,
    /// Target peer username (without @).
    pub username: String,
    /// Output directory.
    pub output: PathBuf,
    /// Only messages on/after this date.
    pub since_date: Option<DateTime<Utc>>,
    /// Only messages with ID >= this (resume point).
    pub since_id: Option<i32>,
    /// Resume from `state.json` if present.
    pub resume: bool,
    /// Stop after N messages (for testing).
    pub limit: Option<usize>,
    /// Delay between batches (ms). 200 is a good default.
    pub delay_ms: u64,
    /// Use takeout session (higher limits, needs approval).
    pub takeout: bool,
    /// Parallel jobs (1..8). 2 is safe.
    pub jobs: usize,
    /// Session file path.
    pub session_file: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_id: 0,
            api_hash: String::new(),
            username: String::new(),
            output: PathBuf::from("export"),
            since_date: None,
            since_id: None,
            resume: false,
            limit: None,
            delay_ms: 200,
            takeout: false,
            jobs: 1,
            session_file: PathBuf::from("tg-export.session"),
        }
    }
}

impl Config {
    /// Validate the config — returns error string if invalid.
    pub fn validate(&self) -> Result<(), String> {
        if self.api_id == 0 {
            return Err("api_id is required (get it at https://my.telegram.org)".into());
        }
        if self.api_hash.is_empty() {
            return Err("api_hash is required".into());
        }
        if self.username.is_empty() {
            return Err("username is required (e.g. onlyvapebel)".into());
        }
        if self.jobs == 0 || self.jobs > 8 {
            return Err("jobs must be 1..8".into());
        }
        Ok(())
    }

    /// Parse a date string (YYYY-MM-DD or RFC3339) into `DateTime<Utc>`.
    pub fn parse_date(s: &str) -> Result<DateTime<Utc>, String> {
        if let Ok(dt) = s.parse::<DateTime<Utc>>() {
            return Ok(dt);
        }
        if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            return Ok(d.and_hms_opt(0, 0, 0).unwrap().and_utc());
        }
        Err(format!("invalid date: {s} (expected YYYY-MM-DD or RFC3339)"))
    }
}
