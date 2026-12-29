use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use schema::MIB;
use std::io::Read;
use tokio::sync::Semaphore;

pub async fn list(State(a): State<App>) -> Reply {
    let rows = sqlx::query("SELECT id,name,created,id=theme active, id IS previous_theme previous
        FROM (SELECT 'default' id,'tkid' name,0 created UNION ALL SELECT id,name,created FROM themes)
        CROSS JOIN (SELECT theme,previous_theme FROM instance_state) ORDER BY created DESC")
        .fetch_all(&a.pool).await?;
    Ok(Json(
        rows.iter()
            .map(|r| {
                json!({
                    "id":r.get::<&str,_>("id"),"name":r.get::<&str,_>("name"),
                    "created":r.get::<i64,_>("created"),"active":r.get::<bool,_>("active"),
                    "previous":r.get::<bool,_>("previous")
                })
            })
            .collect::<Vec<_>>(),
    )
    .into_response())
}

pub async fn read(State(a): State<App>, Path(id): Path<String>) -> Reply {
    let mut db = a.pool.acquire().await?;
    Ok(Json(load(&mut db, &id).await?.theme).into_response())
}

fn append(tar: &mut tar::Builder<Vec<u8>>, path: &str, bytes: &[u8]) -> Result<()> {
    let mut header = tar::Header::new_ustar();
    header.set_mode(0o644);
    header.set_size(bytes.len() as u64);
    tar.append_data(&mut header, path, bytes)?;
    Ok(())
}
pub async fn export(State(a): State<App>, Path(id): Path<String>) -> Reply {
    let mut db = a.pool.acquire().await?;
    let b = load(&mut db, &id).await?;
    let mut tar = tar::Builder::new(Vec::new());
    append(&mut tar, "theme.toml", b.raw.as_bytes())?;
    if let Some(name) = b.theme.background.image {
        append(&mut tar, &format!("assets/{name}"), &b.image)?;
    }
    if !b.font.is_empty() {
        append(
            &mut tar,
            &format!("assets/{}", b.theme.typography.font),
            &b.font,
        )?;
    }
    Ok((
        [
            ("content-type", "application/x-tar"),
            ("content-disposition", "attachment; filename=theme.tar"),
        ],
        tar.into_inner()?,
    )
        .into_response())
}

// Never extract paths to disk. Match regular files to the manifest exactly.
fn unpack(data: &[u8]) -> Result<Bundle> {
    let mut files = std::collections::HashMap::new();
    let mut archive = tar::Archive::new(data);
    for entry in archive.entries()?.raw(true) {
        let mut entry = entry?;
        ensure!(files.len() < 3 && entry.header().entry_type().is_file());
        let name = String::from_utf8(entry.path_bytes().to_vec())?;
        let mut bytes = vec![];
        ensure!(
            entry.size()
                <= if name == "theme.toml" {
                    65536
                } else {
                    6 * MIB as u64
                }
        );
        entry.read_to_end(&mut bytes)?;
        ensure!(files.insert(name, bytes).is_none());
    }
    let raw = String::from_utf8(files.remove("theme.toml").context("manifest")?)?;
    let theme = schema::parse(&raw)?;
    let mut take = |key: &str| files.remove(&format!("assets/{key}")).context("asset");
    let image = match &theme.background.image {
        Some(key) => schema::picture(&take(key)?)?,
        None => vec![],
    };
    let font = if theme.typography.font != "system" {
        let data = take(&theme.typography.font)?;
        schema::font(&data)?;
        data
    } else {
        vec![]
    };
    ensure!(files.is_empty());
    Ok(Bundle {
        raw,
        theme,
        image,
        font,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Change {
    Save {
        base: String,
        theme: Box<Theme>,
        image: Option<String>,
        font: Option<String>,
    },
    Upload {
        kind: String,
        data: String,
    },
    Import {
        data: String,
    },
    Publish {
        id: String,
    },
    Rollback,
    Reset,
    Delete {
        id: String,
    },
}

fn draft(
    base: Bundle,
    theme: Theme,
    image: Option<String>,
    font: Option<String>,
) -> Result<Bundle> {
    ensure!(theme.schema_version == 2);
    let raw = toml::to_string(&theme)?;
    ensure!(raw.len() <= 65536);
    let theme = schema::parse(&raw)?;
    let image = match (image, &theme.background.image) {
        (Some(data), Some(_)) => schema::picture(&STANDARD.decode(data)?)?,
        (None, Some(_)) => {
            ensure!(!base.image.is_empty());
            base.image
        }
        (None, None) => vec![],
        _ => anyhow::bail!("unused image"),
    };
    let font = match (font, theme.typography.font.as_str()) {
        (None, "system") => vec![],
        (Some(_), "system") => anyhow::bail!("unused font"),
        (Some(data), _) => {
            let bytes = STANDARD.decode(data)?;
            schema::font(&bytes)?;
            bytes
        }
        (None, _) => {
            ensure!(!base.font.is_empty());
            base.font
        }
    };
    ensure!(theme.background.image.as_ref() != Some(&theme.typography.font) || font.is_empty());
    Ok(Bundle {
        raw,
        theme,
        image,
        font,
    })
}

// Bound concurrent decoders. Never hold a SQLite write lock during image/font decoding.
static DECODERS: Semaphore = Semaphore::const_new(2);
async fn decode<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let permit = DECODERS.try_acquire()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await?
}
pub async fn change(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(change): Json<Change>,
) -> Reply {
    enum Ready {
        Activate(Command),
        Delete(String),
        Save(Box<Bundle>),
        Upload((&'static str, Vec<u8>)),
    }
    let ready = match change {
        Change::Save {
            base,
            theme,
            image,
            font,
        } => {
            let mut db = a.pool.acquire().await?;
            let source = load(&mut db, &base).await?;
            drop(db);
            Ready::Save(Box::new(
                decode(move || draft(source, *theme, image, font)).await?,
            ))
        }
        Change::Import { data } => Ready::Save(Box::new(
            decode(move || unpack(&STANDARD.decode(data)?)).await?,
        )),
        Change::Upload { kind, data } => Ready::Upload(
            decode(move || {
                let bytes = STANDARD.decode(data)?;
                Ok(match kind.as_str() {
                    "image" => ("image/png", schema::picture(&bytes)?),
                    "font" => {
                        schema::font(&bytes)?;
                        ("font/woff2", bytes)
                    }
                    _ => anyhow::bail!("asset type"),
                })
            })
            .await?,
        ),
        Change::Publish { id } => Ready::Activate(Command::Publish { id }),
        Change::Rollback => Ready::Activate(Command::Rollback),
        Change::Reset => Ready::Activate(Command::Reset),
        Change::Delete { id } => Ready::Delete(id),
    };
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(user) = session(&mut tx, &b).await?.filter(|u| u.get("admin")) else {
        return Ok(StatusCode::FORBIDDEN.into_response());
    };
    let (event, id) = match ready {
        Ready::Activate(cmd) => {
            if !crate::passkeys::recent(&user) {
                return Ok((
                    StatusCode::PRECONDITION_REQUIRED,
                    Json(json!({"error":"reauthenticate"})),
                )
                    .into_response());
            }
            manage(&mut tx, cmd).await?
        }
        Ready::Delete(id) => {
            let result = sqlx::query(
                "DELETE FROM themes WHERE id=? AND NOT EXISTS
        (SELECT 1 FROM instance_state WHERE theme=? OR previous_theme=?)",
            )
            .bind(&id)
            .bind(&id)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
            if result.rows_affected() != 1 {
                return Ok(StatusCode::CONFLICT.into_response());
            }
            ("theme-delete", id)
        }
        Ready::Save(bundle) => ("theme-import", insert(&mut tx, *bundle).await?),
        Ready::Upload((mime, bytes)) => {
            audit(&mut tx, user.get("id"), "", "theme-upload", true, &b.rid).await?;
            tx.commit().await?;
            return Ok(([("content-type", mime)], bytes).into_response());
        }
    };
    audit(&mut tx, user.get("id"), &id, event, true, &b.rid).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})).into_response())
}
