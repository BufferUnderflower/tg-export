//! Core export logic — single and parallel, with takeout support.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use grammers_client::media::Media;
use grammers_client::{Client, SignInError};
use grammers_mtsender::SenderPool;
use grammers_session::storages::SqliteSession;
use tokio::sync::mpsc;

use crate::config::Config;
use crate::session::open_session;
use crate::types::{ExportState, MediaInfo, MessageRecord};

/// Progress update — sent to GUI or CLI.
#[derive(Debug, Clone)]
pub struct ExportProgress {
    /// Total messages exported so far.
    pub total: usize,
    /// Last message ID.
    pub last_id: i32,
    /// Last message date.
    pub last_date: String,
    /// Current job (for parallel).
    pub job: usize,
}

/// Final result.
#[derive(Debug)]
pub struct ExportResult {
    /// Total messages.
    pub total: usize,
    /// Output directory.
    pub output: std::path::PathBuf,
    /// Elapsed.
    pub elapsed: chrono::Duration,
}

/// Main exporter — owns config and handles the full flow.
pub struct Exporter {
    config: Config,
}

impl Exporter {
    /// Create a new exporter.
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    /// Run the export — handles auth, peer resolution, and the actual dump.
    ///
    /// `on_progress` is called every 100 messages (or per job).
    pub async fn run<F>(&self, mut on_progress: F) -> anyhow::Result<ExportResult>
    where
        F: FnMut(ExportProgress) + Send + 'static,
    {
        self.config.validate().map_err(|e| anyhow::anyhow!(e))?;
        std::fs::create_dir_all(&self.config.output)?;

        let started_at = Utc::now();

        // -- Session + client
        let session = open_session(&self.config.session_file).await?;
        let SenderPool { runner, handle, .. } =
            SenderPool::new(Arc::clone(&session), self.config.api_id);
        let client = Client::new(handle.clone());
        tokio::spawn(runner.run());

        // -- Auth (interactive if needed)
        self.ensure_auth(&client).await?;

        let me = client.get_me().await?;
        log::info!(
            "Logged in as {} (@{})",
            me.first_name().unwrap_or("?"),
            me.username().unwrap_or("?")
        );

        // -- Resolve peer
        let resolved = client
            .resolve_username(&self.config.username)
            .await?
            .ok_or_else(|| anyhow::anyhow!("no peer for @{}", self.config.username))?;
        let peer_name = resolved.name().unwrap_or("?").to_string();
        let peer_id_raw = resolved.id().bare_id_unchecked();
        log::info!("Resolved @{peer_name} (id {peer_id_raw})");
        let peer = resolved
            .to_ref()
            .await
            .map_err(|e| anyhow::anyhow!("to_ref: {e}"))?
            .ok_or_else(|| anyhow::anyhow!("peer ref empty"))?;

        // -- Takeout (if requested)
        let takeout_id = if self.config.takeout {
            self.init_takeout(&client).await?
        } else {
            None
        };

        // -- Dispatch to single or parallel
        let total = if self.config.jobs > 1 {
            self.run_parallel(&client, peer, takeout_id, &mut on_progress)
                .await?
        } else {
            self.run_single(&client, peer, takeout_id, &mut on_progress)
                .await?
        };

        // -- Finish takeout
        if let Some(tid) = takeout_id {
            let req = grammers_tl_types::functions::account::FinishTakeoutSession { success: true };
            let _ = client.invoke(&req).await;
            log::info!("Takeout {tid} finished");
        }

        let elapsed = Utc::now().signed_duration_since(started_at);
        Ok(ExportResult {
            total,
            output: self.config.output.clone(),
            elapsed,
        })
    }

    /// Ensure the client is authorized — prompts for phone/code/2FA if needed.
    async fn ensure_auth(&self, client: &Client) -> anyhow::Result<()> {
        if client.is_authorized().await? {
            log::info!("Already authorized (session cached)");
            return Ok(());
        }
        println!("Not authorized — logging in...");
        let phone = prompt("Enter phone (international, e.g. +1234567890): ");
        let token = client
            .request_login_code(&phone, &self.config.api_hash)
            .await?;
        let code = prompt("Enter login code: ");
        match client.sign_in(&token, &code).await {
            Ok(_) => {
                println!("Signed in!");
                Ok(())
            }
            Err(SignInError::PasswordRequired(pw)) => {
                let hint = pw.hint().unwrap_or_default();
                let pwd = prompt(&format!("2FA password (hint: {hint}): "));
                client.check_password(pw, pwd.trim()).await?;
                println!("Signed in with 2FA!");
                Ok(())
            }
            Err(e) => Err(anyhow::anyhow!("sign-in failed: {e}")),
        }
    }

    /// Init takeout session — returns takeout ID if approved.
    async fn init_takeout(&self, client: &Client) -> anyhow::Result<Option<i64>> {
        println!("Requesting takeout session (approve in Telegram)...");
        let req = grammers_tl_types::functions::account::InitTakeoutSession {
            contacts: false,
            message_users: false,
            message_chats: true,
            message_megagroups: true,
            message_channels: true,
            files: false,
            file_max_size: None,
        };
        match client.invoke(&req).await {
            Ok(takeout) => {
                let id = match takeout {
                    grammers_tl_types::enums::account::Takeout::Takeout(t) => t.id,
                };
                println!("Takeout approved! ID: {id}");
                Ok(Some(id))
            }
            Err(e) => {
                let s = format!("{e:?}");
                if s.contains("TAKEOUT") {
                    eprintln!("Takeout not approved: {e:?} — continuing without");
                    Ok(None)
                } else {
                    Err(anyhow::anyhow!("initTakeoutSession: {e:?}"))
                }
            }
        }
    }

    /// Single-threaded export — simple `iter_messages` loop.
    async fn run_single<F>(
        &self,
        client: &Client,
        peer: grammers_session::types::PeerRef,
        _takeout_id: Option<i64>,
        on_progress: &mut F,
    ) -> anyhow::Result<usize>
    where
        F: FnMut(ExportProgress),
    {
        let resume_id = self.load_resume_id();
        let start_id = self.config.since_id.or(resume_id);

        // Prepare output
        let jsonl_path = self.config.output.join("messages.jsonl");
        let is_resume = resume_id.is_some() || jsonl_path.exists();
        let file = OpenOptions::new()
            .create(true)
            .append(is_resume)
            .write(true)
            .truncate(!is_resume)
            .open(&jsonl_path)?;
        let mut writer = BufWriter::new(file);
        let mut users = self.load_users();

        // Build iterator
        let mut iter = client.iter_messages(peer);
        if let Some(id) = start_id {
            iter = iter.offset_id(id);
            log::info!("Resuming from offset_id={id}");
        }
        if let Some(n) = self.config.limit {
            iter = iter.limit(n);
        }

        // Count existing if resuming
        let mut total = if is_resume {
            BufReader::new(File::open(&jsonl_path)?).lines().count()
        } else {
            0
        };
        if is_resume {
            log::info!("Already have {total} messages");
        }

        let started_at = Utc::now();
        let mut last_id: Option<i32> = start_id;
        let mut batch_count = 0usize;

        loop {
            let msg = match iter.next().await {
                Ok(Some(m)) => m,
                Ok(None) => {
                    log::info!("Iter exhausted");
                    break;
                }
                Err(e) => {
                    let s = format!("{e:?}");
                    if s.contains("FloodWait") || s.contains("FLOOD_WAIT") {
                        eprintln!("FloodWait: {e:?} — sleeping 30s");
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        continue;
                    }
                    return Err(anyhow::anyhow!("iter_messages: {e:?}"));
                }
            };

            // Date filter
            if let Some(since) = self.config.since_date {
                if msg.date() < since {
                    log::info!("Reached date before --since, stopping");
                    break;
                }
            }
            if let Some(sid) = self.config.since_id {
                if !self.config.resume && msg.id() < sid {
                    log::info!("Reached id < --since-id, stopping");
                    break;
                }
            }

            // Users
            let from_id = msg.sender_id().map(|id| id.bare_id_unchecked());
            let peer_id = msg.peer_id().bare_id_unchecked();
            if let Some(sid) = from_id {
                if !users.contains_key(&sid) {
                    if let Some(sender) = msg.sender() {
                        users.insert(
                            sid,
                            (
                                sender.name().unwrap_or("?").to_string(),
                                sender.username().map(|s| s.to_string()),
                            ),
                        );
                    }
                }
            }
            let (from_name, from_username) = from_id
                .and_then(|id| users.get(&id))
                .map(|(n, u)| (Some(n.clone()), u.clone()))
                .unwrap_or((None, None));

            let media = msg.media().map(|m| media_info(&m));
            let record = MessageRecord {
                id: msg.id(),
                date: msg.date().to_rfc3339(),
                date_unix: msg.date().timestamp(),
                from_id,
                from_name,
                from_username,
                peer_id,
                text: msg.text().to_string(),
                reply_to: msg.reply_to_message_id(),
                fwd_from: msg.forward_header().map(|h| format!("{h:?}")),
                views: msg.view_count(),
                forwards: msg.forward_count(),
                grouped_id: msg.grouped_id(),
                via_bot_id: msg.via_bot_id(),
                edit_date: msg.edit_date().map(|d| d.to_rfc3339()),
                media,
                entities: msg
                    .fmt_entities()
                    .map(|ents| ents.iter().map(|e| format!("{e:?}")).collect()),
            };

            serde_json::to_writer(&mut writer, &record)?;
            writer.write_all(b"\n")?;
            total += 1;
            last_id = Some(msg.id());
            batch_count += 1;

            if total % 100 == 0 {
                writer.flush()?;
                let state = ExportState::new(msg.id(), total, started_at);
                std::fs::write(
                    self.config.output.join("state.json"),
                    serde_json::to_string_pretty(&state)?,
                )?;
                on_progress(ExportProgress {
                    total,
                    last_id: msg.id(),
                    last_date: msg.date().format("%Y-%m-%d %H:%M:%S").to_string(),
                    job: 0,
                });
            }
            // Per-batch delay (100 per network fetch)
            if batch_count % 100 == 0 {
                tokio::time::sleep(Duration::from_millis(self.config.delay_ms)).await;
            }
            if let Some(n) = self.config.limit {
                if total >= n {
                    log::info!("Reached --limit {n}");
                    break;
                }
            }
        }

        writer.flush()?;
        drop(writer);

        if let Some(id) = last_id {
            let state = ExportState::new(id, total, started_at);
            std::fs::write(
                self.config.output.join("state.json"),
                serde_json::to_string_pretty(&state)?,
            )?;
        }
        self.save_users(&users)?;

        Ok(total)
    }

    /// Parallel export — splits ID range into N jobs.
    async fn run_parallel<F>(
        &self,
        client: &Client,
        peer: grammers_session::types::PeerRef,
        _takeout_id: Option<i64>,
        on_progress: &mut F,
    ) -> anyhow::Result<usize>
    where
        F: FnMut(ExportProgress) + Send + 'static,
    {
        // Get max ID
        let max_id = {
            let mut probe = client.iter_messages(peer);
            probe = probe.limit(1);
            if let Some(m) = probe.next().await? {
                m.id()
            } else {
                return Ok(0);
            }
        };
        let min_id = self.config.since_id.unwrap_or(0);
        log::info!("Max ID {max_id}, splitting into {} jobs", self.config.jobs);

        let chunk = (max_id - min_id) / self.config.jobs as i32;
        let (tx, mut rx) = mpsc::channel::<ExportProgress>(100);

        let mut handles = Vec::new();
        for job_idx in 0..self.config.jobs {
            let client = client.clone();
            let tx = tx.clone();
            let output = self.config.output.clone();
            let delay = self.config.delay_ms;
            let since_date = self.config.since_date;
            let limit = self.config.limit.map(|n| n / self.config.jobs + 1);
            let start = max_id - (job_idx as i32 * chunk);
            let end = if job_idx == self.config.jobs - 1 {
                min_id
            } else {
                max_id - ((job_idx + 1) as i32 * chunk)
            };

            let handle = tokio::spawn(async move {
                let mut iter = client.iter_messages(peer);
                iter = iter.offset_id(start + 1);
                if let Some(n) = limit {
                    iter = iter.limit(n);
                }
                let tmp = output.join(format!("messages.part{job_idx}.jsonl"));
                let file = OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&tmp)
                    .unwrap();
                let mut writer = BufWriter::new(file);
                let mut count = 0usize;
                let mut batch = 0usize;

                loop {
                    let msg = match iter.next().await {
                        Ok(Some(m)) => m,
                        Ok(None) => break,
                        Err(e) => {
                            let s = format!("{e:?}");
                            if s.contains("FloodWait") {
                                eprintln!("[job {job_idx}] FloodWait — sleep 30s");
                                tokio::time::sleep(Duration::from_secs(30)).await;
                                continue;
                            }
                            eprintln!("[job {job_idx}] error: {e:?}");
                            break;
                        }
                    };
                    if msg.id() <= end {
                        break;
                    }
                    if let Some(since) = since_date {
                        if msg.date() < since {
                            break;
                        }
                    }
                    let rec = serde_json::json!({
                        "id": msg.id(),
                        "date": msg.date().to_rfc3339(),
                        "date_unix": msg.date().timestamp(),
                        "from_id": msg.sender_id().map(|id| id.bare_id_unchecked()),
                        "peer_id": msg.peer_id().bare_id_unchecked(),
                        "text": msg.text().to_string(),
                        "reply_to": msg.reply_to_message_id(),
                        "media": msg.media().map(|m| serde_json::to_value(media_info(&m)).unwrap()),
                    });
                    serde_json::to_writer(&mut writer, &rec).unwrap();
                    writer.write_all(b"\n").unwrap();
                    count += 1;
                    batch += 1;
                    if batch % 100 == 0 {
                        writer.flush().unwrap();
                        let _ = tx
                            .send(ExportProgress {
                                total: count,
                                last_id: msg.id(),
                                last_date: msg.date().format("%Y-%m-%d").to_string(),
                                job: job_idx,
                            })
                            .await;
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                    }
                    if let Some(n) = limit {
                        if count >= n {
                            break;
                        }
                    }
                }
                writer.flush().unwrap();
                log::info!("[job {job_idx}] done: {count} (range {end}..{start})");
                count
            });
            handles.push(handle);
        }
        drop(tx);

        // Progress forwarding — run inline without requiring Send on F
        // Collect progress in background via channel, forward in main task
        let mut total = 0usize;
        // Use try_recv loop while waiting for handles
        let mut progress_handle = tokio::spawn(async move {
            let mut pending = Vec::new();
            while let Some(p) = rx.recv().await {
                pending.push(p);
            }
            pending
        });

        for h in handles {
            total += h.await?;
        }
        // Drain any remaining progress
        if let Ok(pending) = progress_handle.await {
            for p in pending {
                on_progress(p);
            }
        }

        // Merge parts
        let main_path = self.config.output.join("messages.jsonl");
        let mut all: Vec<serde_json::Value> = Vec::new();
        for job_idx in 0..self.config.jobs {
            let part = self.config.output.join(format!("messages.part{job_idx}.jsonl"));
            if part.exists() {
                for line in BufReader::new(File::open(&part)?).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str(&line) {
                        all.push(v);
                    }
                }
                std::fs::remove_file(&part).ok();
            }
        }
        // Merge with existing if resuming
        if main_path.exists() {
            for line in BufReader::new(File::open(&main_path)?).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line) {
                    all.push(v);
                }
            }
        }
        all.sort_by(|a, b| {
            let ai = a.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let bi = b.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            bi.cmp(&ai)
        });
        // Dedup
        let mut seen = HashSet::new();
        all.retain(|v| {
            let id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
            seen.insert(id)
        });

        let out = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&main_path)?;
        let mut writer = BufWriter::new(out);
        for rec in &all {
            serde_json::to_writer(&mut writer, rec)?;
            writer.write_all(b"\n")?;
        }
        writer.flush()?;

        let state = ExportState::new(
            all.first()
                .and_then(|v| v.get("id").and_then(|x| x.as_i64()))
                .unwrap_or(0) as i32,
            all.len(),
            Utc::now(),
        );
        std::fs::write(
            self.config.output.join("state.json"),
            serde_json::to_string_pretty(&state)?,
        )?;

        Ok(all.len())
    }

    fn load_resume_id(&self) -> Option<i32> {
        let p = self.config.output.join("state.json");
        if let Ok(data) = std::fs::read_to_string(&p) {
            if let Ok(s) = serde_json::from_str::<ExportState>(&data) {
                return Some(s.last_id);
            }
        }
        let jsonl = self.config.output.join("messages.jsonl");
        if jsonl.exists() {
            if let Ok(file) = File::open(&jsonl) {
                let mut last = None;
                for line in BufReader::new(file).lines().map_while(Result::ok) {
                    if let Ok(rec) = serde_json::from_str::<crate::types::MessageRecord>(&line) {
                        last = Some(rec.id);
                    }
                }
                return last;
            }
        }
        None
    }

    fn load_users(&self) -> HashMap<i64, (String, Option<String>)> {
        let mut map = HashMap::new();
        let p = self.config.output.join("users.json");
        if let Ok(data) = std::fs::read_to_string(&p) {
            if let Ok(raw) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&data) {
                for (k, v) in raw {
                    if let Ok(id) = k.parse::<i64>() {
                        let name = v
                            .get("name")
                            .and_then(|x| x.as_str())
                            .unwrap_or("?")
                            .to_string();
                        let username = v
                            .get("username")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string());
                        map.insert(id, (name, username));
                    }
                }
            }
        }
        map
    }

    fn save_users(&self, users: &HashMap<i64, (String, Option<String>)>) -> anyhow::Result<()> {
        let json: HashMap<String, serde_json::Value> = users
            .iter()
            .map(|(id, (name, username))| {
                let mut m = serde_json::Map::new();
                m.insert("name".into(), serde_json::Value::String(name.clone()));
                if let Some(u) = username {
                    m.insert("username".into(), serde_json::Value::String(u.clone()));
                }
                (id.to_string(), serde_json::Value::Object(m))
            })
            .collect();
        std::fs::write(
            self.config.output.join("users.json"),
            serde_json::to_string_pretty(&json)?,
        )?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn prompt(msg: &str) -> String {
    use std::io::{BufRead, Write};
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    out.write_all(msg.as_bytes()).unwrap();
    out.flush().unwrap();
    let stdin = std::io::stdin();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).unwrap();
    line.trim().to_string()
}

fn media_info(media: &Media) -> MediaInfo {
    match media {
        Media::Photo(p) => MediaInfo {
            kind: "photo".into(),
            id: Some(p.id()),
            mime_type: None,
            file_name: None,
            size: p.size(),
            extra: None,
        },
        Media::Document(d) => MediaInfo {
            kind: "document".into(),
            id: Some(d.id()),
            mime_type: d.mime_type().map(|s| s.to_string()),
            file_name: d.name().map(|s| s.to_string()),
            size: d.size(),
            extra: None,
        },
        Media::Sticker(s) => MediaInfo {
            kind: "sticker".into(),
            id: Some(s.document.id()),
            mime_type: s.document.mime_type().map(|s| s.to_string()),
            file_name: None,
            size: s.document.size(),
            extra: Some(s.emoji().to_string()),
        },
        Media::Poll(p) => MediaInfo {
            kind: "poll".into(),
            id: Some(p.raw.id),
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(format!("{:?}", p.raw.question)),
        },
        Media::Contact(c) => MediaInfo {
            kind: "contact".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(format!("{} {}", c.first_name(), c.last_name())),
        },
        Media::Geo(g) => MediaInfo {
            kind: "geo".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(format!("{},{}", g.latitue(), g.longitude())),
        },
        Media::GeoLive(g) => MediaInfo {
            kind: "geo_live".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: g
                .geo
                .as_ref()
                .map(|geo| format!("{},{}", geo.latitue(), geo.longitude())),
        },
        Media::Venue(v) => MediaInfo {
            kind: "venue".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(v.title().to_string()),
        },
        Media::Dice(d) => MediaInfo {
            kind: "dice".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(format!("{}:{}", d.emoji(), d.value())),
        },
        Media::WebPage(w) => MediaInfo {
            kind: "webpage".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: Some(format!("{:?}", w.raw.webpage)),
        },
        _ => MediaInfo {
            kind: "unknown".into(),
            id: None,
            mime_type: None,
            file_name: None,
            size: None,
            extra: None,
        },
    }
}
