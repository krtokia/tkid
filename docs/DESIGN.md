# tkid 설계안

2026-12-28 기준 · [구현 현황](STATUS.md) · 첫 발급자(issuer)는 `https://tkid.krtokia.dev`

**첫 성공 기준은 Cloudflare Access로 보호한 시험 앱에 패스키로 들어가는 것**이다.
스택과 배포 환경은 정해졌다. 아래 수치·기본값·버전별 범위는 설계 제안이며, 사용자가 결정한 사항은 [12절](#decisions)에 모았다.

## 1. 목표와 경계

- 한 사람이 한 대의 서버에서 설치·백업·복구할 수 있는 OIDC 제공자(OP)를 만든다. 로그인 화면은 재빌드 없이 바꾼다.
- 공개 주소에서 시작하되 계정과 클라이언트(RP)는 관리자가 등록한다. 공개 회원 가입, 소셜 로그인, 범용 OAuth API 게이트웨이는 제외한다.
- 한 인스턴스에 발급자 하나와 사용자 디렉터리 하나를 둔다. LDAP·SAML·SCIM·다중 테넌트·HA·다중 쓰기 노드는 초기 목표에서 제외한다.
- 개인 시험 앱 → 메모 앱 → 낮은 위험의 서비스 순으로 옮긴다. 중요한 서비스는 복원 훈련과 적합성 시험이 끝나도 별도 승인 전까지 Pocket ID에 둔다.
- 회사에 전달할 때는 별도 인스턴스로 운영할 수 있도록 배포물, 출처·라이선스, 시험 결과, 복구 절차를 함께 제공하는 것이 목표다.

## 2. 구조와 요청 흐름

Proxmox LXC 하나에서 `cloudflared`와 tkid를 실행한다. 브라우저와 RP는 Cloudflare의 공개 HTTPS 주소만 사용한다.
터널에서 같은 LXC의 루프백으로 연결하며, Docker 배포도 호스트의 루프백에만 포트를 공개한다.

| 단일 Rust 바이너리 내부 | 책임 |
| --- | --- |
| Axum / Tokio | 라우팅, 요청 크기 제한, 신뢰 프록시 판정, 속도 제한, 보안 헤더, 요청 ID |
| OIDC | 등록 정보와 요청 검증, 인증 거래, 동의, 코드 교환, 클레임, 서명·공개 키 |
| 계정·인증 | WebAuthn, 복구, 선택적 비밀번호와 TOTP, 세션, 재인증 수준 |
| 정책·관리 | 사용자·그룹·클라이언트 권한 검사, CLI와 관리 API의 공통 변경 절차 |
| 저장소·운영 | SQLx 트랜잭션, 키 접근, 감사 기록, 알림 재시도, 만료 자료 정리 |
| 화면·테마 | 내장한 Svelte 정적 빌드와 검증된 테마 자산 제공, 초안·게시 버전 관리 |

**로그인 한 건의 흐름**

1. RP가 브라우저를 `/authorize`로 보낸다. 서버는 RP와 콜백부터 검증하고 요청 전체를 짧은 서버 거래로 보관한다.
2. 브라우저에 거래를 묶고 기존 세션과 `prompt`·`max_age`를 검사한다. 필요하면 로그인 화면에서 패스키를 검증하고 세션을 교체한다.
3. 서버가 RP 접근 권한을 확인한다. 1자 RP 동의 생략 정책과 재동의 요청을 반영하고 처음이거나 범위가 늘면 검증된 앱 이름·콜백 호스트·전달할 정보와 허용/거절을 표시한다.
4. 허용 시 거래를 한 번만 완료해 코드와 원래의 `state`를 등록 콜백에 보낸다. 거절하면 같은 콜백으로 `access_denied`를 보낸다.
5. RP **서버**가 `/token`에서 클라이언트 인증과 PKCE 검증을 거쳐 코드를 교환한다. RP는 서명·발급자·대상·만료·nonce를 검증하고 자체 세션을 만든다.
6. 추가 정보가 필요하면 RP가 액세스 토큰으로 `/userinfo`를 호출하고 ID 토큰과 `sub`가 같은지 확인한다.

Svelte는 같은 출처의 `/api/v1`에서 화면 상태를 읽고 WebAuthn 브라우저 API를 호출한다. 권한·동의 범위·이동 목적지는 서버가 결정한다.
브라우저에는 불투명한 거래 식별자만 전달하고 로그인 완료는 서버의 리다이렉트로 처리한다. RP 비밀, 서명 키, 발급 토큰은 화면이나 웹 저장소에 두지 않는다.
OIDC 경로는 표준 쿼리·폼·JSON 규칙을 따르고, 내부 JSON API와 구분한다. 알 수 없는 API 경로에 Svelte 문서를 돌려주지 않는다.

### 의존성 확인

crates.io의 철회되지 않은 최신 정식 배포판을 docs.rs와 대조했다. 버전 링크는 배포 메타데이터이며 Rust 열은 패키지가 선언한 최소 버전이다.

| 크레이트 | 확인 버전 | Rust | 적용 시 확인할 점 |
| --- | --- | --- | --- |
| [axum](https://docs.rs/crate/axum/0.8.9) | [0.8.9](https://crates.io/api/v1/crates/axum/0.8.9) | 1.80 | 기본 로그에 쿼리와 인증 정보가 남지 않게 한다. |
| [tokio](https://docs.rs/crate/tokio/1.55.1) | [1.55.1](https://crates.io/api/v1/crates/tokio/1.55.1) | 1.85 | 비싼 해시 계산은 동시 수를 제한한 별도 작업으로 보낸다. |
| [sqlx](https://docs.rs/crate/sqlx/0.9.1/features) | [0.9.1](https://crates.io/api/v1/crates/sqlx/0.9.1) | 1.94.0 | Tokio·SQLite 번들·마이그레이션 기능을 선택하고 SQLite 확장 로딩은 끈다. |
| [webauthn-rs](https://docs.rs/crate/webauthn-rs/0.6.3) | [0.6.3](https://crates.io/api/v1/crates/webauthn-rs/0.6.3) | 1.89 | [Passkey API](https://docs.rs/webauthn-rs/latest/webauthn_rs/struct.Webauthn.html)를 사용하고 진행 상태는 서버에 둔다. |
| [totp-rs](https://docs.rs/crate/totp-rs/6.0.0) | [6.0.0](https://crates.io/api/v1/crates/totp-rs/6.0.0) | 1.88 | 선택 기능이다. 시간 단계 재사용은 DB에서도 막는다. |
| [argon2](https://docs.rs/crate/argon2/0.6.0) | [0.6.0](https://crates.io/api/v1/crates/argon2/0.6.0) | 1.85 | RustCrypto 구현에서 Argon2id와 비용을 명시한다. |

현재 후보 조합은 최소 Rust 1.94.0을 요구한다. 1단계는 Rust 1.101.0과 Cargo.lock의 전이 의존성으로 빌드를 확인했다.
구현 시작 시 버전·보안 공지·라이선스를 재확인하고 Rust 도구 체인과 의존성 잠금 파일을 고정한다.

## 3. 데이터와 비밀

로컬 SQLite에 외래 키 검사, WAL, 쓰기 대기 상한을 적용한다. 시간은 UTC, 식별자는 재사용하지 않는다.
단일 프로세스가 쓰기를 담당하고 인증기 응답이나 외부 알림을 기다리며 DB 잠금을 잡지 않는다.

| 테이블 | 주요 값과 제약 |
| --- | --- |
| `instance_state` | 단일 행에 초기화 완료 여부·등록 세대·고정 issuer·활성 테마 버전을 보관한다. |
| `users` | 무작위 불변 UUID가 공개형 `sub`이자 WebAuthn 사용자 핸들이다. 로그인명·이메일 고유, 확인 시각·활성 상태·관리자 여부·세션 세대 번호를 둔다. |
| `passkeys` | 전역 고유 credential ID, 사용자 FK, 버전이 있는 공개 키·알고리즘·카운터·백업 상태, 별명·마지막 사용 시각. 개인 키는 인증기에 남는다. |
| `recovery_codes` | 사용자·묶음·코드 해시 고유, 발급·소비·폐기 시각. 사용 시 검증용 해시를 지운다. |
| `passwords`, `totp_factors` | 선택 기능의 PHC 해시, 암호화한 TOTP 시드와 키 버전·마지막 성공 단계. 활성화 전 등록 상태에 만료를 둔다. |
| `clients`, `client_redirects` | 고유 client ID, 비밀 해시·인증 방식·허용 범위·활성 상태·정책 버전·skip_consent, 로그인/로그아웃별 등록 URI 원문을 고유하게 저장한다. |
| `groups`, `memberships`, `client_groups` | 그룹 고유 식별자, 사용자와 그룹의 복합 키, RP별 접근 허용 그룹과 노출할 그룹 이름 매핑을 분리한다. |
| `consents` | 사용자·RP별 동의 범위, 정책 버전, 동의·철회 시각. 권한 확대와 정책 변경은 새 동의를 요구한다. |
| `sessions`, `enrollments` | 세션 해시·사용자·인증 방식·시각·용도·세대·만료, 초기 관리자/초대용 토큰 해시·대상·만료·소비 시각 |
| `rp_sessions` | 세션·RP별 고유 sid, 생성·종료 시각. 로그아웃 힌트 대조에만 사용한다. |
| `auth_requests` | 거래 ID, 브라우저 바인딩 해시, 검증한 RP·URI·범위·state·nonce·PKCE·prompt·max_age, 단계·만료. 완료 후 임시 값 삭제 |
| `authorization_codes` | 코드 해시, 거래별 유일성, 사용자·세션·RP·URI·범위·challenge·nonce·인증 시각, 만료·교환 시각 |
| `access_tokens` | 불투명 토큰 해시, 원본 코드 FK, 세션·사용자·RP·범위·정책 버전, 만료·폐기 시각 |
| `signing_keys` | 고유 `kid`, 공개 JWK, 개인 키 파일 참조, 공개·활성·은퇴 시각. 서명용 활성 키는 하나다. |
| `theme_revisions`, `theme_assets` | 버전별 설정, 자산의 내용 해시·미디어 형식·크기. 파일은 불변으로 보관한다. |
| `audit_events`, `notification_outbox` | 사건 ID·행위자·대상·결과·시각·요청 ID, 알림 대상·종류·재시도 시각. 인증 비밀과 요청 본문 금지 |

- **대조만 하는 값**은 OS 난수로 생성한다. 세션·초대·코드·액세스 토큰·클라이언트 비밀은 각각 256비트, 복구 코드는 개당 128비트 이상이다. 종류를 구분해 SHA-256 해시만 저장하고 비교 시 시간 차이를 줄인다.
- **사람이 정한 비밀번호**는 개별 무작위 솔트와 Argon2id로 저장한다. [RFC 9106 §4](https://www.rfc-editor.org/rfc/rfc9106.html#section-4)의 두 번째 권고안(64 MiB, 3회, 병렬도 4)부터 LXC에서 부하를 재고 동시 작업 수를 정한다. 로그인 때 비용을 갱신한다.
- **다시 읽어야 하는 값** 중 TOTP 시드는 인증된 암호화(AEAD)로 보호한다. 매번 새 nonce를 쓰고 사용자·용도·키 버전을 인증 데이터에 묶는다. 서명 개인 키도 별도 용도의 키로 암호화해 파일에 둔다.
- 루트 암호화 키는 데이터 디렉터리 밖의 읽기 전용 비밀 파일로 주입한다. 용도별 키를 분리하고 버전별로 재암호화한 뒤 이전 키를 은퇴시킨다. 키가 없거나 복호화가 안 되면 시작을 중단한다.
- 이메일·동의 기록과 공개 키 등은 DB에서 읽을 수 있다. 볼륨·백업도 보호한다. WebAuthn 진행 상태는 만료·개수 제한이 있는 서버 메모리에만 두며 재시작 시 처음부터 다시 한다.

## 4. 외부 계약

### OIDC

경로는 고정 issuer 기준이다. [OIDC Core 1.0 정오표 2 반영판](https://openid.net/specs/openid-connect-core-1_0.html) §§2, 3.1, 5, 9, 15와
[Discovery](https://openid.net/specs/openid-connect-discovery-1_0.html) §§3–4를 기준으로 한다. 아래 수명과 S256 의무화는 tkid 정책이다.

| 메서드와 경로 | 동작 |
| --- | --- |
| GET `/.well-known/openid-configuration` | 고정 issuer, 절대 엔드포인트 URL, 지원하는 응답 유형·모드, 인증·서명 방식, subject 유형(public), 범위·클레임·PKCE 메서드를 광고한다. |
| GET `/jwks` | 서명 검증용 공개 RSA 키만 제공한다. `kid`, `use=sig`, `alg=RS256`과 짧은 캐시 수명을 명시한다. |
| GET·POST `/authorize` | 쿼리 또는 폼으로 Authorization Code 요청을 받는다. `response_type=code`, `response_mode=query`만 지원한다. |
| POST `/token` | URL 인코딩 폼, `grant_type=authorization_code`만 허용한다. 성공 시 ID 토큰, Bearer 액세스 토큰, `expires_in`, 실제 범위를 반환한다. |
| GET·POST `/userinfo` | Authorization 헤더의 Bearer만 받는다. 세션·권한을 다시 확인해 `sub`와 허용 클레임을 JSON으로 준다. 무효 토큰은 401과 Bearer 오류로 처리한다. |
| GET·POST `/end_session` (v0.2) | [RP-Initiated Logout](https://openid.net/specs/openid-connect-rpinitiated-1_0.html) 요청을 받아 확인 화면을 연다. 활성화 후에만 discovery에 싣는다. |

**요청 검증과 호환 범위**

- 로그인은 버튼 하나로 기기에서 계정을 선택하는 discoverable 패스키가 기본이다. 지원 시 conditional UI 자동완성을 제공한다. 예비 경로에서만 로그인명을 먼저 받는다.
- 관리자가 CLI로 등록한 1자 RP에만 `skip_consent`를 설정할 수 있다(기본 false). 켜면 동의 화면을 생략하되 `prompt=consent`가 있으면 반드시 동의를 받는다.

- `openid` 필수, `email`, `profile`, 이후 `groups`를 RP별로 허용한다. 미허용 범위는 `invalid_scope`다. `offline_access`와 refresh token은 계획한 버전에서 지원하지 않는다.
- 정적 등록한 기밀 클라이언트만 쓴다. `client_secret_basic`을 우선하고 `client_secret_post`도 지원하되 RP당 하나로 고정한다. 중복 인증과 `none`은 거절한다. 메모 앱이 브라우저 전용이면 서버 중계 또는 공개 클라이언트 지원을 먼저 결정한다.
- [PKCE, RFC 7636 §§4.1–4.6](https://www.rfc-editor.org/rfc/rfc7636.html#section-4)에 따라 모든 RP에 `S256`을 요구한다. 누락·plain·잘못된 challenge는 인가 단계에서 거절한다.
  교환 시 verifier의 허용 문자와 43~128자 길이를 검사하고 SHA-256 결과를 패딩 없는 base64url로 인코딩해 저장한 challenge와 비교한다.
- `state`는 RP가 거래마다 생성·검증하도록 안내하고, 받은 값은 성공·오류에 그대로 돌려준다. 코드 흐름에서 `nonce`는 선택이며 받으면 해당 ID 토큰에 그대로 넣는다. 둘 다 OP의 내부 CSRF 방어와 별개다.
- `prompt=none`은 UI를 띄우지 않는다. 인증·동의·기타 상호작용이 필요하면 각각 `login_required`, `consent_required`, `interaction_required`다. 다른 값과 none을 혼합하면 `invalid_request`다.
- `login`은 새 인증, `consent`는 재동의, `select_account`는 현재 계정 확인 또는 전환을 요구한다. 조합 시 모두 수행한다. `max_age`는 0 이상 초 단위로 검증하고 0이거나 마지막 인증이 너무 오래됐으면 재인증한다.
- `display`, `ui_locales`, `claims_locales`, `acr_values`는 힌트로 받고 미지원 선호는 무시한다. 검증하지 않은 인증 수준을 주장하지 않는다. `id_token_hint`는 발급자·서명·대상·사용자를 확인하며 인증을 대신할 수 없다.
- ID 토큰은 RS256으로만 서명하며 `iss`, 불변 `sub`, 단일 RP `aud`, `iat`, `exp`, 실제 `auth_time`을 넣는다. 수명은 ID 토큰 5분, UserInfo 전용 액세스 토큰 10분으로 제안한다.
- 허용된 `email` 범위에는 이메일과 실제 확인 여부, `profile`에는 이름·로그인명을 넣는다. RP별 전달 목록과 동의 범위의 교집합만 ID 토큰과 UserInfo에 제공한다. 보안상 중요한 권한 판정에 미확인 이메일을 쓰지 않는다.
- Implicit·Hybrid·form_post 응답, 동적 등록, 요청 객체·원격 `request_uri`, 암호화 JWT, 개별 `claims` 요청, introspection·revocation 엔드포인트, 프런트/백채널 로그아웃은 제외한다. discovery에서 `request_uri_parameter_supported=false` 등 기본값과 다른 미지원 기능을 명시한다.
- 잘못된 RP·콜백은 tkid의 오류 화면에서 끝낸다. 안전한 콜백을 확인한 뒤에만 표준 인가 오류를 전달한다. 토큰 오류는 JSON으로 반환하고 클라이언트 인증 실패와 `invalid_grant`를 구분하되 코드 상태는 숨긴다.

**Cloudflare Access와의 계약** — [Generic OIDC 공식 안내](https://developers.cloudflare.com/cloudflare-one/integrations/identity-providers/generic-oidc/)

- 콜백은 `https://<team-name>.cloudflareaccess.com/cdn-cgi/access/callback`이다. 실제 팀 이름으로 치환한 원문 하나를 등록한다.
- Client ID와 비밀, discovery의 `authorization_endpoint`·`token_endpoint`·`jwks_uri`를 각각 Auth·Token·Certificate URL에 대응시킨다. Access의 PKCE 옵션을 켜고 `openid email profile`을 명시한다.
- Access가 지원하는 RS256을 쓰고, 표준 `email`을 ID 토큰에 넣는다. 확인 절차를 마친 사용자만 해당 RP에 허용한다. 사용자 지정 클레임도 ID 토큰에 넣고 Access에 이름을 등록한다.
- **미확인** 항목은 Access가 실제 쓰는 challenge 메서드, 클라이언트 인증 방식, 키 캐시 시간이다. 격리한 연동에서 방식과 성공 여부만 기록한다. S256이 맞지 않으면 전역 정책을 풀지 않고 출시를 보류한다.
- tkid 자체와 OIDC 경로에는 tkid를 요구하는 Access 정책을 걸지 않는다. 로그인 순환을 피하고 기존 Pocket ID로 돌아갈 경로를 보존한다.

### 화면용 API

아래 경로에는 `/api/v1`을 붙인다. 중괄호는 경로 변수, 괄호 속 두 동작은 각각 별도 경로다.

| 메서드와 경로 | 선행 조건과 결과 |
| --- | --- |
| GET `/session`, GET `/flows/{id}` | 자기 세션·CSRF 값과 현재 브라우저에 묶인 거래의 표시 정보만 반환한다. |
| POST `/enrollments/redeem` | 초기 관리자 또는 초대 토큰을 한 번 소비해 대상이 고정된 등록 전용 세션을 연다. |
| POST `/login/passkey/options`, `/login/passkey/finish` | 기기의 계정 선택으로 인증을 시작한다. 로그인명 입력은 예비 경로다. 서명 검증 후 세션을 교체한다. 재인증은 대상 동작과 현재 사용자에 묶는다. |
| GET `/passkeys`, POST `/passkeys/register/options`, `/passkeys/register/finish`, DELETE `/passkeys/{id}` | 본인 기기만 관리한다. 등록 전용 세션은 새 키 추가만 허용한다. 일반 변경은 최근 패스키 인증이 필요하다. |
| POST `/flows/{id}/consent`, POST `/logout` | 서버에 기록한 범위에 허용/거절하거나 현재 세션과 연결된 토큰을 폐기한다. |
| GET `/recovery`, POST `/recovery/generate`, DELETE `/recovery`, POST `/login/recovery` (v0.2) | 남은 개수 조회, 새 묶음 발급, 전체 폐기, 로그인명과 코드로 복구를 수행한다. |
| POST `/login/password`, `/login/totp`, PUT `/password`, POST `/totp/setup`, `/totp/confirm`, DELETE `/totp` (선택) | 패스키로 재인증한 뒤 두 요소를 등록한다. 로그인 1단계에서는 TOTP 확인용 거래만 발급한다. |

관리 API는 v0.3부터 `/api/v1/admin` 아래에 연다. 모든 요청에서 관리자 상태를 다시 확인하고 객체별 권한 검사와 변경 감사를 공통 적용한다.

- `/users`, `/clients`, `/groups`는 GET 목록·POST 생성, 각 `/{id}`는 GET 상세·PATCH 수정이다. 사용자와 RP는 우선 비활성화한다.
- POST `/users/{id}/invite`, PUT `/users/{id}/role`, DELETE `/users/{id}/sessions`, PUT·DELETE `/groups/{id}/members/{user_id}`로 초대·역할·세션·멤버십을 관리한다.
- PUT `/clients/{id}/policy`, POST `/clients/{id}/rotate-secret`, GET `/audit`를 제공한다. 조회 결과에서 비밀과 해시를 제외하고 목록에 페이지 제한을 둔다.
- GET·POST `/themes`, POST `/themes/{id}/preview`, `/themes/{id}/publish`로 초안·미리보기·게시를 관리한다. 서명 키와 초기 관리자 발급은 로컬 CLI에만 둔다.

## 5. 위협과 방어

인터넷 공격자, 악성 RP, 탈취된 브라우저 세션, DB 사본 유출과 잘못된 프록시 구성을 가정한다.
TLS를 끝내는 Cloudflare와 LXC 관리자, 실행 중인 OP는 신뢰 경계 안에 있다. 이들 침해 시 복구 코드와 토큰 노출이나 임의 발급이 가능하다.

### 로그인과 복구

- [WebAuthn Level 3 §§7, 13](https://www.w3.org/TR/webauthn-3/)에 따라 RP ID는 `tkid.krtokia.dev`, 허용 origin은 `https://tkid.krtokia.dev` 하나로 고정한다. 상위 도메인·다른 포트·교차 출처 프레임은 허용하지 않는다.
- v0.1은 버튼 하나로 기기가 계정을 고르는 discoverable 패스키가 기본이다. 지원 브라우저에서 conditional UI 자동완성을 제공하고, 로그인명 입력 후 패스키를 예비로 둔다. 등록과 인증 모두 난수 challenge를 세션·목적과 이미 확인한 경우 사용자에 묶고 2분 내 한 번만 검증한다. 종류, origin, RP ID 해시, 사용자 참여(UP)와 본인 확인(UV), 키 소유 관계, 인증 서명은 서버가 확인한다.
- credential ID 중복을 거절하고, 성공 시 라이브러리의 검증 결과로 백업 상태·서명 카운터를 원자 갱신한다. 둘 다 0인 카운터는 허용하되 기존 양수 값의 역행·반복은 차단하고 조사한다.
- 예비 경로에서는 로그인명 유무에 따른 오류 문구·비용을 맞추고 가짜 credential 목록을 사용한다. 기기별 동작과 목록 크기로 계정 존재가 드러날 잔여 위험을 시험한다.
- IP별 연속 실패 대기는 1초부터 두 배씩 최대 5분까지 늘리고 15분 무실패 시 초기화한다. 요청을 붙잡아 두지 않고 429와 `Retry-After`를 돌려준다.
  계정과 IP 조합, 전체 동시 검증 수도 제한한다. 계정만으로 영구 잠그면 타인이 사용자를 차단할 수 있어 분산 실패는 추가 관찰·알림으로 처리한다.
- **복구 코드 하나만 알아도 계정을 넘겨받을 수 있다.** [Pocket ID PR #1449](https://github.com/pocket-id/pocket-id/pull/1449)는 사실상 장기 비밀번호가 생기고 피싱과 보관 위험이 커진다는 이유로 닫혔다. 우선 독립된 패스키 두 개를 권한다.
- 복구는 인스턴스 스위치와 사용자별 발급 여부를 모두 검사한다. 기본은 꺼짐이며 관리자는 제외한다. 최근 패스키 재인증 후 10개를 한 번만 표시하며 재발급·기능 해제 시 기존 묶음을 폐기한다.
- 성공 시 한 트랜잭션에서 해당 코드 소비, 기존 세션·액세스 토큰·미교환 코드 폐기, 감사와 알림 예약을 마친다. 기존 확인 주소로 즉시 알리고 전송 실패는 재시도·운영 경보로 남긴다. 코드 값은 전송하지 않는다.
- 복구 로그인 직후 10분짜리 제한 세션으로 새 패스키 등록 화면을 연다. 동의·코드 발급·관리·연락처 변경을 막는다. 새 키로 다시 인증한 뒤 일반 로그인을 허용하고 분실 키 삭제와 잔여 코드 교체를 안내한다. 공격자가 먼저 새 키를 등록하는 위험은 남는다.
- 비밀번호와 TOTP는 한 스위치로 함께 켜며 단독 비밀번호 로그인은 없다. [RFC 6238](https://www.rfc-editor.org/rfc/rfc6238.html)에 맞춰 30초 단계, 앞뒤 1단계 이내에서 마지막 성공 단계보다 큰 값만 원자 승인한다. 설정 완료 전과 기능 해제 후에는 이 경로를 차단한다.

### 세션과 요청 위조

- 서버 세션 쿠키는 `__Host-tkid`, `Path=/`, `Secure`, `HttpOnly`, `SameSite=Lax`, Domain 생략을 적용한다. 제안 수명은 유휴 30분, 절대 12시간이다. 로그인·재인증·권한 변경 시 이전 식별자를 폐기한다.
- 외부 RP의 최상위 GET에는 세션을 쓸 수 있다. 교차 사이트 POST에서 쿠키가 없으면 기존 세션을 가정하지 않는다. `prompt=none`은 인증 필요 오류로 끝내고, 대화형 요청은 서버 거래를 보존해 같은 출처에서 계속한다.
- 로그인 전에도 별도 브라우저 바인딩을 만든다. 쿠키 기반 변경 API는 세션 귀속 CSRF 값, 정확한 Origin, 요청 형식을 검사한다. 타 출처 CORS를 열지 않는다. OIDC 진입점은 별도 프로토콜 검증을 거치며 GET만으로 동의·로그아웃을 확정하지 않는다.
- v0.2부터 RP별 불투명한 세션 식별자 `sid`를 ID 토큰에 넣고 세션과의 매핑을 종료 후 10분까지 유지한다. 로그아웃 힌트는 서명·issuer·audience와 이 연결을 확인한다. 만료된 힌트는 최근 세션 대조에만 쓴다. 사용자 확인 후 로그아웃하고, RP가 확인되고 별도 등록한 종료 URI와 정확히 일치할 때만 `state`를 돌려보낸다.
- 일반 로그아웃은 OP 세션과 연결된 서버 토큰을 끊는다. 이미 검증된 ID 토큰이나 Access·각 RP 세션은 독립적이므로 긴급 차단 시 해당 서비스에서도 세션을 끊는다.

### 전달 경로와 발급물

- [OAuth 보안 권고 RFC 9700 §§2.1, 4.1, 4.8](https://www.rfc-editor.org/rfc/rfc9700.html)에 따라 등록 당시 검사한 절대 URI 원문과 요청 값을 문자열로 정확히 대조한다. 와일드카드·fragment·사용자 정보·접두어 비교·임의 정규화는 금지한다.
  HTTPS가 원칙이다. 개발 전용으로 호스트가 정확히 `localhost`일 때만 HTTP를 허용하고 포트·경로·쿼리도 고정한다. 중복 매개변수와 모호한 인코딩은 거절한다.
- 인가 거래는 5분, 코드는 60초다. [RFC 6749 §4.1](https://www.rfc-editor.org/rfc/rfc6749.html#section-4.1)에 따라 교환 시 같은 RP·redirect_uri·PKCE·유효 세션·현재 권한을 확인한다. 조건부 소비와 액세스 토큰 저장을 같은 트랜잭션에서 처리하고 커밋 후에만 응답한다.
- 재교환이 확인되면 거절하고 해당 코드에서 발급한 액세스 토큰도 폐기·감사한다. 이를 위해 사용된 코드 해시는 연관 토큰 만료까지 둔다. Bearer는 만료 전 재사용될 수 있어 UserInfo 이외에서는 받지 않는다.
- 키 회전은 새 공개 키 선게시 → RP 캐시 갱신 확인 → 새 `kid`로 서명 → 이전 토큰 수명·시계 오차·캐시 여유 경과 후 구 키 제거 순이다. 유출 시 즉시 서명을 중단하고 키 교체, RP 통지·캐시 갱신, 세션 전면 폐기를 수행한다.
- 인증 화면·토큰·UserInfo는 `Cache-Control: no-store`, 인증 응답은 `Referrer-Policy: no-referrer`를 사용한다. Cloudflare에도 민감 경로 캐시와 본문 기록을 끈다. 로그에는 URL 쿼리, 쿠키, Authorization, 인증 응답을 남기지 않는다.

## 6. 관리자와 권한

1. **최초 한 번** 로컬 CLI가 초기화 전 상태에서만 10분짜리 등록 토큰을 발급한다. 운영 시 보호된 터미널에서 한 번 전달하고 URL·인자·로그에 넣지 않는다. 재발급은 이전 토큰과 진행 중인 등록을 무효화한다.
2. 초기 화면에서 토큰을 POST로 교환한다. 패스키 등록 성공과 첫 관리자 생성, 초기화 완료 표시는 한 트랜잭션이다. 동시 시도 중 하나만 성공하며 사용자 수가 0이 돼도 초기화를 자동으로 다시 열지 않는다.
3. v0.1은 로컬 CLI로 사용자 초대·중지, 이메일 확인 기록, RP·콜백·범위·비밀 교체를 관리한다. 초대는 특정 사용자용 단기 등록 권한이며 기존 계정을 덮어쓸 수 없다. 1자 RP의 동의 생략은 CLI에서만 명시적으로 켠다(기본 `skip_consent=false`, `prompt=consent` 우선). v0.2에 그룹, v0.3에 관리 화면을 더한다.
4. 관리 변경은 서버의 공통 정책을 통과한다. **관리자 부여·회수는 매번** 기존 관리자가 대상·변경 내용에 묶인 새 패스키 인증으로 승인한다. CLI도 로컬 제어 소켓에서 요청을 만들고 브라우저 승인을 기다린다. 최초 초기화만 예외다.
5. 마지막 활성 관리자의 강등·중지와 마지막 패스키 삭제는 트랜잭션에서 막는다. 비밀 교체·콜백 수정·테마 게시·복구 코드 발급 등은 5분 이내의 패스키 재인증을 요구한다. 권한 변경 시 대상의 세션 세대를 올리고 토큰과 미완료 거래를 무효화한다.

**그룹과 클레임** — RP마다 전체 활성 사용자 허용 또는 특정 그룹 중 하나 이상 소속을 명시한다. 미설정은 거부한다.
별도로 `groups` 범위에 동의한 경우에만 실제 소속과 RP별 공개 목록의 교집합을 외부 이름 배열로 넣는다. 내부 관리자 역할은 자동으로 내보내지 않는다.
예를 들어 메모 앱에서만 `memo-editors`를 `editors`로 공개하면 Access에는 이 값이 전달되지 않는다.
그룹 탈퇴·접근 정책 수정 시 영향받는 권한과 동의를 재평가하고 이전 코드·토큰을 무효화한다.

**이메일 확인** — 첫 배포에서는 관리자가 별도 경로로 소유를 확인하고 CLI로 근거와 시각을 기록한다.
단순 입력으로 `email_verified=true`를 주지 않는다. 변경 시 확인과 기존 세션을 무효화하며 재확인 전에는 Access 연결과 복구 코드 사용을 막는다.

## 7. 테마를 바꾸는 방법

테마 하나는 버전이 있는 `theme.toml`과 로컬 자산 묶음이다. v0.1부터 로그인·동의·오류 화면이 같은 설정을 사용한다.
스키마와 기본 테마를 바이너리에 내장한다. 구체적인 색상이나 화면 구성은 사용자 선택으로 남긴다.

| 설정 영역 | 허용 값과 제한 |
| --- | --- |
| `schema_version`, `name` | 지원하는 스키마 번호와 관리용 이름. 모르는 필드나 버전은 게시 전에 거절한다. |
| `background` | 단색·정해진 그라데이션·등록된 이미지 ID, 정렬·맞춤 방식·오버레이 농도 |
| `colors` | 배경·표면·본문·강조·오류·포커스의 밝은/어두운 모드별 색상. 파싱한 색 값만 반영한다. |
| `typography` | 시스템 글꼴 또는 검증한 로컬 WOFF2 ID, 제한된 크기·굵기·행간 |
| `layout` | 중앙·좌우 분할 등 내장 배치, 카드 폭·여백·모서리·모바일 배치의 허용 범위 |
| `copy.<locale>` | 제목·환영 문구·도움말의 길이 제한 일반 텍스트. 빠진 문구는 기본 번역을 쓴다. |

- Svelte 컴포넌트는 검증한 값을 미리 정한 속성과 CSS 변수에만 연결한다. 스타일은 같은 출처의 버전별 스타일시트로 제공한다. 임의 CSS·HTML·스크립트·외부 URL·SVG·원격 폰트는 받지 않는다.
- 임의 CSS도 버튼을 가리거나 외부 요청을 유발할 수 있다. 발급자·앱 이름·동의 범위·거절 버튼·복구 경고는 고정 영역에 두고 테마가 숨기거나 문구를 바꾸지 못하게 한다.
- 파일명 대신 자산 ID를 참조한다. 경로 이탈·심볼릭 링크를 거절하고 파일 형식·총량·해상도를 제한한다. 이미지는 디코딩 후 재인코딩하고 글꼴은 검증을 통과한 자산만 허용한다.
- CSP는 기본 차단 후 필요한 스크립트·스타일·연결·이미지·폰트만 `self`로 연다. `base-uri`, `object-src`, `frame-ancestors`는 `none`, `form-action`은 `self`다. MIME 추측도 차단한다.
- CLI로 초안을 가져오고 관리자 전용 미리보기에서 실제 컴포넌트에 가짜 사용자·앱을 넣는다. 인증 요청과 전송은 비활성화한다. 모바일·데스크톱, 긴 문구, 오류·동의·복구, 두 색상 모드, 대비·키보드 포커스를 확인한다.
- 게시 시 검증한 불변 버전으로 포인터만 원자 전환한다. 실패하면 현재 버전을 유지하고 이전 버전으로 되돌릴 수 있다. 활성 파일 손상 시 내장 기본 테마로 복귀해 관리자가 다시 로그인할 수 있게 한다.

## 8. 설정과 운영

- 기본값 → `config.toml` → `TKID_` 환경변수 순으로 적용한다. 예를 들어 `TKID_ISSUER`, `TKID_LISTEN`, `TKID_DATA_DIR`, `TKID_TRUSTED_PROXIES`를 둔다. 비밀은 환경변수에 값 대신 파일 경로만 받는다.
- issuer에서 WebAuthn origin과 RP ID를 고정한다. Host·Forwarded로 재구성하지 않는다. 초기화 후 주소 변경은 RP 재설정과 패스키 재등록 영향을 검토한 이전 절차로만 허용한다.
- [Cloudflare 헤더 문서](https://developers.cloudflare.com/fundamentals/reference/http-headers/#cf-connecting-ip)에 따라 원본 접속을 터널로 한정하고 **직접 연결한 피어**가 지정한 프록시일 때만 단일 유효 `CF-Connecting-IP`를 사용한다.
  프록시 모드에서 다른 피어, 누락·중복·비정상 헤더는 거절한다. 직접 모드는 소켓 IP만 쓴다. 임의 X-Forwarded-For와 같은 영역 Worker의 헤더 변경을 허용하지 않는다. Docker의 실제 피어와 우회 접속 차단을 배포 때 검증한다.
- 데이터 디렉터리 제안은 `/var/lib/tkid`다. DB와 WAL, 암호화한 키 파일, 테마 자산을 전용 계정으로 관리한다. Docker에서는 이 경로만 쓰기 가능한 영속 볼륨으로 두고 설정과 비밀은 읽기 전용 마운트로 분리한다.
- 구조화한 운영 로그는 표준 출력으로, 로그인·복구·관리·동의·키 변경·재사용 탐지는 감사 테이블로 보낸다. IP는 남용 탐지에 필요한 기간만 보관하고 감사에는 축약한다. 제안 보존 기간은 운영 14일, 감사 90일이다. DB 관리자에 대한 변조 방지는 별도 외부 보관이 필요하다.
- 내부 전용 GET `/health/live`는 프로세스 응답, `/health/ready`는 DB·스키마·서명 키·설정 준비 여부를 200/503으로만 알린다. 디스크 부족, 시계 오차, 알림 적체, 백업 실패를 경보로 연결한다.

**백업과 복원**

1. 매일과 업그레이드 직전에 [SQLite Online Backup API](https://www.sqlite.org/backup.html)로 일관된 사본을 만든다. WAL 사용 중 DB 파일만 복사하지 않는다. SQLx에서 쓸 백업 바인딩은 구현 전 검증한다.
2. 스냅샷 동안 키 교체·테마 게시와 자산 삭제를 멈춘다. 참조한 암호화 키 파일·자산·설정·스키마 버전을 함께 암호화해 별도 위치에 둔다. 복호화에 필요한 루트 키는 독립된 경로에 보관하고 과거 백업의 키 버전도 관리한다.
3. 격리 환경에서 무결성·외래 키, 서명과 JWKS 일치, 복호화, 패스키 로그인까지 복원 훈련을 한다. 운영 복구 때는 트래픽을 열기 전에 세션·거래·코드·토큰·초대·복구 묶음을 전부 무효화한다.
4. 백업 이후 해제된 권한·분실 패스키·교체한 비밀이 되살아날 수 있다. 외부 기록과 대조하고 불확실한 계정·RP는 중지 후 재등록한다. 재전송 대기 알림도 점검한다.

**업그레이드** 시 인스턴스를 하나만 띄우고 준비 상태를 닫은 뒤 내장 SQLx 마이그레이션을 순서대로 실행한다.
실패하면 시작을 중지한다. 되돌릴 때는 호환되는 이전 바이너리와 업그레이드 직전 사본을 한 쌍으로 복원한다. 역방향 변환을 가정하지 않는다.

## 9. 시험과 출시 판정

단위 시험은 시계와 난수 공급자를 통제한다. 통합 시험은 임시 파일 SQLite와 실제 HTTP 경로를 사용한다.
보안 실패는 응답뿐 아니라 DB 변경 여부, 토큰 발급 여부, 감사·알림 횟수와 로그 비노출까지 검증한다.

| 경로 | 필수 시험 |
| --- | --- |
| 요청 파싱·리다이렉트 | 중복 값, 이중 인코딩, 유사 호스트, 포트·쿼리 차이, localhost 예외, 미등록 콜백으로 오류가 새지 않는지 |
| 인가·동의 | GET·POST, nonce·state 보존, prompt 조합, max_age 경계, 동의 거절·확대, 다른 탭·사용자의 거래 바꿔치기 |
| 코드·토큰 | [PKCE 공식 벡터](https://www.rfc-editor.org/rfc/rfc7636.html#appendix-B), 누락·강등·틀린 verifier, 두 인증 방식 혼용, RP 교차 교환, 만료·동시 교환 중 한 번만 성공, 재사용 후 폐기 |
| 서명·클레임 | 독립 RP로 iss·aud·서명·nonce·auth_time·만료 검증, 구/신 키 중첩, 변조·잘못된 alg 거절, UserInfo의 sub 일치, 동의 밖 정보 미노출 |
| 패스키 | [WebDriver 가상 인증기](https://www.w3.org/TR/webauthn-3/#sctn-automation)로 등록→인증→삭제, UV 실패·취소·분실을 재현한다. 통합 시험에서 다른 origin·RP ID·계정·용도, 재전송·카운터 역행·서버 재시작을 검증한다. |
| 복구·선택 인증 | 10개 최초 한 번 표시, 해시만 저장, 동시 소비·재발급·끄기, 등록 전용 권한 우회, 알림 장애, TOTP 시계 경계·재사용, 비밀번호 단독 거부, 해시 과부하 |
| 세션·관리 | 쿠키 속성·고정 공격·CSRF·로그아웃 위조, 만료와 회전, 초기화 경쟁, 타 사용자 기기 접근, 재인증 우회, 마지막 관리자 동시 강등, 탈퇴한 그룹의 권한 제거 |
| 프록시·운영 | 헤더 위조·직접 접속·IP 백오프·NAT 공유, 비밀 로그 검사, 디스크 부족, 잘못된 키, 구버전 DB 이전·실패 복구, 백업 후 소비된 코드가 복원돼도 거절되는지 |
| 테마·브라우저 | HTML·CSS·외부 요청·경로 이탈·과대 파일, CSP, 포커스·대비·작은 화면, 게시와 복귀, 실제 모바일 패스키와 하드웨어 키 각각 확인 |

### OpenID Foundation 공식 Conformance Suite

[OP 시험 안내](https://openid.net/certification/connect_op_testing/)와 [로그아웃 시험 안내](https://openid.net/certification/connect_op_logout_testing/)를 따른다.
운영과 분리한 공개 HTTPS 시험 issuer, 가상 사용자, 시험 전용 RP를 사용한다. 시험 도구로 운영 비밀을 보내지 않는다.

- 정적 등록이므로 `client_secret_basic` 두 개와 `client_secret_post` 한 개를 등록한다. 공식 호스팅 환경의 콜백은 `https://www.certification.openid.net/test/a/<ALIAS>/callback`이며 실행 시 실제 값과 대조한다.
- **v0.1**에 Config OP 전체를 통과하고 Basic OP 전체를 처음 실행해 차이를 기록한다. 도구가 모든 양성 사례에 S256을 보내는지는 미확인이다. 충돌 시 시험 설정·버전과 재현 절차를 남기고 통과로 계산하지 않는다.
- **v0.2**에 Basic OP와 Config OP 전체 통과를 요구하고 RP-Initiated Logout OP도 실행한다. **v0.3**부터 세 프로파일 모두 회귀 시험한다. 지원하지 않는 Dynamic·Implicit·Hybrid·Form Post OP는 제외한다.
- 출시 후보마다 도구 버전·설정·결과와 민감 정보를 지운 증거를 보관한다. FAILED·INTERRUPTED는 0건이어야 하며 REVIEW·WARNING·SKIPPED는 사유와 근거를 검토한다. 필수 동작 누락을 건너뛰기로 처리하지 않는다.
- 공식 인증 제출은 별도 결정이다. 로그아웃 인증 제출에는 RP-Initiated 외에 추가 로그아웃 프로파일이 하나 이상 필요하므로 현재 범위에서는 해당 인증을 주장하지 않는다.

## 10. 단계별 완료 기준

각 단계에서는 앞 단계의 보안 시험을 다시 통과해야 한다. v0.1 1단계의 로컬 시험 결과는 [구현 현황](STATUS.md)에 기록한다.

| 단계 | 범위 | 다음 단계로 넘어가는 조건 |
| --- | --- | --- |
| v0.1 · 1단계(이번) | 단일 바이너리, CLI 초기화와 사용자·RP·키 관리, 패스키, 동의, 코드 흐름·UserInfo, 기본 화면과 감사 | 임시 DB와 소프트웨어 인증기로 HTTP 통합 시험, 로컬 시험 RP 로그인 완료 |
| v0.1 · 2단계 | 테마 파일·미리보기, Docker, 백업 명령, Config OP 시험 | LXC와 Tunnel에서 Access의 IdP 테스트와 실제 시험 앱 로그인 성공. 미허용 사용자 거절, 키 회전·복원, 테마 교체와 기본 복귀 확인. Config OP 통과 및 Basic OP 결과 확보 |
| v0.2 · 복구와 두 번째 RP | 복구 코드·알림, 그룹 클레임, RP 로그아웃, 메모 앱 연동 | 패스키 전부 분실부터 새 키 로그인까지 재현. Access와 메모 앱의 권한 격리 및 로그아웃 범위 확인. Basic·Config OP 통과, 로그아웃 결과 확보 |
| v0.3 · 운영 화면 | 관리 API·화면, 테마 게시·복귀, 재인증 승인과 운영 절차 정리 | 관리자 권한 우회 및 동시 변경 시험, 이전 버전 업그레이드·복원 훈련, 세 프로파일 통과. 낮은 위험의 RP 하나를 전환하고 원복 검증 |
| v0.4 후보 · 선택 인증과 전달 준비 | 수요가 있으면 비밀번호+TOTP, 배포·의존성·라이선스 자료 | 기능을 꺼도 패스키 경로 유지, 켰을 때 두 요소 강제, 별도 환경에서 설치·복원 재현. 회사 전달 전 라이선스 고지 확인과 독립 보안 검토 |

이전할 때 RP의 계정 키는 `(iss, sub)`다. Pocket ID와 값이 달라지므로 양쪽 계정 소유를 확인해 연결한다.
같은 이메일만으로 자동 병합하지 않는다. 새 패스키 등록과 원복용 기존 RP 설정을 준비하고 한 번에 한 서비스만 옮긴다.

## 11. 라이선스 결정

자체 코드는 [MIT](../LICENSE)로 배포한다. 재배포 시 저작권·허가 고지를 유지한다.
자체 코드의 라이선스와 별도로 [webauthn-rs의 MPL-2.0](https://crates.io/api/v1/crates/webauthn-rs/0.6.3) 등 의존성과 폰트·이미지의 재배포 조건을 확인한다.
바이너리 전달 전 [Mozilla MPL 안내](https://www.mozilla.org/en-US/MPL/2.0/FAQ/)에 따라 해당 소스 제공 방법과 고지를 점검한다.

<a id="decisions"></a>

## 12. 결정됨

| 항목 | 결정 |
| --- | --- |
| 발급자와 RP ID | `https://tkid.krtokia.dev` 유지. RP ID는 호스트 `tkid.krtokia.dev`이며 변경 시 패스키 재등록을 감수한다. |
| 로그인 | 버튼 하나로 기기가 계정을 고르는 discoverable 패스키가 기본. 지원 시 conditional UI 자동완성도 제공하고 로그인명 후 패스키는 예비로 둔다. |
| 이메일 확인 | 관리자가 CLI로 수동 확인을 기록한다. |
| 관리와 테마 편집 | CLI와 파일부터 시작하고 v0.1 2단계에 미리보기를 포함한다. |
| 라이선스 | MIT |
| 이후 복구 코드 | 기본 끔, 관리자 제외 |
