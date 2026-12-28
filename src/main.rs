mod backup;
mod cli;
mod config;
mod keys;
mod oidc;
mod passkeys;
mod theme;
mod web;
use anyhow::{Context, Result, ensure};
use config::Config;
use keys::{digest, random};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

async fn audit(
    db: &mut SqliteConnection,
    actor: &str,
    target: &str,
    event: &str,
    ok: bool,
    rid: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_events(actor,target,event,result,at,request_id) VALUES(?,?,?,?,?,?)",
    )
    .bind(actor)
    .bind(target)
    .bind(event)
    .bind(if ok { "ok" } else { "failed" })
    .bind(now())
    .bind(rid)
    .execute(db)
    .await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    use clap::Parser;
    let args = cli::Args::parse();
    if let cli::Command::Theme(theme::Command::Validate { dir }) = &args.cmd {
        return theme::validate(dir);
    }
    let config = Config::load()?;
    if matches!(args.cmd, cli::Command::Healthcheck) {
        return web::healthcheck(config.listen);
    }
    let root = config.root()?;
    let _lock = backup::lock(
        &config.data_dir,
        matches!(args.cmd, cli::Command::Restore { .. }),
    )?;
    if let cli::Command::Restore { path } = args.cmd {
        return backup::restore(config, &root, &path).await;
    }
    let db = config.db().await?;
    let serve = matches!(args.cmd, cli::Command::Serve);
    cli::run(args, &db, &config, &root).await?;
    if serve {
        web::serve(config, db, root).await?;
    }
    Ok(())
}
