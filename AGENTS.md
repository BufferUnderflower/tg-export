# AGENTS.md — tg-export

This file guides LLM agents working in this repo.

## Project

`tg-export` — Telegram history exporter (CLI + egui GUI). Pure Rust, `grammers` MTProto, respects rate limits, supports takeout and parallel fetch. No media download, only IDs.

## Structure

```
src/
  lib.rs      # library root
  config.rs   # Config struct + validation
  types.rs    # MessageRecord, MediaInfo, ExportState
  session.rs  # SqliteSession wrapper
  export.rs   # Exporter (single + parallel, takeout, progress)
  main.rs     # CLI entry (arg parsing, calls Exporter)
  gui.rs      # egui App (feature = "gui")
  bin/gui.rs  # GUI binary entry
```

## Build

```bash
cargo check
cargo build --release              # CLI
cargo build --release --features gui --bin tg-export-gui  # GUI
cargo test
```

No Makefiles, no Docker — pure `cargo`. Cross-platform (macOS, Windows, Linux).

## Conventions

- **No shortcuts** — proper error handling (`anyhow`, `thiserror`), no `unwrap` in library code (only in GUI thread spawn where panic is isolated)
- **DRY** — core logic in `export.rs`, shared by CLI and GUI
- **Well-commented** — every public type and function has doc comments
- **Zero leaks** — session file gitignored, no secrets in logs
- **No reasoning in repo** — code and docs are concise, no preambles

## Tasks

- CLI flags map 1:1 to `Config` fields
- GUI mirrors CLI flags as widgets
- Progress via `ExportProgress` callback (CLI prints, GUI updates UI)
- Rate limits: 200ms/batch + `FLOOD_WAIT` handling (30s sleep on large waits)
- Takeout: `account.initTakeoutSession` / `FinishTakeoutSession`
- Parallel: split ID range into N jobs, `tokio` tasks, merge + dedup + sort

## Testing

```bash
cargo test
cargo check --features gui
```

## CI

`.github/workflows/ci.yml` — builds CLI and GUI on macOS and Windows, runs `cargo check` and `cargo test`.

## Skill

See `skills/tg-export/SKILL.md` for LLM skill definition.
