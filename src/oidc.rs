use super::{web::*, *};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Redirect, Response},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64},
};
use serde::Deserialize;
use sqlx::sqlite::SqliteRow;
use std::collections::HashMap;
use url::{Url, form_urlencoded};

pub async fn discovery(State(a): State<App>) -> Json<Value> {
    let i = &a.c.issuer;
    Json(json!({
        "issuer": i,
        "authorization_endpoint": format!("{i}/authorize"),
        "token_endpoint": format!("{i}/token"),
        "userinfo_endpoint": format!("{i}/userinfo"),
        "jwks_uri": format!("{i}/jwks"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic","client_secret_post"],
        "scopes_supported": ["openid","email","profile"],
        "claims_supported": ["sub","iss","aud","iat","exp","nonce","auth_time","name","preferred_username","email","email_verified"],
        "code_challenge_methods_supported": ["S256"],
        "request_parameter_supported": false,
        "request_uri_parameter_supported": false,
        "claims_parameter_supported": false
    }))
}

pub async fn jwks(State(a): State<App>) -> Reply {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT jwk FROM signing_keys WHERE removed IS NULL")
            .fetch_all(&a.pool)
            .await?;
    let keys = rows
        .iter()
        .map(|s| serde_json::from_str::<Value>(s))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((
        [("cache-control", "public, max-age=60")],
        Json(json!({"keys":keys})),
    )
        .into_response())
}

type Params = HashMap<String, String>;
fn parse(raw: &[u8]) -> Result<Params> {
    ensure!(raw.len() <= 16384);
    for (i, c) in raw.iter().enumerate() {
        if *c == b'%' {
            ensure!(
                raw.get(i + 1..i + 3)
                    .is_some_and(|s| s.iter().all(u8::is_ascii_hexdigit))
            );
        }
    }
    let mut out = Params::new();
    for (k, v) in form_urlencoded::parse(raw) {
        ensure!(
            !k.is_empty()
                && !v.contains(['\u{fffd}', '\0'])
                && out.insert(k.into_owned(), v.into_owned()).is_none()
        );
    }
    Ok(out)
}

fn get<'a>(p: &'a Params, k: &str) -> &'a str {
    p.get(k).map_or("", String::as_str)
}

fn form(h: &HeaderMap) -> bool {
    one(h, "content-type").and_then(|v| v.split(';').next())
        == Some("application/x-www-form-urlencoded")
}

fn has(s: &str, part: &str) -> bool {
    s.split(' ').any(|v| v == part)
}

fn subset(s: &str, allowed: &str) -> bool {
    s.split(' ').all(|v| !v.is_empty() && has(allowed, v))
}

fn callback(uri: &str, state: Option<&str>, k: &str, v: &str) -> Response {
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair(k, v);
    if let Some(s) = state {
        query.append_pair("state", s);
    }
    let sep = if uri.contains('?') { '&' } else { '?' };
    Redirect::to(&format!("{uri}{sep}{}", query.finish())).into_response()
}

/// 앱으로 돌려보낼 수 없는 오류. reason 은 고정된 내부 값만 쓴다(요청 값을 넣지 않는다).
fn local_error(reason: &'static str) -> Response {
    let html = page().0.replacen(
        "<main></main>",
        &format!("<main data-error=\"{reason}\"></main>"),
        1,
    );
    (StatusCode::BAD_REQUEST, axum::response::Html(html)).into_response()
}

fn validate(p: &Params, allowed: &str, pkce_optional: bool) -> Result<Option<i64>, &'static str> {
    if get(p, "response_type") != "code" {
        return Err("unsupported_response_type");
    }
    if p.contains_key("request") {
        return Err("request_not_supported");
    }
    if p.contains_key("request_uri") {
        return Err("request_uri_not_supported");
    }
    let challenge = get(p, "code_challenge");
    // PKCE 를 아예 안 보낸 요청만 생략으로 본다. 일부라도 보내면 끝까지 검사한다.
    let skip_pkce = pkce_optional
        && !p.contains_key("code_challenge")
        && !p.contains_key("code_challenge_method");
    // claims 파라미터는 지원하지 않는다(discovery false). OIDC Core 상 무시하고 진행한다.
    if p.get("response_mode").is_some_and(|s| s != "query")
        || (!skip_pkce
            && (get(p, "code_challenge_method") != "S256"
                || challenge.len() != 43
                || !B64.decode(challenge).is_ok_and(|b| b.len() == 32)))
    {
        return Err("invalid_request");
    }
    let scope = get(p, "scope");
    if !has(scope, "openid") || !subset(scope, allowed) {
        return Err("invalid_scope");
    }
    if let Some(s) = p.get("prompt")
        && (!subset(s, "none login consent select_account") || (has(s, "none") && s != "none"))
    {
        return Err("invalid_request");
    }
    p.get("max_age")
        .map(|v| {
            if v.bytes().all(|b| b.is_ascii_digit()) {
                v.parse().map_err(|_| "invalid_request")
            } else {
                Err("invalid_request")
            }
        })
        .transpose()
}

pub async fn authorize(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    method: Method,
    RawQuery(query): RawQuery,
    h: HeaderMap,
    body: Bytes,
) -> Reply {
    let raw = if method == Method::GET && body.is_empty() {
        query.as_deref().unwrap_or_default().as_bytes()
    } else if method == Method::POST && query.is_none() && form(&h) {
        &body[..]
    } else {
        return Ok(local_error("request"));
    };
    let Ok(p) = parse(raw) else {
        return Ok(local_error("request"));
    };
    let id = get(&p, "client_id");
    let uri = get(&p, "redirect_uri");
    let state = p.get("state").map(String::as_str);
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(client) = sqlx::query(
        "SELECT c.*
         FROM clients c
         JOIN client_redirects r ON r.client_id=c.id
         WHERE c.id=? AND c.active AND r.uri=?",
    )
    .bind(id)
    .bind(uri)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(local_error("redirect_uri"));
    };
    let error = |e: &str| callback(uri, state, "error", e);
    let age = match validate(&p, client.get("scopes"), client.get("pkce_optional")) {
        Ok(v) => v,
        Err(e) => return Ok(error(e)),
    };
    let hint = if let Some(jwt) = p.get("id_token_hint") {
        match keys::hint(&mut tx, &a.c, jwt, id).await {
            Ok(s) => Some(s),
            Err(_) => return Ok(error("invalid_request")),
        }
    } else {
        None
    };
    let prompt = get(&p, "prompt");
    let current = session(&mut tx, &b).await?;
    let need_login = current.as_ref().is_none_or(|u| {
        age.is_some_and(|v| v == 0 || now() - u.get::<i64, _>("auth_time") > v)
            || has(prompt, "login")
            || has(prompt, "select_account")
    });
    let mismatch = current
        .as_ref()
        .is_some_and(|u| hint.as_ref().is_some_and(|h| h != u.get::<&str, _>("id")));
    if prompt == "none" && (need_login || mismatch) {
        return Ok(error(if need_login {
            "login_required"
        } else {
            "interaction_required"
        }));
    }
    let login = need_login || mismatch;
    let flow = random()?;
    sqlx::query(
        "INSERT INTO auth_requests(id,binding,session,client_id,policy,uri,scopes,state,
         nonce,challenge,prompt,max_age,hint_sub,stage,expires)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&flow)
    .bind(&b.binding)
    .bind(current.as_ref().map(|_| &b.sid))
    .bind(id)
    .bind(client.get::<i64, _>("policy"))
    .bind(uri)
    .bind(get(&p, "scope"))
    .bind(state)
    .bind(p.get("nonce"))
    .bind(get(&p, "code_challenge"))
    .bind(prompt)
    .bind(age)
    .bind(hint)
    .bind(if login { "login" } else { "authenticated" })
    .bind(now() + 300)
    .execute(&mut *tx)
    .await?;
    let res = if login {
        Redirect::to(&format!("/flow/{flow}")).into_response()
    } else {
        advance(&mut tx, &b, &flow).await?
    };
    tx.commit().await?;
    Ok(res)
}

async fn request(db: &mut SqliteConnection, b: &Browser, id: &str) -> Result<SqliteRow> {
    Ok(sqlx::query(
        "SELECT f.*,c.name AS app,c.skip_consent,c.require_verified
         FROM auth_requests f
         JOIN clients c ON c.id=f.client_id AND c.policy=f.policy AND c.active
         WHERE f.id=? AND f.binding=? AND (f.session IS NULL OR f.session=?) AND
         f.expires>?",
    )
    .bind(id)
    .bind(&b.binding)
    .bind(&b.sid)
    .bind(now())
    .fetch_one(db)
    .await?)
}

pub async fn flow(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Path(id): Path<String>,
) -> Reply {
    let mut db = a.pool.acquire().await?;
    let r = request(&mut db, &b, &id).await?;
    let u = session(&mut db, &b).await?;
    Ok(Json(json!({
        "app": r.get::<&str,_>("app"),
        "host": Url::parse(r.get("uri"))?.host_str(),
        "scopes": r.get::<&str,_>("scopes"),
        "stage": r.get::<&str,_>("stage"),
        "login": u.map(|u|u.get::<String,_>("login"))
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct Decision {
    allow: bool,
}

pub async fn consent(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Path(id): Path<String>,
    Json(choice): Json<Decision>,
) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let r = request(&mut tx, &b, &id).await?;
    let u = session(&mut tx, &b).await?.context("session")?;
    let uid: &str = u.get("id");
    let client: &str = r.get("client_id");
    sqlx::query(
        "UPDATE auth_requests
         SET stage=?
         WHERE id=? AND stage='consent' AND session=?
         RETURNING id",
    )
    .bind(if choice.allow { "allowed" } else { "denied" })
    .bind(&id)
    .bind(&b.sid)
    .fetch_one(&mut *tx)
    .await?;
    if choice.allow {
        sqlx::query(
            "INSERT OR REPLACE INTO consents(user_id,client_id,scopes,policy,granted)
             VALUES(?,?,?,?,?)",
        )
        .bind(uid)
        .bind(client)
        .bind(r.get::<&str, _>("scopes"))
        .bind(r.get::<i64, _>("policy"))
        .bind(now())
        .execute(&mut *tx)
        .await?;
    }
    audit(&mut tx, uid, client, "consent", choice.allow, &b.rid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})).into_response())
}

/// 본인이 앱에 준 동의를 거둔다. 그 앱에 내준 토큰과 미교환 코드도 함께 없앤다.
/// 다음에 그 앱으로 로그인하면 동의 화면이 다시 나온다.
pub async fn revoke_consent(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Path(client): Path<String>,
) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let user = session(&mut tx, &b).await?.context("login")?;
    let uid: &str = user.get("id");
    sqlx::query(
        "UPDATE consents SET revoked=?
         WHERE user_id=? AND client_id=? AND revoked IS NULL
         RETURNING user_id",
    )
    .bind(now())
    .bind(uid)
    .bind(&client)
    .fetch_one(&mut *tx)
    .await?;
    for sql in [
        "DELETE FROM access_tokens WHERE user_id=? AND client_id=?",
        "DELETE FROM authorization_codes WHERE user_id=? AND client_id=?",
    ] {
        sqlx::query(sql)
            .bind(uid)
            .bind(&client)
            .execute(&mut *tx)
            .await?;
    }
    audit(&mut tx, uid, &client, "consent-revoke", true, &b.rid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})).into_response())
}

pub async fn complete(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    Path(id): Path<String>,
) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let res = advance(&mut tx, &b, &id).await?;
    tx.commit().await?;
    Ok(res)
}

async fn advance(db: &mut SqliteConnection, b: &Browser, id: &str) -> Result<Response> {
    let r = request(db, b, id).await?;
    let stage: &str = r.get("stage");
    ensure!(
        matches!(stage, "authenticated" | "allowed" | "denied")
            && r.get::<Option<&str>, _>("session") == Some(&b.sid)
    );
    let u = session(db, b).await?.context("session")?;
    let uid: &str = u.get("id");
    let client: &str = r.get("client_id");
    let scope: &str = r.get("scopes");
    let policy: i64 = r.get("policy");
    let prompt: &str = r.get("prompt");
    let denied = stage == "denied"
        || r.get::<Option<&str>, _>("hint_sub")
            .is_some_and(|s| s != uid)
        || (r.get::<bool, _>("require_verified")
            && u.get::<Option<i64>, _>("verified_at").is_none());
    let previous: Option<String> = sqlx::query_scalar(
        "SELECT scopes
         FROM consents
         WHERE user_id=? AND client_id=? AND policy=? AND revoked IS NULL",
    )
    .bind(uid)
    .bind(client)
    .bind(policy)
    .fetch_optional(&mut *db)
    .await?;
    let need = stage != "allowed"
        && (has(prompt, "consent")
            || (!r.get::<bool, _>("skip_consent") && !previous.is_some_and(|s| subset(scope, &s))));
    if !denied && need && prompt != "none" {
        sqlx::query("UPDATE auth_requests SET stage='consent' WHERE id=?")
            .bind(id)
            .execute(db)
            .await?;
        return Ok(Redirect::to(&format!("/flow/{id}")).into_response());
    }
    sqlx::query("DELETE FROM auth_requests WHERE id=? RETURNING id")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let uri: &str = r.get("uri");
    let state = r.get("state");
    if denied || need {
        return Ok(callback(
            uri,
            state,
            "error",
            if denied {
                "access_denied"
            } else {
                "consent_required"
            },
        ));
    }
    let code = random()?;
    sqlx::query(
        "INSERT INTO authorization_codes(hash,request_id,user_id,session,client_id,policy,
         uri,scopes,challenge,nonce,auth_time,expires)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(digest("code", &code))
    .bind(id)
    .bind(uid)
    .bind(&b.sid)
    .bind(client)
    .bind(policy)
    .bind(uri)
    .bind(scope)
    .bind(r.get::<&str, _>("challenge"))
    .bind(r.get::<Option<&str>, _>("nonce"))
    .bind(u.get::<i64, _>("auth_time"))
    .bind(now() + 60)
    .execute(db)
    .await?;
    Ok(callback(uri, state, "code", &code))
}

fn oauth_error(e: &str) -> Response {
    let j = Json(json!({"error":e}));
    match e {
        "invalid_client" => (
            StatusCode::UNAUTHORIZED,
            [("www-authenticate", "Basic realm=\"tkid\"")],
            j,
        )
            .into_response(),
        "invalid_token" => (
            StatusCode::UNAUTHORIZED,
            [("www-authenticate", "Bearer error=\"invalid_token\"")],
            j,
        )
            .into_response(),
        _ => (StatusCode::BAD_REQUEST, j).into_response(),
    }
}

fn client_auth(h: &HeaderMap, p: &Params) -> Option<(String, String, &'static str)> {
    if p.contains_key("client_assertion") || p.contains_key("client_assertion_type") {
        return None;
    }
    if h.contains_key("authorization") {
        if p.contains_key("client_secret") || p.contains_key("client_id") {
            return None;
        }
        let (scheme, value) = one(h, "authorization")?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let pair = String::from_utf8(STANDARD.decode(value).ok()?).ok()?;
        let (id, secret) = pair.split_once(':')?;
        let decode = |v: &str| -> Option<String> {
            let s = format!("v={v}");
            let p = parse(s.as_bytes()).ok()?;
            (p.len() == 1).then(|| get(&p, "v").to_owned())
        };
        Some((decode(id)?, decode(secret)?, "client_secret_basic"))
    } else {
        Some((
            p.get("client_id")?.clone(),
            p.get("client_secret")?.clone(),
            "client_secret_post",
        ))
    }
}

/// PKCE 없이 시작한 코드에 verifier 가 오면 거절한다(요청과 교환의 불일치).
fn verifier_ok(p: &Params, challenge: &str) -> bool {
    if challenge.is_empty() {
        !p.contains_key("code_verifier")
    } else {
        pkce(get(p, "code_verifier"), challenge)
    }
}

fn pkce(verifier: &str, challenge: &str) -> bool {
    (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        && keys::equal(
            &B64.encode(openssl::sha::sha256(verifier.as_bytes())),
            challenge,
        )
}

fn claims(r: &SqliteRow) -> Value {
    let scopes: &str = r.get("scopes");
    let mut v = json!({"sub":r.get::<&str,_>("user_id")});
    if has(scopes, "email") {
        v["email"] = json!(r.get::<&str, _>("email"));
        v["email_verified"] = json!(r.get::<Option<i64>, _>("verified_at").is_some());
    }
    if has(scopes, "profile") {
        v["name"] = json!(r.get::<&str, _>("name"));
        v["preferred_username"] = json!(r.get::<&str, _>("login"));
    }
    v
}

pub async fn token(
    State(a): State<App>,
    Extension(b): Extension<Browser>,
    RawQuery(q): RawQuery,
    h: HeaderMap,
    body: Bytes,
) -> Reply {
    if !form(&h) || q.is_some() {
        return Ok(oauth_error("invalid_request"));
    }
    let Ok(p) = parse(&body) else {
        return Ok(oauth_error("invalid_request"));
    };
    let Some((id, secret, method)) = client_auth(&h, &p) else {
        return Ok(oauth_error("invalid_client"));
    };
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let Some(client) = sqlx::query("SELECT * FROM clients WHERE id=? AND active AND auth=?")
        .bind(&id)
        .bind(method)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(oauth_error("invalid_client"));
    };
    if !keys::equal(&digest("client", &secret), client.get("secret")) {
        return Ok(oauth_error("invalid_client"));
    }
    if get(&p, "grant_type") != "authorization_code" {
        return Ok(oauth_error("unsupported_grant_type"));
    }
    let hash = digest("code", get(&p, "code"));
    let Some(row) = sqlx::query(
        "SELECT c.*,u.login,u.name,u.email,u.verified_at
         FROM authorization_codes c
         JOIN sessions s ON c.session=s.hash
         JOIN users u ON u.id=c.user_id AND s.user_id=u.id
         WHERE c.hash=? AND c.client_id=? AND c.policy=? AND s.revoked IS NULL AND
         s.expires>? AND s.touched>? AND u.active AND u.generation=s.generation",
    )
    .bind(&hash)
    .bind(&id)
    .bind(client.get::<i64, _>("policy"))
    .bind(now())
    .bind(now() - 1800)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(oauth_error("invalid_grant"));
    };
    if row.get::<Option<i64>, _>("exchanged").is_some() {
        sqlx::query("UPDATE access_tokens SET revoked=? WHERE code=? AND revoked IS NULL")
            .bind(now())
            .bind(&hash)
            .execute(&mut *tx)
            .await?;
        audit(
            &mut tx,
            &id,
            row.get("user_id"),
            "code-reuse",
            false,
            &b.rid,
        )
        .await?;
        tx.commit().await?;
        return Ok(oauth_error("invalid_grant"));
    }
    let t = now();
    if row.get::<i64, _>("expires") <= t
        || !redirect_matches(get(&p, "redirect_uri"), row.get("uri"))
        || !verifier_ok(&p, row.get("challenge"))
        || (client.get::<bool, _>("require_verified")
            && row.get::<Option<i64>, _>("verified_at").is_none())
    {
        return Ok(oauth_error("invalid_grant"));
    }
    let scope: &str = row.get("scopes");
    let mut jwt = claims(&row);
    jwt["iss"] = json!(a.c.issuer);
    jwt["aud"] = json!(id);
    jwt["iat"] = json!(t);
    jwt["exp"] = json!(t + 300);
    jwt["auth_time"] = json!(row.get::<i64, _>("auth_time"));
    if let Some(n) = row.get::<Option<&str>, _>("nonce") {
        jwt["nonce"] = json!(n);
    }
    let kid = keys::active(&mut tx).await?;
    let id_token = keys::sign(&a.c, &a.root, &kid, &jwt)?;
    let access = random()?;
    sqlx::query(
        "UPDATE authorization_codes
         SET exchanged=?
         WHERE hash=? AND exchanged IS NULL AND expires>?
         RETURNING hash",
    )
    .bind(t)
    .bind(&hash)
    .bind(now())
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO access_tokens(hash,code,session,user_id,client_id,scopes,policy,
         expires)
         VALUES(?,?,?,?,?,?,?,?)",
    )
    .bind(digest("access", &access))
    .bind(hash)
    .bind(row.get::<&str, _>("session"))
    .bind(row.get::<&str, _>("user_id"))
    .bind(&id)
    .bind(scope)
    .bind(row.get::<i64, _>("policy"))
    .bind(t + 600)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"access_token":access,"id_token":id_token,"token_type":"Bearer","expires_in":600,"scope":scope})).into_response())
}

pub async fn userinfo(
    State(a): State<App>,
    RawQuery(q): RawQuery,
    h: HeaderMap,
    body: Bytes,
) -> Reply {
    let Some((scheme, token)) = one(&h, "authorization").and_then(|s| s.split_once(' ')) else {
        return Ok(oauth_error("invalid_token"));
    };
    if !scheme.eq_ignore_ascii_case("bearer") || q.is_some() || !body.is_empty() {
        return Ok(oauth_error("invalid_token"));
    }
    let row = sqlx::query(
        "SELECT t.user_id,t.scopes,u.name,u.login,u.email,u.verified_at
         FROM access_tokens t
         JOIN clients c ON t.client_id=c.id AND c.policy=t.policy AND c.active
         JOIN sessions s ON s.hash=t.session AND s.user_id=t.user_id
         JOIN users u ON u.id=t.user_id AND u.generation=s.generation AND u.active
         WHERE t.hash=? AND t.revoked IS NULL AND t.expires>? AND s.expires>? AND
         s.touched>? AND s.revoked IS NULL AND (NOT c.require_verified OR u.verified_at IS
         NOT NULL)",
    )
    .bind(digest("access", token))
    .bind(now())
    .bind(now())
    .bind(now() - 1800)
    .fetch_optional(&a.pool)
    .await?;
    Ok(match row {
        Some(r) => Json(claims(&r)).into_response(),
        None => oauth_error("invalid_token"),
    })
}

fn redirect_matches(actual: &str, registered: &str) -> bool {
    actual == registered
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redirect_exact() {
        let uri = "https://rp.example/cb";
        assert!(redirect_matches(uri, uri));
        for other in [
            "https://rp.example:443/cb",
            "https://rp.example/cb/",
            "https://rp.example/%63b",
        ] {
            assert!(!redirect_matches(other, uri));
        }
    }
    fn params(pairs: &[(&str, &str)]) -> Params {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn pkce_optional_only_when_absent() {
        let base = [("response_type", "code"), ("scope", "openid")];
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        let none = params(&base);
        assert_eq!(validate(&none, "openid", false), Err("invalid_request"));
        assert_eq!(validate(&none, "openid", true), Ok(None));
        let mut partial = base.to_vec();
        partial.push(("code_challenge_method", "S256"));
        assert_eq!(
            validate(&params(&partial), "openid", true),
            Err("invalid_request")
        );
        let mut plain = base.to_vec();
        plain.extend([
            ("code_challenge", challenge),
            ("code_challenge_method", "plain"),
        ]);
        assert_eq!(
            validate(&params(&plain), "openid", true),
            Err("invalid_request")
        );
        let mut good = base.to_vec();
        good.extend([
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ]);
        assert_eq!(validate(&params(&good), "openid", true), Ok(None));
        assert_eq!(validate(&params(&good), "openid", false), Ok(None));
    }

    #[test]
    fn verifier_must_match_how_the_code_started() {
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert!(verifier_ok(&params(&[]), ""));
        assert!(!verifier_ok(&params(&[("code_verifier", verifier)]), ""));
        assert!(verifier_ok(
            &params(&[("code_verifier", verifier)]),
            challenge
        ));
        assert!(!verifier_ok(&params(&[]), challenge));
    }

    #[test]
    fn pkce_s256() {
        let challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert!(pkce(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            challenge
        ));
        for bad in ["a".repeat(42), "a".repeat(129), "+".repeat(43)] {
            assert!(!pkce(
                &bad,
                &B64.encode(openssl::sha::sha256(bad.as_bytes()))
            ));
        }
    }
}
