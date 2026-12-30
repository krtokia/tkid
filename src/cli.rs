use super::*;
use clap::{Args as Options, Parser, Subcommand};
use url::Url;
#[derive(Parser)]
#[command(version)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Command,
}

#[derive(Subcommand)]
pub enum Command {
    Serve,
    Healthcheck,
    #[command(subcommand)]
    Theme(theme::Command),
    Backup {
        path: std::path::PathBuf,
    },
    Restore {
        path: std::path::PathBuf,
    },
    Init(Person),
    #[command(subcommand)]
    User(User),
    #[command(subcommand)]
    Client(Client),
    #[command(subcommand)]
    Key(Key),
}

#[derive(Options)]
pub struct Person {
    login: String,
    email: String,
    #[arg(long)]
    name: Option<String>,
}

#[derive(Subcommand)]
pub enum User {
    Invite(Person),
    Passkeys {
        login: String,
    },
    Enroll {
        login: String,
        #[arg(long)]
        revoke_others: bool,
    },
    List,
    Disable {
        login: String,
    },
    VerifyEmail {
        login: String,
        #[arg(long)]
        evidence: String,
    },
}

#[derive(Subcommand)]
pub enum Client {
    Add {
        id: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        options: Policy,
    },
    Set {
        id: String,
        #[command(flatten)]
        options: Policy,
    },
    RotateSecret {
        id: String,
    },
    /// 앱을 끈다: 새 로그인·토큰 교환·기존 토큰 사용이 모두 막히고 비밀도 폐기된다
    Disable {
        id: String,
    },
    List,
}

#[derive(Options)]
pub struct Policy {
    #[arg(long)]
    redirect: Vec<String>,
    #[arg(long)]
    scope: Option<String>,
    #[arg(long)]
    auth: Option<String>,
    #[arg(long,action=clap::ArgAction::Set)]
    first_party: Option<bool>,
    #[arg(long,action=clap::ArgAction::Set)]
    skip_consent: Option<bool>,
    #[arg(long,action=clap::ArgAction::Set)]
    require_verified: Option<bool>,
    /// 비밀 있는 RP 에 한해 PKCE 를 안 보낸 요청도 받는다(기본 false = 필수)
    #[arg(long,action=clap::ArgAction::Set)]
    pkce_optional: Option<bool>,
}

#[derive(Subcommand)]
pub enum Key {
    Rotate {
        #[arg(long, conflicts_with = "remove")]
        activate: Option<String>,
        #[arg(long)]
        remove: Option<String>,
    },
}

fn validate_uri(uri: &str) -> Result<()> {
    let u = Url::parse(uri)?;
    ensure!(
        uri.is_ascii()
            && !uri.contains(['*', '\\', '#'])
            && !uri.bytes().any(|b| b <= 32 || b == 127)
    );
    let authority = uri
        .split_once("://")
        .context("absolute URI")?
        .1
        .split(['/', '?'])
        .next()
        .unwrap();
    ensure!(!authority.is_empty() && !authority.contains(['@', '%']) && u.host().is_some());
    ensure!(
        u.scheme() == "https"
            || (u.scheme() == "http"
                && u.host_str() == Some("localhost")
                && authority.split(':').next() == Some("localhost")),
        "HTTPS or exact localhost required"
    );
    ensure!(
        !u.query_pairs()
            .any(|(k, _)| matches!(&*k, "state" | "code" | "error" | "iss"))
    );
    Ok(())
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b))
}

async fn enroll(db: &mut SqliteConnection, p: Person, admin: bool) -> Result<String> {
    ensure!(
        identifier(&p.login)
            && p.email.contains('@')
            && p.email.len() <= 254
            && !p.email.chars().any(char::is_whitespace)
    );
    let initialized: bool = sqlx::query_scalar("SELECT initialized FROM instance_state")
        .fetch_one(&mut *db)
        .await?;
    ensure!(initialized != admin, "check initialization status");
    if admin {
        sqlx::query("UPDATE instance_state SET generation=generation+1")
            .execute(&mut *db)
            .await?;
    }
    let email = p.email.to_lowercase();
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE login=? OR email=?)")
            .bind(&p.login)
            .bind(&email)
            .fetch_one(&mut *db)
            .await?;
    ensure!(!exists, "user exists");
    sqlx::query(
        "UPDATE enrollments
         SET expires=0
         WHERE login=? OR email=? OR (admin AND ?)",
    )
    .bind(&p.login)
    .bind(&email)
    .bind(admin)
    .execute(&mut *db)
    .await?;
    let token = random()?;
    sqlx::query(
        "INSERT INTO enrollments(hash,user_id,login,email,name,admin,generation,expires)
         SELECT ?,?,?,?,?,?,generation,?
         FROM instance_state",
    )
    .bind(digest("enroll", &token))
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&p.login)
    .bind(email)
    .bind(p.name.as_ref().unwrap_or(&p.login))
    .bind(admin)
    // 첫 관리자 토큰은 10분, 새 사용자 초대는 7일. 초대는 사람에게 전달하고 기다려야 한다.
    .bind(now() + if admin { 600 } else { 604800 })
    .execute(db)
    .await?;
    Ok(token)
}

async fn policy(db: &mut SqliteConnection, id: &str, o: Policy) -> Result<()> {
    let r = sqlx::query("SELECT * FROM clients WHERE id=?")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let scope = o.scope.unwrap_or_else(|| r.get("scopes"));
    ensure!(
        scope.split_whitespace().any(|s| s == "openid")
            && scope
                .split(' ')
                .all(|s| matches!(s, "openid" | "email" | "profile")),
        "unsupported scope"
    );
    let skip = o.skip_consent.unwrap_or_else(|| r.get("skip_consent"));
    let first = o.first_party.unwrap_or_else(|| r.get("first_party"));
    ensure!(!skip || first, "only first-party clients may skip consent");
    let auth = o.auth.unwrap_or_else(|| r.get("auth"));
    ensure!(
        matches!(auth.as_str(), "client_secret_basic" | "client_secret_post"),
        "unsupported client authentication"
    );
    // 지금 모든 RP 는 비밀이 있다. 공개 클라이언트가 생기면 여기서 막아야 한다.
    let pkce_optional = o.pkce_optional.unwrap_or_else(|| r.get("pkce_optional"));
    sqlx::query(
        "UPDATE clients
         SET auth=?,scopes=?,first_party=?,skip_consent=?,require_verified=?,
         pkce_optional=?,policy=policy+1
         WHERE id=?",
    )
    .bind(auth)
    .bind(scope)
    .bind(first)
    .bind(skip)
    .bind(
        o.require_verified
            .unwrap_or_else(|| r.get("require_verified")),
    )
    .bind(pkce_optional)
    .bind(id)
    .execute(&mut *db)
    .await?;
    if !o.redirect.is_empty() {
        sqlx::query("DELETE FROM client_redirects WHERE client_id=?")
            .bind(id)
            .execute(&mut *db)
            .await?;
        for uri in o.redirect {
            validate_uri(&uri)?;
            sqlx::query("INSERT INTO client_redirects VALUES(?,?)")
                .bind(id)
                .bind(uri)
                .execute(&mut *db)
                .await?;
        }
    }
    Ok(())
}

pub async fn run(args: Args, pool: &SqlitePool, c: &Config, root: &[u8]) -> Result<()> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let db = &mut *tx;
    let mut output = None;
    let rid = uuid::Uuid::new_v4().to_string();
    if matches!(args.cmd, Command::Init(_)) && keys::active(db).await.is_err() {
        keys::publish(db, c, root, true).await?;
    } else {
        keys::read(c, root, &keys::active(db).await?)?;
    }
    // Local OS access remains mandatory. Sensitive changes also need a fresh
    // passkey verification by an active administrator on this instance.
    let sensitive = match &args.cmd {
        Command::Theme(
            theme::Command::Publish { .. } | theme::Command::Rollback | theme::Command::Reset,
        ) => true,
        Command::Client(Client::RotateSecret { .. }) => true,
        Command::Client(Client::Set { options, .. }) => !options.redirect.is_empty(),
        _ => false,
    };
    if sensitive {
        let fresh: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sessions s JOIN users u ON u.id=s.user_id
                 WHERE u.active AND u.admin AND u.generation=s.generation AND s.revoked IS NULL
                 AND s.method='passkey' AND s.auth_time>? AND s.expires>?)",
        )
        .bind(now() - 300)
        .bind(now())
        .fetch_one(&mut *db)
        .await?;
        ensure!(
            fresh,
            "sign in as an administrator with a passkey in the last five minutes"
        );
    }
    let (event, target) = match args.cmd {
        Command::Theme(cmd) => {
            let result = theme::manage(db, cmd).await?;
            if result.0 == "theme-import" {
                output = Some(result.1.clone());
            }
            result
        }
        Command::Healthcheck | Command::Restore { .. } => unreachable!(),
        Command::Backup { path } => {
            backup::create(db, c, root, &path).await?;
            ("backup", String::new())
        }
        Command::Serve => {
            tx.commit().await?;
            return Ok(());
        }
        Command::Init(p) => {
            let login = p.login.clone();
            output = Some(enroll(db, p, true).await?);
            ("init", login)
        }
        Command::User(u) => match u {
            User::Invite(p) => {
                let login = p.login.clone();
                output = Some(enroll(db, p, false).await?);
                ("invite", login)
            }
            User::Passkeys { login } => {
                let uid: String = sqlx::query_scalar("SELECT id FROM users WHERE login=?")
                    .bind(login)
                    .fetch_one(&mut *db)
                    .await?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&passkeys::list(db, &uid).await?)?
                );
                return Ok(());
            }
            User::Enroll {
                login,
                revoke_others,
            } => {
                // A reissue cancels any unfinished enrollment, including its limited session.
                let uid: String =
                    sqlx::query_scalar("SELECT id FROM users WHERE login=? AND active")
                        .bind(&login)
                        .fetch_one(&mut *db)
                        .await?;
                sqlx::query("DELETE FROM sessions WHERE enrollment IN (SELECT hash FROM enrollments WHERE user_id=?)")
                    .bind(&uid).execute(&mut *db).await?;
                sqlx::query("DELETE FROM enrollments WHERE user_id=?")
                    .bind(&uid)
                    .execute(&mut *db)
                    .await?;
                let token = random()?;
                sqlx::query("INSERT INTO enrollments(hash,user_id,login,email,name,admin,generation,expires,existing_user,revoke_others)
                  SELECT ?,u.id,u.login,u.email,u.name,0,i.generation,?,1,? FROM users u,instance_state i WHERE u.id=?")
                  .bind(digest("enroll",&token)).bind(now()+600).bind(revoke_others).bind(uid).execute(&mut *db).await?;
                output = Some(token);
                (
                    if revoke_others {
                        "enroll-replace"
                    } else {
                        "enroll"
                    },
                    login,
                )
            }
            User::List => {
                for r in sqlx::query(
                    "SELECT login,email,active,admin,verified_at IS NOT NULL AS verified
                     FROM users ORDER BY login",
                )
                .fetch_all(db)
                .await?
                {
                    println!(
                        "{} {} active={} admin={} verified={}",
                        r.get::<String, _>("login"),
                        r.get::<String, _>("email"),
                        r.get::<bool, _>("active"),
                        r.get::<bool, _>("admin"),
                        r.get::<bool, _>("verified")
                    );
                }
                return Ok(());
            }
            User::Disable { login } => {
                ensure!(
                    sqlx::query(
                        "UPDATE users
                         SET active=0,generation=generation+1
                         WHERE login=? AND active AND (NOT admin OR (SELECT count(*)
                         FROM users
                         WHERE admin AND active)>1)"
                    )
                    .bind(&login)
                    .execute(&mut *db)
                    .await?
                    .rows_affected()
                        == 1,
                    "unknown, inactive or last admin"
                );
                ("disable", login)
            }
            User::VerifyEmail { login, evidence } => {
                ensure!(!evidence.trim().is_empty());
                ensure!(
                    sqlx::query(
                        "UPDATE users SET verified_at=?,evidence=? WHERE login=? AND active"
                    )
                    .bind(now())
                    .bind(evidence)
                    .bind(&login)
                    .execute(&mut *db)
                    .await?
                    .rows_affected()
                        == 1
                );
                ("verify-email", login)
            }
        },
        Command::Client(client) => match client {
            Client::Add { id, name, options } => {
                ensure!(identifier(&id) && !name.trim().is_empty() && !options.redirect.is_empty());
                let secret = random()?;
                sqlx::query(
                    "INSERT INTO clients(id,name,secret,auth,scopes)
                     VALUES(?,?,?,'client_secret_basic','openid')",
                )
                .bind(&id)
                .bind(name)
                .bind(digest("client", &secret))
                .execute(&mut *db)
                .await?;
                policy(db, &id, options).await?;
                output = Some(secret);
                ("client-add", id)
            }
            Client::List => {
                for r in sqlx::query(
                    "SELECT c.*,uri
                     FROM clients c
                     JOIN client_redirects ON c.id=client_id ORDER BY id",
                )
                .fetch_all(db)
                .await?
                {
                    println!(
                        "{} {} {} {} {} first_party={} skip_consent={} require_verified={} pkce_optional={} active={}",
                        r.get::<String, _>("id"),
                        r.get::<String, _>("name"),
                        r.get::<String, _>("uri"),
                        r.get::<String, _>("auth"),
                        r.get::<String, _>("scopes"),
                        r.get::<bool, _>("first_party"),
                        r.get::<bool, _>("skip_consent"),
                        r.get::<bool, _>("require_verified"),
                        r.get::<bool, _>("pkce_optional"),
                        r.get::<bool, _>("active")
                    );
                }
                return Ok(());
            }
            Client::Set { id, options } => {
                policy(db, &id, options).await?;
                ("client-set", id)
            }
            Client::Disable { id } => {
                ensure!(
                    sqlx::query(
                        "UPDATE clients SET active=0,secret=?,policy=policy+1 WHERE id=? AND active"
                    )
                    .bind(digest("client", &random()?))
                    .bind(&id)
                    .execute(&mut *db)
                    .await?
                    .rows_affected()
                        == 1,
                    "no active client"
                );
                ("client-disable", id)
            }
            Client::RotateSecret { id } => {
                let secret = random()?;
                ensure!(
                    sqlx::query("UPDATE clients SET secret=?,policy=policy+1 WHERE id=?")
                        .bind(digest("client", &secret))
                        .bind(&id)
                        .execute(&mut *db)
                        .await?
                        .rows_affected()
                        == 1
                );
                output = Some(secret);
                ("client-rotate", id)
            }
        },
        Command::Key(Key::Rotate { activate, remove }) => {
            if let Some(kid) = activate {
                keys::read(c, root, &kid)?;
                sqlx::query(
                    "UPDATE signing_keys
                     SET retired=?
                     WHERE activated IS NOT NULL AND retired IS NULL",
                )
                .bind(now())
                .execute(&mut *db)
                .await?;
                ensure!(
                    sqlx::query(
                        "UPDATE signing_keys SET activated=? WHERE kid=? AND activated IS NULL"
                    )
                    .bind(now())
                    .bind(&kid)
                    .execute(&mut *db)
                    .await?
                    .rows_affected()
                        == 1
                );
                ("key-activate", kid)
            } else if let Some(kid) = remove {
                ensure!(
                    sqlx::query(
                        "UPDATE signing_keys
                         SET removed=?
                         WHERE kid=? AND retired<=? AND removed IS NULL"
                    )
                    .bind(now())
                    .bind(&kid)
                    .bind(now() - 600)
                    .execute(&mut *db)
                    .await?
                    .rows_affected()
                        == 1,
                    "retired key needs 10 minutes of overlap"
                );
                ("key-remove", kid)
            } else {
                let kid = keys::publish(db, c, root, false).await?;
                output = Some(kid.clone());
                ("key-publish", kid)
            }
        }
    };
    audit(db, "cli", &target, event, true, &rid).await?;
    tx.commit().await?;
    if event == "key-remove" {
        std::fs::remove_file(c.data_dir.join(format!("{target}.enc")))?;
    }
    if let Some(value) = output {
        println!("{value}");
    }
    Ok(())
}
