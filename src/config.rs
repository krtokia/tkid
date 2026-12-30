use anyhow::{Result, ensure};
use serde::Deserialize;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
};
use std::{
    env, fs,
    net::{IpAddr, SocketAddr},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    time::Duration,
};
use url::Url;

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub issuer: String,
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    pub root_key_file: PathBuf,
    pub trusted_proxies: Vec<IpAddr>,
    /// 비밀번호 로그인(선택). 패스키보다 약하므로 기본은 꺼짐이다.
    pub password_login: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            issuer: "https://tkid.krtokia.dev".into(),
            listen: SocketAddr::from(([127, 0, 0, 1], 3000)),
            data_dir: "/var/lib/tkid".into(),
            root_key_file: "/etc/tkid/root.key".into(),
            trusted_proxies: vec![],
            password_login: false,
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let mut c: Self = match fs::read_to_string("config.toml") {
            Ok(s) => toml::from_str(&s).map_err(|_| anyhow::anyhow!("invalid config.toml"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.into()),
        };
        for (name, v) in env::vars().filter(|(k, _)| k.starts_with("TKID_")) {
            match name.as_str() {
                "TKID_ISSUER" => c.issuer = v,
                "TKID_LISTEN" => c.listen = v.parse()?,
                "TKID_DATA_DIR" => c.data_dir = v.into(),
                "TKID_ROOT_KEY_FILE" => c.root_key_file = v.into(),
                "TKID_TRUSTED_PROXIES" => {
                    c.trusted_proxies = if v.is_empty() {
                        vec![]
                    } else {
                        v.split(',')
                            .map(|x| x.trim().parse())
                            .collect::<Result<_, _>>()?
                    }
                }
                "TKID_PASSWORD_LOGIN" => {
                    c.password_login = match v.as_str() {
                        "1" | "true" => true,
                        "" | "0" | "false" => false,
                        _ => anyhow::bail!("TKID_PASSWORD_LOGIN must be true or false"),
                    }
                }
                _ => anyhow::bail!("unknown TKID setting"),
            }
        }
        ensure!(
            issuer_ok(&c.issuer),
            "issuer must be a canonical HTTPS origin or http://localhost[:port]"
        );
        Ok(c)
    }
    pub fn root(&self) -> Result<[u8; 32]> {
        let file = self.root_key_file.canonicalize()?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.data_dir)?;
        ensure!(
            !file.starts_with(self.data_dir.canonicalize()?),
            "root key must be outside data directory"
        );
        fs::read(file)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("expected 32 raw bytes in root key file"))
    }
    pub async fn db(&self) -> Result<SqlitePool> {
        let opts = SqliteConnectOptions::new()
            .filename(self.data_dir.join("tkid.db"))
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let db = SqlitePool::connect_with(opts).await?;
        sqlx::migrate!().run(&db).await?;
        sqlx::query("INSERT OR IGNORE INTO instance_state(id,issuer) VALUES(1,?)")
            .bind(&self.issuer)
            .execute(&db)
            .await?;
        let issuer: String = sqlx::query_scalar("SELECT issuer FROM instance_state")
            .fetch_one(&db)
            .await?;
        ensure!(issuer == self.issuer, "issuer mismatch");
        Ok(db)
    }
}

// Delete dependants first. A consumed code must remain available for replay
// detection while its access token could still be presented.
pub async fn prune(pool: &SqlitePool) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let t = crate::now();
    for statement in [
        "DELETE FROM auth_requests WHERE expires<=?",
        "DELETE FROM access_tokens WHERE expires<=?",
        "DELETE FROM authorization_codes WHERE expires<=? AND NOT EXISTS
             (SELECT 1 FROM access_tokens WHERE code=authorization_codes.hash)",
        "DELETE FROM sessions WHERE (expires<=? OR revoked IS NOT NULL)
             AND NOT EXISTS (SELECT 1 FROM auth_requests WHERE session=sessions.hash)
             AND NOT EXISTS (SELECT 1 FROM authorization_codes WHERE session=sessions.hash)",
        "DELETE FROM enrollments WHERE expires<=? AND NOT EXISTS
             (SELECT 1 FROM sessions WHERE enrollment=enrollments.hash)",
        "DELETE FROM audit_events WHERE at < ? - 7776000",
    ] {
        sqlx::query(statement).bind(t).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 운영은 HTTPS 도메인만 받는다. 로컬 개발용으로 정확히 `http://localhost[:포트]`만 예외로 둔다.
/// 브라우저가 localhost 를 안전한 출처로 취급해 패스키와 Secure 쿠키가 동작하기 때문이다.
fn issuer_ok(issuer: &str) -> bool {
    let Ok(u) = Url::parse(issuer) else {
        return false;
    };
    let local = u.scheme() == "http" && u.host_str() == Some("localhost");
    (u.scheme() == "https" || local)
        && u.domain().is_some()
        && u.origin().ascii_serialization() == issuer
}

#[test]
fn issuer_rules() {
    for ok in [
        "https://tkid.krtokia.dev",
        "https://id.example.test:8443",
        "http://localhost:3000",
        "http://localhost",
    ] {
        assert!(issuer_ok(ok), "{ok}");
    }
    for bad in [
        "http://tkid.krtokia.dev",
        "http://127.0.0.1:3000",
        "http://localhost.example.test:3000",
        "https://127.0.0.1",
        "https://tkid.krtokia.dev/",
        "http://localhost:3000/",
        "https://user@tkid.krtokia.dev",
        "localhost:3000",
    ] {
        assert!(!issuer_ok(bad), "{bad}");
    }
}

#[test]
fn parse_config() {
    let c: Config = toml::from_str("trusted_proxies=['::1']").unwrap();
    assert!(c.trusted_proxies[0].is_loopback());
    for s in ["trusted_proxy=[]", "trusted_proxies=['bad']", "listen='no'"] {
        assert!(toml::from_str::<Config>(s).is_err());
    }
}
