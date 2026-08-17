//! Core data types for export.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A single exported message — one line in `messages.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageRecord {
    /// Telegram message ID (per-chat counter, 1..N).
    pub id: i32,
    /// RFC3339 timestamp.
    pub date: String,
    /// Unix timestamp (seconds).
    pub date_unix: i64,
    /// Sender peer ID (bare, without auth).
    pub from_id: Option<i64>,
    /// Sender display name (if in cache).
    pub from_name: Option<String>,
    /// Sender @username (if any).
    pub from_username: Option<String>,
    /// Chat peer ID where the message was sent.
    pub peer_id: i64,
    /// Text / caption (empty for media-only).
    pub text: String,
    /// Replied-to message ID.
    pub reply_to: Option<i32>,
    /// Forward header (debug).
    pub fwd_from: Option<String>,
    /// View count (channels).
    pub views: Option<i32>,
    /// Forward count.
    pub forwards: Option<i32>,
    /// Album group ID (if part of media group).
    pub grouped_id: Option<i64>,
    /// Via bot ID (inline).
    pub via_bot_id: Option<i64>,
    /// Edit timestamp (RFC3339).
    pub edit_date: Option<String>,
    /// Media metadata (ID only, no download).
    pub media: Option<MediaInfo>,
    /// Formatting entities (debug).
    pub entities: Option<Vec<String>>,
}

/// Media metadata — ID + type, no bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    /// Kind: photo, document, sticker, poll, etc.
    pub kind: String,
    /// Telegram file/photo ID (if applicable).
    pub id: Option<i64>,
    /// MIME type (documents).
    pub mime_type: Option<String>,
    /// Original file name (documents).
    pub file_name: Option<String>,
    /// File size in bytes.
    pub size: Option<usize>,
    /// Extra: poll question, contact name, geo, etc.
    pub extra: Option<String>,
}

/// Resume state — persisted to `state.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportState {
    /// Last exported message ID.
    pub last_id: i32,
    /// Total messages exported so far.
    pub total_exported: usize,
    /// When the export started (RFC3339).
    pub started_at: String,
    /// Last update (RFC3339).
    pub last_updated: String,
}

impl ExportState {
    /// Create a new state.
    pub fn new(last_id: i32, total: usize, started_at: DateTime<Utc>) -> Self {
        let now = Utc::now().to_rfc3339();
        Self {
            last_id,
            total_exported: total,
            started_at: started_at.to_rfc3339(),
            last_updated: now,
        }
    }

    /// Update the state after a batch.
    pub fn update(&mut self, last_id: i32, total: usize) {
        self.last_id = last_id;
        self.total_exported = total;
        self.last_updated = Utc::now().to_rfc3339();
    }
}
