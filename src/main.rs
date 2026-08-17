//! CLI entry — thin wrapper over `tg_export` library.

use std::path::PathBuf;

use tg_export::Config;

fn main() -> anyhow::Result<()> {
    env_logger::init();
    let config = parse_args()?;
    config.validate().map_err(|e| anyhow::anyhow!(e))?;

    // Run export with progress to stdout
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let exporter = tg_export::Exporter::new(config.clone());
    let result = rt.block_on(exporter.run(|p| {
        if p.total % 500 == 0 {
            println!(
                "  ... {} messages (last id={}, date={}) [job {}]",
                p.total, p.last_id, p.last_date, p.job
            );
        }
    }))?;

    println!("\nDone! Exported {} messages in {}.", result.total, result.elapsed);
    println!("  messages: {}", result.output.join("messages.jsonl").display());
    println!("  users:    {}", result.output.join("users.json").display());
    println!("  state:    {}", result.output.join("state.json").display());
    println!("  session:  {} (keep private!)", config.session_file.display());

    Ok(())
}

// ---------------------------------------------------------------------------
// CLI parsing (no clap — keep it light)
// ---------------------------------------------------------------------------

fn parse_args() -> anyhow::Result<Config> {
    let mut cfg = Config::default();
    // Try to load api_id/hash from env or default session
    cfg.session_file = PathBuf::from("tg-export.session");

    let mut iter = std::env::args().skip(1).peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--api-id" => {
                cfg.api_id = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--api-id needs a value"))?
                    .parse()?;
            }
            "--api-hash" => {
                cfg.api_hash = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--api-hash needs a value"))?;
            }
            "--username" | "-u" => {
                let mut v = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--username needs a value"))?;
                if v.starts_with('@') {
                    v = v[1..].to_string();
                }
                cfg.username = v;
            }
            "--output" | "-o" => {
                cfg.output = PathBuf::from(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("--output needs a path"))?,
                );
            }
            "--since" => {
                let v = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--since needs a date"))?;
                cfg.since_date = Some(Config::parse_date(&v).map_err(|e| anyhow::anyhow!(e))?);
            }
            "--since-id" => {
                cfg.since_id = Some(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("--since-id needs an ID"))?
                        .parse()?,
                );
            }
            "--resume" => cfg.resume = true,
            "--limit" => {
                cfg.limit = Some(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("--limit needs a number"))?
                        .parse()?,
                );
            }
            "--delay-ms" => {
                cfg.delay_ms = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--delay-ms needs a number"))?
                    .parse()?;
            }
            "--takeout" => cfg.takeout = true,
            "--jobs" | "-j" => {
                cfg.jobs = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--jobs needs a number"))?
                    .parse()?;
            }
            "--session" => {
                cfg.session_file = PathBuf::from(
                    iter.next()
                        .ok_or_else(|| anyhow::anyhow!("--session needs a path"))?,
                );
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            other => {
                anyhow::bail!("unknown argument: {other} (try --help)");
            }
        }
    }

    // Env fallbacks
    if cfg.api_id == 0 {
        if let Ok(v) = std::env::var("TG_API_ID") {
            cfg.api_id = v.parse().unwrap_or(0);
        }
    }
    if cfg.api_hash.is_empty() {
        if let Ok(v) = std::env::var("TG_API_HASH") {
            cfg.api_hash = v;
        }
    }
    if cfg.username.is_empty() {
        if let Ok(v) = std::env::var("TG_USERNAME") {
            cfg.username = v.trim_start_matches('@').to_string();
        }
    }

    Ok(cfg)
}

fn print_help() {
    eprintln!(
        r#"tg-export — Telegram history exporter

USAGE:
    tg-export --api-id <ID> --api-hash <HASH> --username <NAME> [OPTIONS]
    tg-export --help

REQUIRED:
    --api-id <ID>       Telegram API ID (https://my.telegram.org)
    --api-hash <HASH>   Telegram API hash
    --username <NAME>   Target peer username (without @, e.g. onlyvapebel)

OPTIONS:
    -o, --output <DIR>      Output directory (default: ./export)
        --since <DATE>      Only messages on/after DATE (YYYY-MM-DD or RFC3339)
        --since-id <ID>     Only messages with ID >= ID
        --resume            Resume from state.json
        --limit <N>         Stop after N messages
        --delay-ms <MS>     Delay between batches (default: 200)
        --takeout           Use takeout session (higher limits, needs approval)
    -j, --jobs <N>          Parallel jobs 1..8 (default: 1, 2 is safe)
        --session <PATH>    Session file (default: ./tg-export.session)
    -h, --help              Show this help

ENV:
    TG_API_ID, TG_API_HASH, TG_USERNAME — fallbacks for --api-id etc.

EXAMPLES:
    tg-export --api-id 123 --api-hash abc --username onlyvapebel --since 2024-01-01 -o ./out
    tg-export --api-id 123 --api-hash abc --username onlyvapebel --takeout --jobs 2 -o ./out
    tg-export --api-id 123 --api-hash abc --username onlyvapebel --resume -o ./out
"#
    );
}
