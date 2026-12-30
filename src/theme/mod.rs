use super::*;
use crate::web::{App, Browser, Reply, page, session};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
};
use serde::Deserialize;
use std::path::PathBuf;
pub mod editor;
mod schema;
use schema::Theme;

#[derive(clap::Subcommand)]
pub enum Command {
    Validate { dir: PathBuf },
    Import { dir: PathBuf },
    List,
    Publish { id: String },
    Rollback,
    Reset,
}
struct Bundle {
    raw: String,
    theme: Theme,
    image: Vec<u8>,
    font: Vec<u8>,
}
impl Bundle {
    fn checksum(&self) -> [u8; 32] {
        let mut h = openssl::sha::Sha256::new();
        for data in [self.raw.as_bytes(), &self.image, &self.font] {
            h.update(&(data.len() as u64).to_be_bytes());
            h.update(data);
        }
        h.finish()
    }
    fn builtin() -> Result<Self> {
        Ok(Self {
            raw: schema::DEFAULT.into(),
            theme: schema::parse(schema::DEFAULT)?,
            image: vec![],
            font: vec![],
        })
    }
}

async fn load(db: &mut SqliteConnection, id: &str) -> Result<Bundle> {
    if id == "default" {
        return Bundle::builtin();
    }
    ensure!(uuid::Uuid::parse_str(id)?.to_string() == id);
    let r = sqlx::query("SELECT manifest,image,font,checksum FROM themes WHERE id=?")
        .bind(id)
        .fetch_one(db)
        .await?;
    let raw: String = r.try_get("manifest")?;
    let theme = schema::parse(&raw)?;
    let bundle = Bundle {
        raw,
        theme,
        image: r.try_get("image")?,
        font: r.try_get("font")?,
    };
    ensure!(
        bundle.checksum() == r.try_get::<&[u8], _>("checksum")?,
        "damaged theme"
    );
    Ok(bundle)
}

pub fn validate(dir: &std::path::Path) -> Result<()> {
    let b = schema::import(dir)?;
    println!("OK {}", b.theme.name);
    Ok(())
}

async fn insert(db: &mut SqliteConnection, b: Bundle) -> Result<String> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO themes(id,name,manifest,image,font,checksum,created) VALUES(?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&b.theme.name)
    .bind(&b.raw)
    .bind(&b.image)
    .bind(&b.font)
    .bind(b.checksum().as_slice())
    .bind(now())
    .execute(db)
    .await?;
    Ok(id)
}

pub async fn manage(db: &mut SqliteConnection, cmd: Command) -> Result<(&'static str, String)> {
    let (event, id) = match cmd {
        Command::Validate { .. } => unreachable!(),
        Command::Import { dir } => {
            let b = schema::import(&dir)?;
            let id = insert(db, b).await?;
            return Ok(("theme-import", id));
        }
        Command::List => {
            for row in sqlx::query(
                "SELECT id,name,id=theme active FROM
             (SELECT 'default' id,'tkid' name UNION ALL SELECT id,name FROM themes)
             CROSS JOIN (SELECT theme FROM instance_state)",
            )
            .fetch_all(db)
            .await?
            {
                println!(
                    "{} {} {}",
                    row.get::<&str, _>("id"),
                    row.get::<&str, _>("name"),
                    if row.get::<bool, _>("active") {
                        "active"
                    } else {
                        ""
                    }
                );
            }
            return Ok(("theme-list", String::new()));
        }
        Command::Publish { id } => ("theme-publish", id),
        Command::Reset => ("theme-reset", "default".into()),
        Command::Rollback => {
            let previous: Option<String> =
                sqlx::query_scalar("SELECT previous_theme FROM instance_state")
                    .fetch_one(&mut *db)
                    .await?;
            ("theme-rollback", previous.context("no previous theme")?)
        }
    };
    load(db, &id).await?;
    sqlx::query("UPDATE instance_state SET previous_theme=theme,theme=? WHERE theme<>?")
        .bind(&id)
        .bind(&id)
        .execute(db)
        .await?;
    Ok((event, id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    theme: String,
    screen: String,
    mode: String,
}
async fn admin(db: &mut SqliteConnection, b: &Browser) -> Result<bool> {
    Ok(session(db, b).await?.is_some_and(|u| u.get("admin")))
}
pub async fn preview(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Query(q): Query<Preview>,
) -> Reply {
    let mut db = a.pool.acquire().await?;
    if !admin(&mut db, &b).await? {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }
    if !matches!(
        q.screen.as_str(),
        "login" | "enroll" | "consent" | "error" | "account"
    ) || !matches!(q.mode.as_str(), "light" | "dark")
    {
        return Ok(StatusCode::BAD_REQUEST.into_response());
    }
    load(&mut db, &q.theme).await?;
    Ok(page().into_response())
}

async fn active(db: &mut SqliteConnection) -> Result<String> {
    Ok(sqlx::query_scalar("SELECT theme FROM instance_state")
        .fetch_one(db)
        .await?)
}
#[derive(Deserialize)]
pub struct Selection {
    theme: Option<String>,
}
pub async fn settings(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Query(q): Query<Selection>,
) -> Reply {
    let mut db = a.pool.acquire().await?;
    let (id, bundle) = if let Some(id) = q.theme {
        if !admin(&mut db, &b).await? {
            return Ok(StatusCode::FORBIDDEN.into_response());
        }
        let v = load(&mut db, &id).await?;
        (id, v)
    } else {
        let id = active(&mut db).await?;
        match load(&mut db, &id).await {
            Ok(bundle) => (id, bundle),
            Err(_) => ("default".into(), Bundle::builtin()?),
        }
    };
    Ok(Json(json!({"id":id,"copy":bundle.theme.copy,"motion":bundle.theme.motion,"layout":bundle.theme.layout})).into_response())
}

pub async fn asset(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Path((id, kind)): Path<(String, String)>,
) -> Reply {
    let mut db = a.pool.acquire().await?;
    if id != "default" && active(&mut db).await? != id && !admin(&mut db, &b).await? {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }
    let bundle = load(&mut db, &id).await?;
    let (mime, data) = match kind.as_str() {
        "style.css" => ("text/css", css(&id, &bundle.theme)?.into_bytes()),
        "image" if !bundle.image.is_empty() => ("image/png", bundle.image),
        "font" if !bundle.font.is_empty() => ("font/woff2", bundle.font),
        _ => return Ok(StatusCode::NOT_FOUND.into_response()),
    };
    Ok(([("content-type", mime)], data).into_response())
}

fn palette(p: &schema::Palette) -> Result<String> {
    Ok(format!(
        "--background:{};--surface:{};--text:{};--accent:{};--error:{};--focus:{};--mark:{};--button-text:{};",
        p.background,
        p.surface,
        p.text,
        p.accent,
        p.error,
        p.focus,
        p.mark.as_ref().unwrap_or(&p.accent),
        p.foreground()?
    ))
}

fn css(id: &str, t: &Theme) -> Result<String> {
    let b = &t.background;
    let f = &t.typography;
    let l = &t.layout;
    let light = palette(&t.colors.light)?;
    let dark = palette(&t.colors.dark)?;
    let image=match b.kind.as_str(){
        "image"=>format!("url('/themes/{id}/image')"),
        "gradient"=>"linear-gradient(135deg,var(--background),color-mix(in srgb,var(--accent) 24%,var(--background)))".into(),
        _=>"none".into()
    };
    let mut s=format!(":root{{{light}--power:{};--tempo:{};--art:{image};--align:{};--fit:{};--overlay:{}%;--size:{}px;--weight:{};--leading:{};--width:{}px;--padding:min({}px,6vw);--radius:{}px;}}
        :root[data-mode=dark]{{{dark}}}
        @media(prefers-color-scheme:dark){{:root:not([data-mode]){{{dark}}}}}",
        f32::from(t.motion.intensity)/100.,100./f32::from(t.motion.speed),b.align,b.fit,b.overlay,f.size,f.weight,f.leading,l.width,l.padding,l.radius);
    if f.font != "system" {
        s.push_str(&format!("@font-face{{font-family:Theme;src:url('/themes/{id}/font') format('woff2');font-display:swap}}:root{{--font:Theme,system-ui,sans-serif}}"))
    }
    Ok(s)
}
