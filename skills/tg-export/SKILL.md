---
name: tg-export
description: Export Telegram group/channel history via MTProto (grammers). CLI + GUI, rate-limit aware, takeout + parallel.
---

# tg-export skill

Use when the user wants to export Telegram history, dump a group, or work with `tg-export`.

## When to use

- "export telegram group"
- "dump @onlyvapebel"
- "telegram history"
- "tg-export"

## What it does

- Resolves peer by username, paginates `messages.getHistory` (100/batch)
- Respects rate limits (200ms/batch + FLOOD_WAIT)
- Optional takeout (`--takeout`) and parallel (`--jobs 2`)
- Writes `messages.jsonl`, `users.json`, `state.json` — media IDs only, no download
- Session cached in `tg-export.session`

## CLI

```bash
tg-export --api-id <ID> --api-hash <HASH> --username <NAME> -o ./out
tg-export --api-id <ID> --api-hash <HASH> --username <NAME> --takeout --jobs 2 -o ./out
tg-export --api-id <ID> --api-hash <HASH> --username <NAME> --resume -o ./out
```

Env: `TG_API_ID`, `TG_API_HASH`, `TG_USERNAME`.

## GUI

```bash
tg-export-gui
# or
cargo run --features gui --bin tg-export-gui
```

Enter API ID/hash, username, output, flags, hit Start.

## Build

```bash
cargo build --release
cargo build --release --features gui --bin tg-export-gui
```

## Output

`messages.jsonl` — one JSON per line with `id`, `date`, `from_id`, `text`, `media` (ID only).

## Security

Keep `tg-export.session` private (gitignored). No secrets logged.
