//! 선택 기능인 비밀번호 로그인. 설정(`password_login`)을 켠 인스턴스에서만 동작한다.
//!
//! 비밀번호 세션은 패스키 세션보다 약하게 다룬다. 앱 로그인과 계정 보기는 되지만
//! 패스키 추가·삭제, 비밀번호 변경, 관리 화면은 패스키로 다시 인증해야 한다.
use super::{web::*, *};
use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::SaltString,
};
use axum::{Extension, Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::Deserialize;
use std::sync::LazyLock;

const LABEL: &str = "비밀번호";

/// RFC 9106 §4 의 두 번째 권고안: 64 MiB, 3회, 병렬도 4.
fn hash(password: &str) -> Result<String> {
    let mut salt = [0; 16];
    openssl::rand::rand_bytes(&mut salt)?;
    let salt = SaltString::encode_b64(&salt).map_err(|_| anyhow::anyhow!("salt"))?;
    let params = Params::new(65536, 3, 4, None).map_err(|_| anyhow::anyhow!("params"))?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map_err(|_| anyhow::anyhow!("hash"))?
        .to_string())
}

/// 없는 계정에도 같은 일을 해서 응답 시간으로 계정 유무가 드러나지 않게 한다.
static DUMMY: LazyLock<String> = LazyLock::new(|| hash("없는 계정").unwrap_or_default());

fn verify(stored: Option<&str>, password: &str) -> bool {
    let known = stored.is_some();
    PasswordHash::new(stored.unwrap_or(&DUMMY)).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    }) && known
}

/// 해시는 메모리를 많이 쓰므로 동시에 두 개만 돌린다.
async fn work<T: Send + 'static>(a: &App, f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let _permit = a.hashing.acquire().await?;
    Ok(tokio::task::spawn_blocking(f).await?)
}

/// 계정별 잠금: 연속 5번 틀리면 1분, 그 뒤로 틀릴 때마다 두 배(최대 15분).
fn lock(failures: i64) -> i64 {
    if failures < 5 {
        0
    } else {
        (60i64 << (failures - 5).min(4)).min(900)
    }
}

/// 처리기 안에서 쓰는 ensure. 실패하면 400 으로 끝난다.
macro_rules! require {
    ($cond:expr, $why:literal $(,)?) => {
        if !$cond {
            return Err(anyhow::anyhow!($why).into());
        }
    };
}

#[derive(Deserialize)]
pub struct Attempt {
    login: String,
    password: String,
    flow: Option<String>,
}

pub async fn login(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Attempt>,
) -> Reply {
    require!(a.c.password_login, "disabled");
    require!(p.login.len() <= 128 && p.password.len() <= 512, "length");
    let row = sqlx::query(
        "SELECT u.id,w.hash,w.failures,w.failed
         FROM users u
         JOIN passwords w ON w.user_id=u.id
         WHERE u.login=? AND u.active",
    )
    .bind(&p.login)
    .fetch_optional(&a.pool)
    .await?;
    if let Some(r) = &row {
        let wait =
            lock(r.get("failures")) - (now() - r.get::<Option<i64>, _>("failed").unwrap_or(0));
        if wait > 0 {
            return Ok((
                StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", wait.to_string())],
            )
                .into_response());
        }
    }
    let stored = row.as_ref().map(|r| r.get::<String, _>("hash"));
    let password = p.password;
    let ok = work(&a, move || verify(stored.as_deref(), &password)).await?;
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(uid) = row.as_ref().map(|r| r.get::<&str, _>("id")) else {
        return Err(anyhow::anyhow!("credentials").into());
    };
    if !ok {
        sqlx::query("UPDATE passwords SET failures=failures+1,failed=? WHERE user_id=?")
            .bind(now())
            .bind(uid)
            .execute(&mut *tx)
            .await?;
        // 본인이 계정 페이지에서 실패한 시도를 볼 수 있게 계정 앞으로 남긴다.
        audit_with(&mut tx, uid, uid, "login", false, &b.rid, Some(LABEL)).await?;
        tx.commit().await?;
        return Err(anyhow::anyhow!("credentials").into());
    }
    sqlx::query("UPDATE passwords SET failures=0,failed=NULL WHERE user_id=?")
        .bind(uid)
        .execute(&mut *tx)
        .await?;
    let raw = passkeys::sign_in(&mut tx, &b, uid, "password", p.flow.as_deref()).await?;
    audit_with(&mut tx, uid, uid, "login", true, &b.rid, Some(LABEL)).await?;
    tx.commit().await?;
    Ok(passkeys::response(&raw))
}

/// 비밀번호로 들어온 세션을 끊는다(`keep` 은 남긴다). 비밀번호를 바꾸거나 없앨 때 쓴다.
async fn sign_out(db: &mut SqliteConnection, uid: &str, keep: &str) -> Result<()> {
    sqlx::query(
        "UPDATE sessions SET revoked=?
         WHERE user_id=? AND method='password' AND revoked IS NULL AND hash<>?",
    )
    .bind(now())
    .bind(uid)
    .bind(keep)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Choice {
    password: String,
    current: Option<String>,
}

pub async fn set(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Choice>,
) -> Reply {
    require!(a.c.password_login, "disabled");
    let n = p.password.chars().count();
    require!((12..=128).contains(&n), "length");
    let user = {
        let mut db = a.pool.acquire().await?;
        session(&mut db, &b).await?.context("login")?
    };
    let uid: &str = user.get("id");
    require!(
        p.password.to_lowercase() != user.get::<&str, _>("login").to_lowercase(),
        "same as login"
    );
    if !passkeys::recent(&user) {
        // 패스키가 없는 계정만 비밀번호 세션에서 바꿀 수 있고, 지금 비밀번호를 대야 한다.
        let mut db = a.pool.acquire().await?;
        require!(passkeys::keyless(&mut db, uid).await?, "reauthenticate");
        let row = sqlx::query("SELECT hash,failures,failed FROM passwords WHERE user_id=?")
            .bind(uid)
            .fetch_one(&mut *db)
            .await?;
        let wait =
            lock(row.get("failures")) - (now() - row.get::<Option<i64>, _>("failed").unwrap_or(0));
        if wait > 0 {
            return Ok((
                StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", wait.to_string())],
            )
                .into_response());
        }
        let (stored, current) = (row.get::<String, _>("hash"), p.current.unwrap_or_default());
        require!(current.len() <= 512, "length");
        if !work(&a, move || verify(Some(&stored), &current)).await? {
            sqlx::query("UPDATE passwords SET failures=failures+1,failed=? WHERE user_id=?")
                .bind(now())
                .bind(uid)
                .execute(&mut *db)
                .await?;
            audit(&mut db, uid, uid, "password-set", false, &b.rid).await?;
            return Err(anyhow::anyhow!("credentials").into());
        }
    }
    let password = p.password;
    let hashed = work(&a, move || hash(&password)).await??;
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO passwords(user_id,hash,changed) VALUES(?,?,?)
         ON CONFLICT(user_id) DO UPDATE
         SET hash=excluded.hash,changed=excluded.changed,failures=0,failed=NULL",
    )
    .bind(uid)
    .bind(hashed)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    sign_out(&mut tx, uid, &b.sid).await?;
    audit(&mut tx, uid, uid, "password-set", true, &b.rid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})).into_response())
}

/// 초대 토큰으로 패스키 대신 비밀번호를 정해 등록을 마친다. 패스키를 쓸 수 없는 사람을 위한
/// 길이다. 관리자 계정과 "다른 패스키 폐기" 재등록에는 쓰지 못한다.
pub async fn enroll(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Choice>,
) -> Reply {
    require!(a.c.password_login, "disabled");
    require!((12..=128).contains(&p.password.chars().count()), "length");
    let allowed = |r: &sqlx::sqlite::SqliteRow| {
        !r.get::<bool, _>("self_service")
            && !r.get::<bool, _>("admin")
            && !r.get::<bool, _>("revoke_others")
            && p.password.to_lowercase() != r.get::<&str, _>("login").to_lowercase()
    };
    {
        let mut db = a.pool.acquire().await?;
        require!(
            allowed(&passkeys::enrollment(&mut db, &b).await?),
            "enrollment"
        );
    }
    let password = p.password.clone();
    let hashed = work(&a, move || hash(&password)).await??;
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let r = passkeys::enrollment(&mut tx, &b).await?;
    require!(allowed(&r), "enrollment");
    let uid: &str = r.get("user_id");
    // 재등록 토큰에는 관리자 표시가 없으므로 계정 쪽을 본다.
    let admin: Option<bool> = sqlx::query_scalar("SELECT admin FROM users WHERE id=?")
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?;
    require!(admin != Some(true), "administrator");
    if !r.get::<bool, _>("existing_user") {
        sqlx::query("INSERT INTO users(id,login,email,name,admin) VALUES(?,?,?,?,0)")
            .bind(uid)
            .bind(r.get::<&str, _>("login"))
            .bind(r.get::<&str, _>("email"))
            .bind(r.get::<&str, _>("name"))
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO passwords(user_id,hash,changed) VALUES(?,?,?)
         ON CONFLICT(user_id) DO UPDATE
         SET hash=excluded.hash,changed=excluded.changed,failures=0,failed=NULL",
    )
    .bind(uid)
    .bind(hashed)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    sign_out(&mut tx, uid, "").await?;
    passkeys::revoke(&mut tx, &b).await?;
    audit(&mut tx, uid, uid, "password-set", true, &b.rid).await?;
    tx.commit().await?;
    Ok(passkeys::response(""))
}

/// 기능을 꺼 둔 인스턴스에서도 남은 비밀번호를 지울 수는 있다.
pub async fn remove(State(a): State<App>, Extension(b): Extension<Browser>) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let user = session(&mut tx, &b).await?.context("login")?;
    require!(passkeys::recent(&user), "reauthenticate");
    let uid: &str = user.get("id");
    sqlx::query("DELETE FROM passwords WHERE user_id=? RETURNING user_id")
        .bind(uid)
        .fetch_one(&mut *tx)
        .await?;
    sign_out(&mut tx, uid, "").await?;
    audit(&mut tx, uid, uid, "password-remove", true, &b.rid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password_hash_is_argon2id_and_verifies_only_the_same_password() {
        let h = hash("correct horse battery staple").unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=65536,t=3,p=4$"));
        assert!(verify(Some(&h), "correct horse battery staple"));
        assert!(!verify(Some(&h), "correct horse battery stapl"));
        assert!(!verify(None, "없는 계정"));
    }
    #[test]
    fn account_lock_starts_after_five_failures_and_is_capped() {
        assert_eq!([0, 4, 5, 6, 9, 50].map(lock), [0, 0, 60, 120, 900, 900]);
    }
}
