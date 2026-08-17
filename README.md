# tg-export

[![CI](https://github.com/BufferUnderflower/tg-export/actions/workflows/ci.yml/badge.svg)](https://github.com/BufferUnderflower/tg-export/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BufferUnderflower/tg-export)](https://github.com/BufferUnderflower/tg-export/releases)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

Fast Telegram history exporter — CLI + GUI. Respects rate limits, supports takeout and parallel fetch. No media download, only IDs.

## Features

- **Rate-limit aware** — 200ms/batch + auto `FLOOD_WAIT` handling
- **Takeout** — higher limits via `account.initTakeoutSession` (needs approval)
- **Parallel** — split ID range into N jobs (2 is safe)
- **Resume** — `state.json` + `messages.jsonl` append
- **GUI** — tiny egui window for API keys, flags, progress
- **Cross-platform** — pure Rust, builds on macOS and Windows via `cargo`

## Install

```bash
# CLI only
cargo install --git https://github.com/BufferUnderflower/tg-export

# With GUI
cargo install --git https://github.com/BufferUnderflower/tg-export --features gui --bin tg-export-gui
```

Or download from [Releases](https://github.com/BufferUnderflower/tg-export/releases).

## Quick start

Get `api_id` and `api_hash` at https://my.telegram.org → API development tools.

### CLI

```bash
# Basic
tg-export --api-id 123 --api-hash abc --username onlyvapebel -o ./out

# With takeout + parallel (approve prompt in Telegram)
tg-export --api-id 123 --api-hash abc --username onlyvapebel --takeout --jobs 2 -o ./out

# Resume
tg-export --api-id 123 --api-hash abc --username onlyvapebel --resume -o ./out

# Filter
tg-export --api-id 123 --api-hash abc --username onlyvapebel --since 2024-01-01 -o ./out
tg-export --api-id 123 --api-hash abc --username onlyvapebel --since-id 12345 --limit 1000 -o ./out

# Env fallbacks
TG_API_ID=123 TG_API_HASH=abc TG_USERNAME=onlyvapebel tg-export -o ./out
```

First run prompts for phone, login code, and 2FA if enabled. Session cached in `tg-export.session`.

### GUI

```bash
tg-export-gui
```

Tiny window: enter API ID/hash, username, output dir, flags (takeout, jobs, since, etc.), hit **Start**. Progress and log shown live. Session cached.

## Output

```
out/
  messages.jsonl  # one JSON per line
  users.json      # id -> {name, username}
  state.json      # {last_id, total_exported, started_at}
```

`messages.jsonl` record:

```json
{"id":123,"date":"2024-03-15T10:30:00+00:00","date_unix":1710498600,"from_id":123,"from_name":"Alice","from_username":"alice","peer_id":1813821665,"text":"hello","reply_to":12344,"media":{"kind":"photo","id":987654321,"size":123456}}
```

Media is **not downloaded** — only `kind` + `id` + metadata.

## Build

```bash
# CLI
cargo build --release

# GUI
cargo build --release --features gui --bin tg-export-gui

# All
cargo build --release --features gui
```

No C deps, no Makefiles — pure `cargo`.

## How it works

- `grammers` (pure Rust MTProto) — `iter_messages` with `offset_id` pagination, 100/batch (server cap)
- `SqliteSession` for auth persistence
- `FLOOD_WAIT` auto-handled (small waits sleep, large waits retry after 30s)
- Takeout via `account.initTakeoutSession` / `FinishTakeoutSession`
- Parallel via ID-range split + `tokio` tasks, merge + dedup + sort

## Security

- Session file (`tg-export.session`) contains auth key — keep private, gitignored
- No secrets logged
- No network beyond Telegram MTProto

## License

MIT OR Apache-2.0
