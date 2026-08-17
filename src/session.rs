//! Session handling — thin wrapper over `grammers_session`.

use std::path::Path;
use std::sync::Arc;

use grammers_session::storages::SqliteSession;

/// Open (or create) a SQLite session at `path`.
pub async fn open_session(path: &Path) -> anyhow::Result<Arc<SqliteSession>> {
    let session = SqliteSession::open(path.to_string_lossy().to_string()).await?;
    Ok(Arc::new(session))
}
