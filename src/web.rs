use super::*;
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use sqlx::sqlite::SqliteRow;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use webauthn_rs::prelude::{Url, Webauthn, WebauthnBuilder};
pub type App = Arc<Server>;
pub struct Server {
    pub c: Config,
    pub root: [u8; 32],
    pub pool: SqlitePool,
    pub wa: Webauthn,
    pub pending: Mutex<HashMap<String, crate::passkeys::Pending>>,
    failures: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    slots: Semaphore,
    pub hashing: Semaphore,
}

#[derive(Clone)]
pub struct Browser {
    pub binding: String,
    pub sid: String,
    pub csrf: String,
    pub rid: String,
}

pub struct Error(pub anyhow::Error);
impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = if self
            .0
            .downcast_ref::<sqlx::Error>()
            .is_some_and(|e| !matches!(e, sqlx::Error::RowNotFound | sqlx::Error::Database(_)))
        {
            StatusCode::INTERNAL_SERVER_ERROR
        } else {
            StatusCode::BAD_REQUEST
        };
        (
            status,
            Json(
                json!({"error":if status.is_server_error(){"server_error"}else{"invalid_request"}}),
            ),
        )
            .into_response()
    }
}

pub type Reply = Result<Response, Error>;
pub fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut all = headers.get_all(name).iter();
    let value = all.next()?.to_str().ok()?;
    all.next().is_none().then_some(value)
}

fn cookie(h: &HeaderMap, key: &str) -> Option<String> {
    let mut values = h
        .get_all("cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(k, _)| *k == key);
    let (_, v) = values.next()?;
    (values.next().is_none() && v.len() == 43 && B64.decode(v).is_ok()).then(|| v.into())
}

pub fn set_cookie(r: &mut Response, name: &str, value: &str) {
    r.headers_mut().append(
        header::SET_COOKIE,
        format!("__Host-{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax")
            .parse()
            .unwrap(),
    );
}

async fn protect(
    State(a): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    if req.uri().path() == "/healthz" && req.method() == Method::GET {
        return if peer.ip().is_loopback()
            && sqlx::query("SELECT 1 FROM instance_state")
                .fetch_one(&a.pool)
                .await
                .is_ok()
        {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        }
        .into_response();
    }
    let rid = uuid::Uuid::new_v4().to_string();
    let mut res = guard(a, peer.ip(), req, next, &rid)
        .await
        .unwrap_or_else(IntoResponse::into_response);
    let h = res.headers_mut();
    h.entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("content-security-policy",HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self'"));
    h.insert("x-request-id", rid.parse().unwrap());
    res
}

fn backoff(attempts: u32) -> u64 {
    (1u64 << attempts.saturating_sub(1).min(9)).min(300)
}

/// User-Agent 를 "Chrome · macOS" 처럼 줄인다. 원문은 남기지 않는다.
fn agent(ua: &str) -> Option<String> {
    let pick = |table: &[(&str, &'static str)]| {
        table
            .iter()
            .find(|(mark, _)| ua.contains(mark))
            .map(|(_, name)| *name)
    };
    // 뒤쪽 이름을 품은 문자열이 많아서 순서가 중요하다(Edge·Opera 는 Chrome 을, Chrome 은 Safari 를 품는다).
    let browser = pick(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("CriOS/", "Chrome"),
        ("Safari/", "Safari"),
    ]);
    let os = pick(&[
        ("iPhone", "iOS"),
        ("iPad", "iPadOS"),
        ("Android", "Android"),
        ("Mac OS X", "macOS"),
        ("Windows", "Windows"),
        ("CrOS", "ChromeOS"),
        ("Linux", "Linux"),
    ]);
    match (browser, os) {
        (Some(b), Some(o)) => Some(format!("{b} · {o}")),
        (one, other) => one.or(other).map(str::to_owned),
    }
}

fn client_ip(trusted: &[IpAddr], peer: IpAddr, h: &HeaderMap) -> Option<IpAddr> {
    if trusted.is_empty() {
        Some(peer)
    } else if !trusted.contains(&peer) || h.contains_key("cf-worker") {
        None
    } else {
        one(h, "cf-connecting-ip")?.parse().ok()
    }
}

async fn guard(a: App, peer: IpAddr, mut req: Request, next: Next, rid: &str) -> Reply {
    let h = req.headers();
    let Some(ip) = client_ip(&a.c.trusted_proxies, peer, h) else {
        return Ok(StatusCode::FORBIDDEN.into_response());
    };
    let raw = cookie(h, "__Host-tkid-browser");
    let fresh = raw.is_none();
    let value = match raw {
        Some(v) => v,
        None => random()?,
    };
    let binding = digest("browser", &value);
    let sid = digest("session", &cookie(h, "__Host-tkid").unwrap_or_default());
    let csrf = B64.encode(keys::mac(&a.root, &format!("csrf:{binding}:{sid}"))?);
    let path = req.uri().path().to_owned();
    let browser = path == "/authorize" || path == "/api/v1/session";
    if (path.starts_with("/api/v1/") || path == "/logout")
        && req.method() != Method::GET
        && req.method() != Method::HEAD
        && (fresh
            || one(h, "origin") != Some(&a.c.issuer)
            || !one(h, "x-csrf-token").is_some_and(|v| keys::equal(v, &csrf))
            || one(h, "content-type").and_then(|v| v.split(';').next()) != Some("application/json"))
    {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }
    let check = req.method() == Method::POST
        && matches!(
            path.as_str(),
            "/api/v1/login/passkey/finish"
                | "/api/v1/login/password"
                | "/api/v1/passkeys/register/finish"
                | "/api/v1/enrollments/redeem"
        );
    let _permit = if check {
        let mut failures = a.failures.lock().unwrap();
        failures.retain(|_, (last, _)| last.elapsed() < Duration::from_secs(900));
        if let Some((last, n)) = failures.get(&ip) {
            let wait = backoff(*n).saturating_sub(last.elapsed().as_secs());
            if wait > 0 {
                return Ok((
                    StatusCode::TOO_MANY_REQUESTS,
                    [("retry-after", wait.to_string())],
                )
                    .into_response());
            }
        }
        let Ok(p) = a.slots.try_acquire() else {
            return Ok(StatusCode::SERVICE_UNAVAILABLE.into_response());
        };
        Some(p)
    } else {
        None
    };
    let browser_session = Browser {
        binding,
        sid,
        csrf,
        rid: rid.into(),
    };
    // Authorize before extracting potentially large JSON bodies or query parameters.
    let editor = path == "/admin/theme" || path.starts_with("/api/v1/admin/themes");
    let mut editor_actor = None;
    if editor {
        let mut db = a.pool.acquire().await?;
        let Some(user) = session(&mut db, &browser_session)
            .await?
            // 비밀번호로 들어온 세션에는 관리 화면을 열어 주지 않는다.
            .filter(|u| u.get("admin") && u.get::<&str, _>("method") == "passkey")
        else {
            return Ok(StatusCode::FORBIDDEN.into_response());
        };
        if req.method() == Method::POST {
            editor_actor = Some(user.get::<String, _>("id"));
        }
    }
    req.extensions_mut().insert(browser_session);
    let origin = (
        ip.to_string(),
        one(req.headers(), "user-agent").and_then(agent),
    );
    let mut res = ORIGIN.scope(origin.clone(), next.run(req)).await;
    if let Some(actor) = editor_actor
        && !res.status().is_success()
    {
        let mut db = a.pool.acquire().await?;
        ORIGIN
            .scope(
                origin,
                audit(&mut db, &actor, "", "theme-change", false, rid),
            )
            .await?;
    }
    if check {
        let success = res.status().is_success();
        if !success {
            let mut conn = a.pool.acquire().await?;
            audit(
                &mut conn,
                "browser",
                "",
                if path.contains("/login/") {
                    "login"
                } else {
                    "enrollment"
                },
                false,
                rid,
            )
            .await?;
        }
        let mut m = a.failures.lock().unwrap();
        if success {
            m.remove(&ip);
        } else if m.len() < 65536 || m.contains_key(&ip) {
            let e = m.entry(ip).or_insert((Instant::now(), 0));
            *e = (Instant::now(), (e.1 + 1).min(10));
        }
    }
    if path.starts_with("/continue/") && res.status().is_client_error() {
        res = (res.status(), page()).into_response();
    }
    if browser && fresh {
        set_cookie(&mut res, "tkid-browser", &value);
    }
    Ok(res)
}

pub async fn session(db: &mut SqliteConnection, b: &Browser) -> Result<Option<SqliteRow>> {
    let t = now();
    let user = sqlx::query(
        "SELECT u.*,s.auth_time,s.method
         FROM sessions s
         JOIN users u ON u.id=s.user_id
         WHERE s.hash=? AND s.revoked IS NULL AND s.expires>? AND s.touched>? AND
         s.generation=u.generation AND u.active",
    )
    .bind(&b.sid)
    .bind(t)
    .bind(t - 1800)
    .fetch_optional(&mut *db)
    .await?;
    if user.is_some() {
        sqlx::query("UPDATE sessions SET touched=? WHERE hash=?")
            .bind(t)
            .bind(&b.sid)
            .execute(db)
            .await?;
    }
    Ok(user)
}

async fn info(State(a): State<App>, axum::Extension(b): axum::Extension<Browser>) -> Reply {
    let mut db = a.pool.acquire().await?;
    let user = session(&mut db, &b).await?;
    Ok(Json(
        json!({"issuer":a.c.issuer,"csrf":b.csrf,"password":a.c.password_login,"admin":user.as_ref().is_some_and(|u|u.get::<bool,_>("admin")),"login":user.map(|u|u.get::<String,_>("login"))}),
    )
    .into_response())
}

async fn logout(State(a): State<App>, axum::Extension(b): axum::Extension<Browser>) -> Reply {
    let mut tx = a.pool.begin_with("BEGIN IMMEDIATE").await?;
    let user = session(&mut tx, &b).await?.context("login")?;
    for sql in [
        "DELETE FROM auth_requests WHERE session=?",
        "DELETE FROM access_tokens WHERE session=?",
        "DELETE FROM authorization_codes WHERE session=?",
        "DELETE FROM sessions WHERE hash=?",
    ] {
        sqlx::query(sql).bind(&b.sid).execute(&mut *tx).await?;
    }
    let uid = user.get("id");
    audit(&mut tx, uid, uid, "logout", true, &b.rid).await?;
    tx.commit().await?;
    let mut r = Json(json!({"ok":true})).into_response();
    for name in ["tkid", "tkid-browser"] {
        r.headers_mut().append(
            header::SET_COOKIE,
            format!("__Host-{name}=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0").parse()?,
        );
    }
    Ok(r)
}

/// AI 가 테마를 만들 때 읽는 공개 안내서(서버 버전과 함께 배포)
const THEME_GUIDE: &str = include_str!("../docs/AI-THEME-GUIDE.md");
const IMAGE_GUIDE: &str = include_str!("../docs/AI-IMAGE-GUIDE.md");
const LLMS: &str = "# tkid\n\n> 패스키 전용 OpenID Connect 로그인 서버. 로그인 화면은 theme.toml 로 꾸민다.\n\n- [테마 작성 안내(AI용)](/docs/theme.md): theme.toml 스키마 v2, 허용 값, 색 대비 규칙, 움직임 프리셋, 자산·tar 형식, 예시\n- [배경 그림 참고서](/docs/image.md): 배치별 안전 영역, 실제 화면과 캔버스 지도, 이미지 AI 프롬프트\n- [OpenID 설정](/.well-known/openid-configuration)\n";

async fn guide_image(Path(name): Path<String>) -> Response {
    let png: &[u8] = match name.as_str() {
        "center-grid.png" => include_bytes!("../docs/img/center-grid.png"),
        "center-375.png" => include_bytes!("../docs/img/center-375.png"),
        "center-1280.png" => include_bytes!("../docs/img/center-1280.png"),
        "center-map.png" => include_bytes!("../docs/img/center-map.png"),
        "split-grid.png" => include_bytes!("../docs/img/split-grid.png"),
        "split-375.png" => include_bytes!("../docs/img/split-375.png"),
        "split-1280.png" => include_bytes!("../docs/img/split-1280.png"),
        "split-map.png" => include_bytes!("../docs/img/split-map.png"),
        "examples.png" => include_bytes!("../docs/img/examples.png"),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, "image/png")], png).into_response()
}

pub fn page() -> Html<&'static str> {
    Html(include_str!("../ui/dist/index.html"))
}

pub async fn serve(c: Config, pool: SqlitePool, root: [u8; 32]) -> Result<()> {
    use crate::{oidc as o, passkeys as p};
    let u = Url::parse(&c.issuer)?;
    let wa = WebauthnBuilder::new(u.domain().unwrap(), &u)?
        .rp_name("tkid")
        .timeout(Duration::from_secs(120))
        .build()?;
    let listener = tokio::net::TcpListener::bind(c.listen).await?;
    config::prune(&pool).await?;
    let maintenance = pool.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            if config::prune(&maintenance).await.is_err() {
                eprintln!(r#"{{"event":"prune","result":"failed"}}"#);
            }
        }
    });
    let a = Arc::new(Server {
        c,
        pool,
        root,
        wa,
        pending: Mutex::default(),
        failures: Mutex::default(),
        slots: Semaphore::new(16),
        hashing: Semaphore::new(2),
    });
    let app = Router::new()
        .route("/", get(|| async { page() }))
        .route(
            "/docs/theme.md",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
                    THEME_GUIDE,
                )
            }),
        )
        .route(
            "/docs/image.md",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
                    IMAGE_GUIDE,
                )
            }),
        )
        .route("/docs/img/{name}", get(guide_image))
        .route(
            "/llms.txt",
            get(|| async { ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], LLMS) }),
        )
        .route("/logout", post(logout))
        .route("/admin/theme", get(|| async { page() }))
        .route(
            "/api/v1/admin/themes",
            get(theme::editor::list)
                .post(theme::editor::change)
                .layer(DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        .route("/api/v1/admin/themes/{id}", get(theme::editor::read))
        .route(
            "/api/v1/admin/themes/{id}/export",
            get(theme::editor::export),
        )
        .route("/admin/preview", get(theme::preview))
        .route("/api/v1/theme", get(theme::settings))
        .route("/themes/{id}/{kind}", get(theme::asset))
        .route("/account", get(|| async { page() }))
        .route("/api/v1/passkeys", get(p::account))
        .route(
            "/api/v1/passkeys/{id}",
            axum::routing::delete(p::delete).patch(p::rename),
        )
        .route(
            "/api/v1/consents/{client}",
            axum::routing::delete(o::revoke_consent),
        )
        .route("/enroll", get(|| async { page() }))
        .route("/flow/{id}", get(|| async { page() }))
        .route(
            "/app.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../ui/dist/app.js"),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../ui/dist/app.css"),
                )
            }),
        )
        .route("/api/v1/session", get(info))
        .route("/api/v1/enrollments/redeem", post(p::redeem))
        .route(
            "/api/v1/enrollments/password",
            post(crate::password::enroll),
        )
        .route("/api/v1/passkeys/register/options", post(p::register))
        .route("/api/v1/passkeys/register/finish", post(p::registered))
        .route("/api/v1/login/passkey/options", post(p::login))
        .route("/api/v1/login/passkey/finish", post(p::authenticated))
        .route("/api/v1/login/password", post(crate::password::login))
        .route(
            "/api/v1/password",
            axum::routing::put(crate::password::set).delete(crate::password::remove),
        )
        .route("/.well-known/openid-configuration", get(o::discovery))
        .route("/jwks", get(o::jwks))
        .route("/authorize", get(o::authorize).post(o::authorize))
        .route("/api/v1/flows/{id}", get(o::flow))
        .route("/api/v1/flows/{id}/consent", post(o::consent))
        .route("/continue/{id}", get(o::complete))
        .route("/token", post(o::token))
        .route("/userinfo", get(o::userinfo).post(o::userinfo))
        .layer(DefaultBodyLimit::max(65536))
        .layer(middleware::from_fn_with_state(a.clone(), protect))
        .with_state(a);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

pub fn healthcheck(mut addr: SocketAddr) -> Result<()> {
    use std::io::{Read, Write};
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            std::net::Ipv6Addr::LOCALHOST.into()
        });
    }
    let timeout = Duration::from_secs(2);
    let mut socket = std::net::TcpStream::connect_timeout(&addr, timeout)?;
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))?;
    socket.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut status = [0; 12];
    socket.read_exact(&mut status)?;
    ensure!(&status == b"HTTP/1.1 200", "not ready");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_is_summarised_without_keeping_the_raw_header() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
        assert_eq!(agent(mac).as_deref(), Some("Chrome · macOS"));
        assert_eq!(
            agent(&format!("{mac} Edg/140.0")).as_deref(),
            Some("Edge · macOS")
        );
        let phone = "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 Safari/604.1";
        assert_eq!(agent(phone).as_deref(), Some("Safari · iOS"));
        let android = "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36";
        assert_eq!(agent(android).as_deref(), Some("Chrome · Android"));
        assert_eq!(
            agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0"
            )
            .as_deref(),
            Some("Firefox · Windows")
        );
        assert_eq!(agent("curl/8.7.1"), None);
    }
    #[test]
    fn proxy_ip_requires_one_header_from_trusted_peer() {
        let peer = IpAddr::from([127, 0, 0, 1]);
        let ip = IpAddr::from([192, 0, 2, 1]);
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", "192.0.2.1".parse().unwrap());
        assert_eq!(client_ip(&[], peer, &h), Some(peer));
        assert_eq!(client_ip(&[peer], peer, &h), Some(ip));
        assert_eq!(client_ip(&[ip], peer, &h), None);
        h.append("cf-connecting-ip", "192.0.2.1".parse().unwrap());
        assert_eq!(client_ip(&[peer], peer, &h), None);
    }
    #[test]
    fn wait_doubles_and_caps_at_five_minutes() {
        assert_eq!(
            (1..=11).map(super::backoff).collect::<Vec<_>>(),
            [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]
        );
    }
}
