use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

// Keep the directory inode locked for the lifetime of every process. A waiter
// that opened the old directory before a restore must retry on the new inode.
pub fn lock(dir: &Path, exclusive: bool) -> Result<File> {
    let file = File::open(dir)?;
    if exclusive {
        file.try_lock().context("stop tkid before restore")?;
    } else {
        file.try_lock_shared().context("restore in progress")?;
    }
    let current = fs::metadata(dir)?;
    let held = file.metadata()?;
    ensure!(
        (current.dev(), current.ino()) == (held.dev(), held.ino()),
        "data directory changed"
    );
    Ok(file)
}

fn checksum(file: &mut File) -> Result<String> {
    file.rewind()?;
    let mut hash = openssl::sha::Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    file.rewind()?;
    Ok(hash.finish().iter().map(|b| format!("{b:02x}")).collect())
}

fn check(dir: &Path, issuer: &str) -> Result<()> {
    let db = Connection::open_with_flags(dir.join("tkid.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    let ok: String = db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    ensure!(ok == "ok", "database integrity check failed");
    ensure!(
        !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "foreign key check failed"
    );
    let saved: String = db.query_row("SELECT issuer FROM instance_state", [], |r| r.get(0))?;
    ensure!(issuer == saved, "issuer mismatch");
    Ok(())
}

async fn key_files(db: &mut SqliteConnection, c: &Config, root: &[u8]) -> Result<Vec<String>> {
    let mut files = vec![];
    keys::active(db).await?;
    for row in sqlx::query("SELECT kid,jwk FROM signing_keys WHERE removed IS NULL")
        .fetch_all(db)
        .await?
    {
        let kid: &str = row.get("kid");
        let key = keys::read(c, root, kid)
            .context("cannot decrypt signing key")?
            .rsa()?;
        let jwk: Value = serde_json::from_str(row.get("jwk"))?;
        ensure!(
            jwk["kid"] == kid
                && jwk["n"] == B64.encode(key.n().to_vec())
                && jwk["e"] == B64.encode(key.e().to_vec()),
            "signing key mismatch"
        );
        files.push(format!("{kid}.enc"));
    }
    ensure!(!files.is_empty());
    Ok(files)
}

fn sidecar(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sha256");
    name.into()
}

// The caller holds BEGIN IMMEDIATE against key rotation and theme publication.
// Use a separate read connection so sqlite3_backup can read the WAL snapshot.
pub async fn create(db: &mut SqliteConnection, c: &Config, root: &[u8], dest: &Path) -> Result<()> {
    fs::create_dir_all(dest)?;
    let stage = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(dest)?;
    let copy = stage.path().join("tkid.db");
    let source =
        Connection::open_with_flags(c.data_dir.join("tkid.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.backup(MAIN_DB, &copy, None::<fn(rusqlite::backup::Progress)>)?;
    check(stage.path(), &c.issuer)?;
    let stamp: String =
        source.query_row("SELECT strftime('%Y%m%dT%H%M%SZ','now')", [], |r| r.get(0))?;
    let name = format!("tkid-{stamp}-{}.tar", uuid::Uuid::new_v4());
    let path = dest.join(&name);
    let mut file = tempfile::NamedTempFile::new_in(dest)?;
    let mut archive = tar::Builder::new(file.as_file_mut());
    archive.append_path_with_name(copy, "tkid.db")?;
    for name in key_files(db, c, root).await? {
        let src = c.data_dir.join(&name);
        ensure!(src.symlink_metadata()?.is_file());
        archive.append_path_with_name(src, name)?;
    }
    archive.into_inner()?.sync_all()?;
    let digest = checksum(file.as_file_mut())?;
    file.persist_noclobber(&path)?;
    let mut sums = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(sidecar(&path))?;
    writeln!(sums, "{digest}  {name}")?;
    sums.sync_all()?;
    eprintln!("경고: 루트 키는 백업에 포함되지 않습니다. 별도로 보관하세요.");
    println!("{}", path.display());
    Ok(())
}

fn extract(path: &Path, stage: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    let expected = fs::read_to_string(sidecar(path))?;
    ensure!(
        expected.split_whitespace().next() == Some(checksum(&mut file)?.as_str()),
        "SHA-256 mismatch"
    );
    for entry in tar::Archive::new(file).entries()? {
        let mut e = entry?;
        let name = String::from_utf8(e.path_bytes().into_owned())?;
        ensure!(e.header().entry_type() == tar::EntryType::Regular);
        if name != "tkid.db" {
            let id = uuid::Uuid::parse_str(name.strip_suffix(".enc").context("unexpected file")?)?;
            ensure!(name == format!("{id}.enc") && e.size() <= 65536);
        }
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(stage.join(name))?;
        ensure!(std::io::copy(&mut e, &mut out)? == e.size());
        out.sync_all()?;
    }
    Ok(())
}

pub async fn restore(mut c: Config, root: &[u8], path: &Path) -> Result<()> {
    ensure!(!c.data_dir.is_symlink());
    let live = c.data_dir.canonicalize()?;
    let parent = live.parent().context("invalid directory")?;
    let tmp = tempfile::Builder::new()
        .prefix("tkid-before-restore-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?;
    c.data_dir = tmp.path().to_owned();
    let _stage_lock = lock(tmp.path(), true)?;
    extract(path, tmp.path())?;
    check(tmp.path(), &c.issuer)?;
    let pool = c.db().await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    key_files(&mut tx, &c, root).await?;
    for statement in [
        "DELETE FROM auth_requests",
        "DELETE FROM access_tokens",
        "DELETE FROM authorization_codes",
        "DELETE FROM sessions",
        "DELETE FROM enrollments",
    ] {
        sqlx::query(statement).execute(&mut *tx).await?;
    }
    audit(
        &mut tx,
        "cli",
        "",
        "restore",
        true,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await?;
    tx.commit().await?;
    pool.close().await;
    check(tmp.path(), &c.issuer)?;
    // Both directories stay locked across the exchange. A crash cannot leave
    // the configured path empty. Keep the previous data under the staging name.
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    File::open(tmp.path())?.sync_all()?;
    renameat_with(CWD, tmp.path(), CWD, &live, RenameFlags::EXCHANGE)
        .context("atomic directory exchange failed")?;
    let old = tmp.keep();
    File::open(parent)?.sync_all()?;
    println!("기존 데이터 보관 위치 {}", old.display());
    Ok(())
}
