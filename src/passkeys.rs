use super::{web::*, *};
use axum::{
    Extension, Json,
    extract::State,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Deserialize;
use webauthn_rs::prelude::*;

enum Ceremony {
    Register(PasskeyRegistration),
    Login {
        state: DiscoverableAuthentication,
        login: Option<String>,
        flow: Option<String>,
    },
}

pub struct Pending {
    expires: i64,
    binding: String,
    sid: String,
    action: Ceremony,
}

fn save(a: &App, b: &Browser, action: Ceremony, options: Value) -> Reply {
    let mut items = a.pending.lock().unwrap();
    items.retain(|_, v| v.expires > now());
    if items.len() >= 1024 || items.values().filter(|v| v.binding == b.binding).count() >= 8 {
        return Ok(axum::http::StatusCode::TOO_MANY_REQUESTS.into_response());
    }
    let id = random()?;
    items.insert(
        id.clone(),
        Pending {
            expires: now() + 120,
            binding: b.binding.clone(),
            sid: b.sid.clone(),
            action,
        },
    );
    Ok(Json(json!({"id":id,"publicKey":options["publicKey"]})).into_response())
}

fn take(a: &App, b: &Browser, id: &str) -> Result<Ceremony> {
    let mut map = a.pending.lock().unwrap();
    let v = map.get(id).context("expired")?;
    ensure!(v.binding == b.binding && v.sid == b.sid && v.expires > now());
    Ok(map.remove(id).unwrap().action)
}

pub(crate) fn response(raw: &str) -> Response {
    let mut r = Json(json!({"ok":true})).into_response();
    set_cookie(&mut r, "tkid", raw);
    r
}

#[derive(Deserialize)]
pub struct Redeem {
    token: String,
}

pub async fn redeem(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Redeem>,
) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let hash = digest("enroll", &p.token);
    let row = sqlx::query(
        "UPDATE enrollments
         SET consumed=?
         WHERE hash=? AND consumed IS NULL AND expires>? AND generation=(SELECT generation
         FROM instance_state)
         RETURNING generation,expires,user_id",
    )
    .bind(now())
    .bind(&hash)
    .bind(now())
    .fetch_one(&mut *tx)
    .await?;
    revoke(&mut tx, &b).await?;
    let raw = random()?;
    sqlx::query(
        "INSERT INTO sessions(hash,enrollment,method,generation,auth_time,touched,expires)
         VALUES(?,?,'enroll',?,?,?,?)",
    )
    .bind(digest("session", &raw))
    .bind(hash)
    .bind(row.get::<i64, _>("generation"))
    .bind(now())
    .bind(now())
    // 토큰을 넣은 브라우저의 등록 세션은 한 시간 안에 끝내야 한다.
    .bind(row.get::<i64, _>("expires").min(now() + 3600))
    .execute(&mut *tx)
    .await?;
    audit(
        &mut tx,
        "browser",
        row.get("user_id"),
        "redeem",
        true,
        &b.rid,
    )
    .await?;
    tx.commit().await?;
    Ok(response(&raw))
}

pub(crate) fn recent(user: &sqlx::sqlite::SqliteRow) -> bool {
    user.get::<&str, _>("method") == "passkey"
        && (0..300).contains(&(now() - user.get::<i64, _>("auth_time")))
}

/// 패스키가 하나도 없는 계정은 비밀번호가 유일한 수단이다. 그런 계정에서는 방금 한
/// 비밀번호 로그인도 재인증으로 쳐서 첫 패스키를 추가할 수 있게 한다.
pub(crate) async fn fresh(
    db: &mut SqliteConnection,
    user: &sqlx::sqlite::SqliteRow,
) -> Result<bool> {
    if recent(user) {
        return Ok(true);
    }
    if user.get::<&str, _>("method") != "password"
        || !(0..300).contains(&(now() - user.get::<i64, _>("auth_time")))
    {
        return Ok(false);
    }
    keyless(db, user.get("id")).await
}

pub(crate) async fn keyless(db: &mut SqliteConnection, uid: &str) -> Result<bool> {
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM passkeys WHERE user_id=?")
        .bind(uid)
        .fetch_one(db)
        .await?;
    Ok(n == 0)
}

pub(crate) async fn enrollment(
    db: &mut SqliteConnection,
    b: &Browser,
) -> Result<sqlx::sqlite::SqliteRow> {
    if let Some(user) = session(db, b).await? {
        ensure!(fresh(db, &user).await?, "reauthenticate");
        return Ok(sqlx::query("SELECT id user_id,login,name,0 admin,1 existing_user,0 revoke_others,1 self_service FROM users WHERE id=?")
            .bind(user.get::<&str,_>("id")).fetch_one(db).await?);
    }
    Ok(sqlx::query(
        "SELECT e.*,0 self_service
         FROM sessions s
         JOIN enrollments e ON e.hash=s.enrollment
         JOIN instance_state i ON i.generation=e.generation
         WHERE s.hash=? AND s.revoked IS NULL AND s.expires>? AND e.expires>? AND
         i.initialized!=e.admin
         AND (NOT e.existing_user OR EXISTS (SELECT 1 FROM users WHERE id=e.user_id AND active))",
    )
    .bind(&b.sid)
    .bind(now())
    .bind(now())
    .fetch_one(db)
    .await?)
}

pub async fn register(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(_): Json<Value>,
) -> Reply {
    let mut db = a.pool.acquire().await?;
    let row = enrollment(&mut db, &b).await?;
    let ids: Vec<Vec<u8>> = sqlx::query_scalar("SELECT credential FROM passkeys WHERE user_id=?")
        .bind(row.get::<&str, _>("user_id"))
        .fetch_all(&mut *db)
        .await?;
    let (opts, state) = a.wa.start_passkey_registration(
        Uuid::parse_str(row.get("user_id"))?,
        row.get("login"),
        row.get("name"),
        Some(ids),
    )?;
    let mut v = serde_json::to_value(opts)?;
    let selection = &mut v["publicKey"]["authenticatorSelection"];
    selection["residentKey"] = json!("required");
    selection["requireResidentKey"] = json!(true);
    save(&a, &b, Ceremony::Register(state), v)
}

#[derive(Deserialize)]
pub struct Finish {
    id: String,
    credential: Value,
}

fn validate(a: &App, v: &Value, kind: &str) -> Result<()> {
    let data: Value = serde_json::from_slice(
        &B64.decode(v["response"]["clientDataJSON"].as_str().context("data")?)?,
    )?;
    ensure!(
        v["type"] == "public-key"
            && v["id"] == v["rawId"]
            && data["origin"] == a.c.issuer
            && data["type"] == kind
            && data.get("crossOrigin").is_none_or(|x| x == false)
            && data.get("topOrigin").is_none()
    );
    Ok(())
}

pub async fn registered(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Finish>,
) -> Reply {
    let Ceremony::Register(state) = take(&a, &b, &p.id)? else {
        return Err(anyhow::anyhow!("purpose").into());
    };
    validate(&a, &p.credential, "webauthn.create")?;
    let reg: RegisterPublicKeyCredential = serde_json::from_value(p.credential)?;
    let key = a.wa.finish_passkey_registration(&reg, &state)?;
    let cred: Credential = key.clone().into();
    if cred.cred_id.as_slice() != reg.raw_id || !cred.user_verified {
        return Err(anyhow::anyhow!("credential").into());
    }
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let r = enrollment(&mut tx, &b).await?;
    let uid: &str = r.get("user_id");
    if r.get::<bool, _>("admin") {
        sqlx::query(
            "UPDATE instance_state
             SET initialized=1
             WHERE initialized=0
             RETURNING id",
        )
        .fetch_one(&mut *tx)
        .await?;
    }
    if !r.get::<bool, _>("existing_user") {
        sqlx::query("INSERT INTO users(id,login,email,name,admin) VALUES(?,?,?,?,?)")
            .bind(uid)
            .bind(r.get::<&str, _>("login"))
            .bind(r.get::<&str, _>("email"))
            .bind(r.get::<&str, _>("name"))
            .bind(r.get::<bool, _>("admin"))
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO passkeys(credential,user_id,data,counter,created)
         VALUES(?,?,?,?,?)",
    )
    .bind(cred.cred_id.as_slice())
    .bind(uid)
    .bind(serde_json::to_string(&key)?)
    .bind(i64::from(cred.counter))
    .bind(now())
    .execute(&mut *tx)
    .await?;
    if r.get::<bool, _>("revoke_others") {
        sqlx::query("DELETE FROM passkeys WHERE user_id=? AND credential<>?")
            .bind(uid)
            .bind(cred.cred_id.as_slice())
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE users SET generation=generation+1 WHERE id=?")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
        audit(&mut tx, uid, uid, "revoke-other-passkeys", true, &b.rid).await?;
    }
    let keep = r.get::<bool, _>("self_service");
    if !keep {
        revoke(&mut tx, &b).await?;
    }
    audit(&mut tx, uid, uid, "register", true, &b.rid).await?;
    tx.commit().await?;
    Ok(if keep {
        Json(json!({"ok":true})).into_response()
    } else {
        response("")
    })
}

pub(crate) async fn revoke(db: &mut SqliteConnection, b: &Browser) -> Result<()> {
    sqlx::query("UPDATE sessions SET revoked=? WHERE hash=? AND revoked IS NULL")
        .bind(now())
        .bind(&b.sid)
        .execute(db)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Start {
    login: Option<String>,
    flow: Option<String>,
}

pub async fn login(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Start>,
) -> Reply {
    if p.login.as_ref().is_some_and(|v| v.len() > 128)
        || p.flow.as_ref().is_some_and(|v| v.len() != 43)
    {
        return Err(anyhow::anyhow!("options").into());
    }
    let (opts, state) = a.wa.start_discoverable_authentication()?;
    let mut v = serde_json::to_value(opts)?;
    if let Some(name) = &p.login {
        // Use the same challenge and descriptor shape for unknown and known logins.
        let ids: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT credential
             FROM passkeys p
             JOIN users u ON u.id=p.user_id
             WHERE u.login=? AND u.active LIMIT 8",
        )
        .bind(name)
        .fetch_all(&a.pool)
        .await?;
        let mut allow = vec![];
        for i in 0..8 {
            let fake = keys::mac(&a.root, &format!("fake:{i}:{name}"))?;
            let bytes = ids.get(i).map_or(fake.as_slice(), Vec::as_slice);
            allow.push(json!({"type":"public-key","id":B64.encode(bytes)}));
        }
        v["publicKey"]["allowCredentials"] = json!(allow);
    }
    save(
        &a,
        &b,
        Ceremony::Login {
            state,
            login: p.login,
            flow: p.flow,
        },
        v,
    )
}

/// 지금 세션을 끊고 새 로그인 세션을 만든다. 진행 중인 앱 로그인이 있으면 이어 붙인다.
pub(crate) async fn sign_in(
    tx: &mut SqliteConnection,
    b: &Browser,
    uid: &str,
    method: &str,
    flow: Option<&str>,
) -> Result<String> {
    revoke(tx, b).await?;
    let raw = random()?;
    let sid = digest("session", &raw);
    sqlx::query(
        "INSERT INTO sessions(hash,user_id,method,generation,auth_time,touched,expires)
         SELECT ?,id,?,generation,?,?,?
         FROM users
         WHERE id=? AND active
         RETURNING hash",
    )
    .bind(&sid)
    .bind(method)
    .bind(now())
    .bind(now())
    .bind(now() + 43200)
    .bind(uid)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(flow) = flow {
        sqlx::query(
            "UPDATE auth_requests
             SET session=?,stage='authenticated'
             WHERE id=? AND binding=? AND stage='login' AND (session IS NULL OR session=?) AND
             expires>?
             RETURNING id",
        )
        .bind(sid)
        .bind(flow)
        .bind(&b.binding)
        .bind(&b.sid)
        .bind(now())
        .fetch_one(&mut *tx)
        .await?;
    }
    Ok(raw)
}

pub async fn authenticated(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Json(p): Json<Finish>,
) -> Reply {
    let Ceremony::Login { state, login, flow } = take(&a, &b, &p.id)? else {
        return Err(anyhow::anyhow!("purpose").into());
    };
    validate(&a, &p.credential, "webauthn.get")?;
    let assertion: PublicKeyCredential = serde_json::from_value(p.credential)?;
    let id = assertion.get_credential_id();
    let r = sqlx::query(
        "SELECT p.data,p.user_id,p.nickname,u.login
         FROM passkeys p
         JOIN users u ON u.id=p.user_id
         WHERE credential=? AND u.active",
    )
    .bind(id)
    .fetch_one(&a.pool)
    .await?;
    let uid: &str = r.get("user_id");
    if let Some(name) = login {
        if name != r.get::<&str, _>("login")
            || assertion
                .get_user_unique_id()
                .is_some_and(|h| Uuid::from_slice(h).ok() != Uuid::parse_str(uid).ok())
        {
            return Err(anyhow::anyhow!("owner").into());
        }
    } else if a
        .wa
        .identify_discoverable_authentication(&assertion)?
        .0
        .to_string()
        != uid
    {
        return Err(anyhow::anyhow!("owner").into());
    }
    let mut key: Passkey = serde_json::from_str(r.get("data"))?;
    let result =
        a.wa.finish_discoverable_authentication_v2(&assertion, state, &key)?;
    if !result.user_verified() {
        return Err(anyhow::anyhow!("user verification").into());
    }
    key.update_credential(&result).context("credential")?;
    let n = i64::from(result.counter());
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "UPDATE passkeys
         SET counter=?,data=?,last_used=?
         WHERE credential=? AND user_id=? AND (counter=0 OR counter<?)
         RETURNING user_id",
    )
    .bind(n)
    .bind(serde_json::to_string(&key)?)
    .bind(now())
    .bind(id)
    .bind(uid)
    .bind(n)
    .fetch_one(&mut *tx)
    .await?;
    let raw = sign_in(&mut tx, &b, uid, "passkey", flow.as_deref()).await?;
    audit_with(
        &mut tx,
        uid,
        uid,
        "login",
        true,
        &b.rid,
        Some(r.get("nickname")),
    )
    .await?;
    tx.commit().await?;
    Ok(response(&raw))
}

pub async fn list(db: &mut SqliteConnection, uid: &str) -> Result<Vec<Value>> {
    Ok(sqlx::query("SELECT credential,nickname,created,last_used FROM passkeys WHERE user_id=? ORDER BY created,rowid")
        .bind(uid).fetch_all(db).await?.iter().map(|r|json!({
            "id":B64.encode(r.get::<&[u8],_>("credential")),
            "name":r.get::<&str,_>("nickname"),
            "created":r.get::<Option<i64>,_>("created"),
            "last_used":r.get::<Option<i64>,_>("last_used")
        })).collect())
}

pub async fn account(State(a): State<App>, Extension(b): Extension<Browser>) -> Reply {
    let mut db = a.pool.acquire().await?;
    let user = session(&mut db, &b).await?.context("login")?;
    let uid: &str = user.get("id");
    let items = list(&mut db, uid).await?;
    // 본인이 허용해 둔 앱. 꺼진 앱과 철회한 동의는 뺀다.
    let apps: Vec<Value> = sqlx::query(
        "SELECT c.id,c.name,n.scopes,n.granted
         FROM consents n
         JOIN clients c ON c.id=n.client_id
         WHERE n.user_id=? AND n.revoked IS NULL AND c.active
         ORDER BY n.granted DESC,c.id
         LIMIT 100",
    )
    .bind(uid)
    .fetch_all(&mut *db)
    .await?
    .iter()
    .map(|r| {
        json!({
            "id":r.get::<&str,_>("id"),
            "name":r.get::<&str,_>("name"),
            "scopes":r.get::<&str,_>("scopes"),
            "granted":r.get::<i64,_>("granted")
        })
    })
    .collect();
    // 본인이 한 일만, 정해진 종류만 보여 준다. 요청 ID 같은 내부 값은 내보내지 않는다.
    let activity: Vec<Value> = sqlx::query(
        "SELECT a.event,a.result,a.at,a.ip,a.agent,a.detail,c.name app
         FROM audit_events a
         LEFT JOIN clients c ON a.event IN ('consent','consent-revoke') AND c.id=a.target
         WHERE a.actor=? AND a.event IN
          ('login','logout','register','passkey-rename','passkey-delete','consent','consent-revoke',
           'password-set','password-remove')
         ORDER BY a.id DESC
         LIMIT 12",
    )
    .bind(uid)
    .fetch_all(&mut *db)
    .await?
    .iter()
    .map(|r| {
        json!({
            "event":r.get::<&str,_>("event"),
            "ok":r.get::<&str,_>("result")=="ok",
            "at":r.get::<i64,_>("at"),
            "app":r.get::<Option<&str>,_>("app"),
            "ip":r.get::<Option<&str>,_>("ip"),
            "agent":r.get::<Option<&str>,_>("agent"),
            "detail":r.get::<Option<&str>,_>("detail")
        })
    })
    .collect();
    let changed: Option<i64> = sqlx::query("SELECT changed FROM passwords WHERE user_id=?")
        .bind(uid)
        .fetch_optional(&mut *db)
        .await?
        .map(|r| r.get("changed"));
    Ok(Json(json!({
        "recent":fresh(&mut db, &user).await?,
        "items":items,
        "user":{
            "login":user.get::<&str,_>("login"),
            "name":user.get::<&str,_>("name"),
            "email":user.get::<&str,_>("email"),
            "verified":user.get::<Option<i64>,_>("verified_at").is_some(),
            "admin":user.get::<bool,_>("admin")
        },
        "apps":apps,
        "password":{
            "enabled":a.c.password_login,
            "set":changed.is_some(),
            "changed":changed,
            // 패스키가 없는 계정은 지금 비밀번호를 대고 바꾼다.
            "current":!recent(&user) && items.is_empty()
        },
        "activity":activity
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct Rename {
    name: String,
}

pub async fn rename(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(p): Json<Rename>,
) -> Reply {
    change(&a, &b, &id, Some(p.name.trim())).await
}

pub async fn delete(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Reply {
    change(&a, &b, &id, None).await
}

async fn change(a: &App, b: &Browser, id: &str, name: Option<&str>) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let user = session(&mut tx, b).await?.context("login")?;
    let uid: &str = user.get("id");
    let credential = B64.decode(id)?;
    // 기록에는 사람이 알아볼 이름을 남긴다: 바꾼 뒤 이름, 지운 키의 이름.
    let (event, label) = if let Some(name) = name {
        if !(1..=48).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return Err(anyhow::anyhow!("name").into());
        }
        sqlx::query(
            "UPDATE passkeys SET nickname=? WHERE credential=? AND user_id=? RETURNING user_id",
        )
        .bind(name)
        .bind(credential)
        .bind(uid)
        .fetch_one(&mut *tx)
        .await?;
        ("passkey-rename", name.to_owned())
    } else {
        if !recent(&user) {
            return Err(anyhow::anyhow!("reauthenticate").into());
        }
        let gone = sqlx::query("DELETE FROM passkeys WHERE credential=? AND user_id=? AND (SELECT count(*) FROM passkeys WHERE user_id=?)>1 RETURNING nickname")
            .bind(credential).bind(uid).bind(uid).fetch_one(&mut *tx).await?;
        ("passkey-delete", gone.get("nickname"))
    };
    audit_with(&mut tx, uid, id, event, true, &b.rid, Some(&label)).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})).into_response())
}
