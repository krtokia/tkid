# tkid v0.1 2단계 구현 현황

2026-12-29 기준으로 로컬 시험을 마쳤다. 외부 RP 연결과 운영 배포는 아직 검증하지 않았다. 전체 계약과 다음 단계는 [설계서](DESIGN.md)에 있다.

## 빌드와 재현

Linux, Rust 1.101.0, OpenSSL 개발 헤더와 pkg-config, Node.js 24를 사용했다. 도구 체인과 Cargo·npm 의존성 버전을 저장소에 고정했다. 버전별 이름 없이 같은 버전의 stable만 설치된 작업 컨테이너에서는 아래처럼 확인 후 선택한다.

```sh
. "$HOME/.cargo/env"
rustc +stable --version
# 1.101.0인 경우에만 사용한다.
export RUSTUP_TOOLCHAIN=stable
```

정확한 버전의 도구 체인이 설치돼 있다면 저장소의 rust-toolchain.toml을 그대로 사용한다. 아래는 저장소 루트에서 실행한다. ui/dist는 커밋에 포함되며 화면을 수정할 때는 Rust 빌드 전에 다시 생성한다.

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --locked
node tests/rp.mjs
```

위 명령을 모두 통과했다. `cargo test`는 Rust 단위 시험 15개와 HTTP 통합 시험 17개를 실행한다. 영역마다 별도 서버와 DB를 쓴다. 예를 들어 `cargo test --test http account_keys`로 계정 시험만 재현한다. 마지막 명령은 기존 1단계 전체 RP 흐름을 실행한다. `TKID_TEST_ISSUER=http://localhost:3000 node tests/rp.mjs`로 로컬 개발용 issuer에서도 같은 흐름을 확인했다([로컬에서 화면 고치기](LOCAL-DEV.md)). 앱을 비활성화하는 PKCE 정책 시험은 다음 로그인 시험에 영향을 주지 않도록 별도 DB로 실행한다. 스크립트가 target 아래에 일회용 SQLite와 시험용 키 파일을 만들고 루프백의 임시 포트에서 `tkid serve`를 직접 실행한다. 완료 후 프로세스와 임시 자료를 정리한다. 별도 인증서나 외부 서비스, 서버의 인증 우회 기능이 필요 없다.

## 설정과 실행

기본값에 현재 디렉터리의 config.toml, 이어서 환경변수를 적용한다. 아래의 파일 경로는 예시다. 루트 키 파일은 운영자가 별도로 제공하는 **데이터 디렉터리 밖의 읽기 전용 32바이트 원본 파일**이다. 환경변수에 키 값을 넣지 않는다. 파일이 없거나 기존 서명 키를 복호화하지 못하면 시작하지 않는다.

```toml
issuer = "https://tkid.krtokia.dev"
listen = "127.0.0.1:3000"
data_dir = "/var/lib/tkid"
root_key_file = "/etc/tkid/root.key"
trusted_proxies = []
```

- 환경변수는 `TKID_ISSUER`, `TKID_LISTEN`, `TKID_DATA_DIR`, `TKID_ROOT_KEY_FILE`, `TKID_TRUSTED_PROXIES`, `TKID_PASSWORD_LOGIN`이다. 마지막 것은 비밀번호 로그인(선택, 기본 `false`)을 켠다. `config.toml`에서는 `password_login = true`다. 프록시 IP 여러 개는 쉼표로 구분한다.
- issuer는 마지막 슬래시가 없는 단일 HTTPS 출처이며 DB에 고정한다. RP ID는 호스트 부분이다. 임의의 Host·Forwarded로 재구성하지 않는다. HTTP 리스너 앞에서 고정 출처의 TLS를 종료해야 브라우저에서 Secure 쿠키와 패스키를 사용할 수 있다.
- 직접 모드는 소켓 IP만 쓴다. 프록시 목록을 설정하면 등록 피어에서 온 단일 유효 CF-Connecting-IP만 허용한다. CF-Worker가 있는 요청은 거절한다. 프록시 외의 원본 접근 차단과 헤더 덮어쓰기는 배포 환경에서도 확인해야 한다.
- 동일한 디렉터리와 설정을 쓰는 보호된 로컬 터미널에서 CLI를 실행한다. 아래의 계정과 콜백은 시험 예시다. 초기화·초대·클라이언트 추가·비밀 교체의 일회성 출력은 로그나 명령 인자, URL에 넣지 않는다.

```sh
target/debug/tkid init admin admin@example.test --name '관리자'
target/debug/tkid serve
```

1. issuer의 `/enroll`에서 10분 안에 등록 토큰을 입력하고 패스키를 만든다. 성공 시 첫 관리자 생성과 초기화 완료를 한 트랜잭션으로 확정한다. 완료 전 init을 다시 실행하면 이전 토큰과 진행 중인 등록을 무효화한다. 완료 후 재초기화는 거절한다.
2. `/`에서 패스키로 로그인한다. 지원 브라우저에서는 자동완성도 사용한다. 로그인명을 먼저 입력하려면 ‘로그인명으로 찾기’를 연다. 초대받은 사용자도 동일한 등록 절차를 거친다.
3. 관리자가 별도로 소유를 확인한 뒤 verify-email에 민감하지 않은 근거를 기록한다. 이메일 확인이 필요한 RP는 `--require-verified true`를 지정한다.

```sh
target/debug/tkid user invite guest guest@example.test
target/debug/tkid user list
target/debug/tkid user verify-email guest --evidence '시험 계정 대면 확인'
target/debug/tkid user disable guest
target/debug/tkid client add sample --name '시험 앱' \
  --redirect https://rp.example.test/callback --scope 'openid email profile' \
  --auth client_secret_basic --require-verified true
target/debug/tkid client list
target/debug/tkid client set sample --auth client_secret_post --scope 'openid email'
target/debug/tkid client set sample --redirect https://rp.example.test/new-callback
target/debug/tkid client rotate-secret sample
```

클라이언트는 기본적으로 일반 RP이며 동의를 받는다. 관리자가 직접 관리하는 1자 앱에만 `client set sample --first-party true --skip-consent true`를 사용한다. `prompt=consent`가 우선한다. `--redirect`는 반복할 수 있고 set에서 지정하면 목록 전체를 교체한다. 정책 변경·비밀 교체 시 이전 정책의 코드·토큰·동의는 사용할 수 없다. 콜백 수정과 비밀 교체는 5분 이내의 활성 관리자 패스키 로그인을 추가로 확인한다.

### 서명 키 회전

1. `target/debug/tkid key rotate`로 새 공개 키를 선게시한다. 명령은 공개 식별자 kid를 반환한다. 기존 키가 계속 서명한다.
2. RP가 `/jwks`의 두 키를 볼 수 있는지 확인한 뒤 `target/debug/tkid key rotate --activate <새-kid>`를 실행한다. 캐시 갱신 확인은 운영자가 맡는다.
3. 이전 토큰 수명과 시계 오차, RP 캐시 여유가 모두 지난 후 `target/debug/tkid key rotate --remove <이전-kid>`를 실행한다. 은퇴 후 최소 10분은 제거를 거절한다. JWKS 응답의 캐시 수명은 60초다.

## 계정과 재등록

로그인 후 `/account`에서 패스키 이름과 등록일·마지막 사용일을 조회하고 이름을 바꾼다. 1단계 키의 생성 시각은 남아 있는 등록 감사 기록에서 가져온다. 기록이 없으면 대시로 표시한다. 추가·삭제에는 5분 이내의 UV 인증이 필요하며 추가 완료 때도 다시 검사한다. 기존 credential ID를 excludeCredentials에 넣고 DB에서 중복을 거절한다. 마지막 키는 삭제할 수 없다.

```sh
target/debug/tkid user passkeys guest
target/debug/tkid user enroll guest
target/debug/tkid user enroll guest --revoke-others
```

두 enroll 명령 중 하나만 선택한다. 신원 확인을 마친 관리자가 보호된 터미널에서 발급한 일회용 등록권은 발급 시점부터 10분간 유효하다(기존 계정의 재등록). 새 사용자 초대(`user invite`)는 사람에게 전달하고 기다려야 하므로 7일간 유효하다. 어느 쪽이든 토큰을 넣은 뒤에는 그 브라우저에서 한 시간 안에 등록을 마쳐야 한다. 재발급은 진행 중인 등록도 취소한다. 사용자는 /enroll에서 새 기기를 등록하고 다시 로그인한다. 기본 동작은 기존 키를 유지한다. --revoke-others는 새 키를 저장한 트랜잭션에서 다른 키를 지우고 사용자의 세션 세대를 올린다. 등록권 발급과 사용, 등록·변경·삭제·교체 및 로그아웃을 감사한다.

계정 화면의 로그아웃은 `POST /logout`에 정확한 Origin·JSON 형식·세션 CSRF 값을 요구한다. 연결된 거래·코드·액세스 토큰과 세션 행을 삭제하고 두 쿠키를 만료시킨다. 이미 전달한 ID 토큰과 RP 세션은 독립적으로 남는다.

## 테마·배포·백업

- [테마 명세·웹 편집기·CLI](THEMES.md)에 따라 초안을 가져와 관리자 전용 미리보기로 확인한다. 내장 기본과 valley·noir의 로그인·동의, 375px·1280px, 밝은·어두운 모드 조합 [24장](screenshots/)을 저장했다. [캡처 스크립트](../tests/screenshots.mjs)는 playwright-core 및 로컬 Chromium이 필요하다. `PLAYWRIGHT_MODULE`에 모듈 진입점, `CHROMIUM`에 실행 파일의 절대 경로를 주고 `node tests/screenshots.mjs`를 실행한다.
- [Docker 실행과 업그레이드](DEPLOY.md)에 볼륨·루트 키·Tunnel 설정을 정리했다. 이미지 태그와 다이제스트를 고정했다. Rust 1.101.0 공식 이미지 태그가 없어 빌더는 1.100.1 기반이며 rust-toolchain.toml에 따라 실제 컴파일러 1.101.0을 설치한다.
- `tkid backup <dest-dir>`는 서버 동작 중에도 실행된다. SQLx와 같은 libsqlite3-sys 0.40을 쓰는 rusqlite 0.43의 안전한 온라인 백업 API를 사용했다. 스냅샷·검증·묶음 생성 중 쓰기 트랜잭션을 유지하므로 큰 DB에서는 변경 요청이 지연될 수 있다. 테마 원문과 검증한 자산은 SQLite에 함께 저장한다. 암호화된 서명 키만 별도 파일로 추가한다. tar와 .sha256은 자체 암호화·출처 인증이 없으므로 신뢰하는 암호화 저장소로 옮긴다. 루트 키와 설정은 별도 보관한다.
- 서버를 멈춘 뒤 `tkid restore <archive>`를 실행한다. 별도 디렉터리에서 SHA-256, 파일 종류와 이름, SQLite 무결성·외래 키, issuer, 서명 키 복호화와 공개 키 일치를 검사한다. 세션·거래·코드·액세스 토큰·등록권을 비우고 Linux의 원자적 디렉터리 교환으로 이전 데이터를 옆에 남긴다. 실행 중인 서버와 다른 CLI의 접근은 디렉터리 잠금으로 판별한다.
- [공식 시험 준비](CONFORMANCE.md)에는 배포 후 사용할 두 시험 RP와 콜백 자리, Basic OP 확장 시 주의점을 기록했다.

## 구현과 검증

| 영역 | 확인한 동작 |
| --- | --- |
| OIDC | discovery, JWKS, GET·POST authorize, 폼 token, GET·POST Bearer UserInfo. 공식 PKCE S256 벡터와 누락·plain·오답, 콜백 원문과 유사 호스트·포트·쿼리·이중 인코딩·localhost 차이, 중복 필드, Basic·POST 혼용 거절 |
| 인가와 발급 | 5분 거래, 60초 단일 사용 코드, 동시 교환 한 번만 성공, 재사용 시 연관 토큰 폐기와 감사. prompt=none의 세 오류, 강제 로그인·재동의, max_age=0, 동의 거절·확대·생략, 서명한 힌트와 사용자 대조 |
| 클레임 | ID 토큰 5분, 액세스 토큰 10분. Node.js crypto와 RustCrypto 기반 jsonwebtoken으로 회전 전후 RS256 서명·iss·aud·nonce·auth_time·exp를 검사했다. 변조 거절, UserInfo sub 일치와 범위 밖 정보 제외도 확인했다. |
| 계정과 패스키 | 초기화·초대·등록·계정 선택·로그인명 경로, 다른 origin·RP ID·사용자 핸들·교차 출처·UV 누락·카운터 역행과 반복 거절. 재시작 시 진행 상태 소멸, 마지막 관리자 중지 차단, 사용자 중지와 세션 교체 후 기존 토큰 거절 |
| HTTP와 저장소 | 브라우저별 거래 격리, CSRF·Origin, 쿠키 속성, CSP·no-store, IP 백오프와 프록시 위조 거절, 잘못된 루트 키 거절. SQLx 내장 마이그레이션, WAL·외래 키·쓰기 대기, 시작 시와 5분 간격 만료 자료 정리, 감사 90일 보존 |
| 화면 | Svelte 내장 정적 빌드, 색·글꼴·배치 변수, 발급자·앱·콜백 호스트·범위·거절 버튼 고정. 별도 헤드리스 Chromium 가상 인증기로 375px 화면에서 등록·로그인·동의와 코드 발급을 확인했다. 시험용 HTTPS 요청과 리다이렉트는 로컬에서 중계했다. |
| Docker | 로컬 linux/amd64 빌드 `tkid:local`은 docker image inspect 기준 143,804,527바이트(약 137.1 MiB)다. 읽기 전용 루트 파일 시스템과 시험용 읽기 전용 키 마운트, UID/GID 10001로 실행해 healthy 및 discovery HTTP 200, issuer·jwks_uri, 온라인 백업과 중지 후 복원을 확인했다. 이미지를 푸시하지 않았다. |
| 2단계 계정 | Chromium 가상 인증기로 추가·이름 변경·삭제·로그아웃을 확인했다. HTTP 시험에서 추가 키 로그인·이름 변경·삭제 후 거절, 타인 키와 마지막 키 보호, 최근 인증 만료, 기존 사용자 재등록 두 방식, CSRF 없는 로그아웃 거절과 쿠키·세션·액세스 토큰 무효화 |
| 테마 | 잘못된 버전·필드·색·외부 URL·경로 이탈·링크·과대 이미지·글꼴 거절, 세 이미지 형식 재인코딩, 게시·롤백·초기화·손상 시 기본 복귀, 비관리자 미리보기 거절 |
| 복원 | 서버 실행 중 복원과 다른 루트 키·잘못된 체크섬 거절, 데이터 삭제 후 같은 사용자·RP·키로 로그인·서명 검증, 이전 코드 거절과 이미지 테마 복구 |

## 설계와의 차이 및 남은 일

- webauthn-rs 0.6.3의 일반 Passkey 등록은 기본적으로 기기 저장을 강제하지 않는다. 브라우저 옵션에 residentKey=required와 requireResidentKey=true를 설정했다. 서버는 UV·서명과 소유 관계를 검증한다. 기기에 실제로 저장됐는지는 등록 응답만으로 보증할 수 없다.
- 두 로그인 경로에서 discoverable 인증 상태와 단일 키 검증 API인 finish_discoverable_authentication_v2를 사용한다. 기기 선택 시 UUID 핸들을 필수로 대조한다. 예비 경로에서는 로그인명과 키 소유자를 대조하고, 핸들이 오면 함께 확인한다. 로그인명 경로는 최대 8개를 반환하고 부족하면 가짜 ID로 채운다. 9번째 이후 키는 기기 선택 경로를 사용해야 한다. 실제 ID 길이와 기기 반응의 차이는 남는다. 진행 상태는 2분, 브라우저별 8건·전체 1,024건으로 제한한다.
- 시험 인증기는 tests/authenticator.mjs에서 시험용 ES256 키와 서명, none 형식 등록 응답을 만든다. 카운터·origin·RP ID·UV를 독립적으로 바꾸기 위해 이 방식을 택했다. 실물 모바일·하드웨어 인증기와 자동완성의 기기별 호환성은 미확인이다.
- 일반 세션은 유휴 30분·절대 12시간이다. 계정과 IP를 조합한 제한은 남았다. 상태 확인은 루프백 /healthz와 healthcheck로 프로세스·DB를 함께 검사한다. IP별 실패 기록과 진행 상태는 재시작 시 초기화된다.
- CLI는 로컬 실행 권한을 신뢰한다. 최근 관리자 인증 검사는 인스턴스의 활성 관리자 세션 기준이다. 개별 CLI 호출자와 브라우저를 연결하는 동작별 승인 절차는 없다. 실제 운영 전 접근 통제와 재인증 절차를 검토해야 한다.
- 기존 사용자가 패스키를 모두 잃어도 관리자가 복구할 수 있도록 user enroll은 로컬 실행 권한을 신뢰한다. 발급 터미널 접근과 등록권 전달 경로를 보호해야 한다.
- 공식 Config OP는 공개 배포 후 실행한다. 실제 도메인·인증서, Cloudflare Access·Tunnel 연동, 복구 코드, RP 로그아웃, 그룹, 선택 인증, 테마 이외의 관리 화면과 API는 이번 범위에서 제외했다.

## 2026-12-29 추가: RP 별 PKCE 선택

`tkid client add|set … --pkce-optional true` 로 비밀 있는 RP 에 한해 PKCE 를 안 보낸 인가 요청을 받는다(기본 false = 필수). PKCE 를 일부라도 보내면 기존처럼 S256 을 끝까지 검사한다. PKCE 없이 시작한 코드는 `challenge` 를 빈 문자열로 저장하고, 교환 때 `code_verifier` 가 오면 거절한다. 옵션 변경은 정책 번호를 올려 이전 코드·토큰·동의를 무효화한다. 공식 시험기와 PKCE 를 안 보내는 셀프호스팅 앱용이다. 같이 `--auth` 값을 `client_secret_basic`·`client_secret_post` 로 제한했다(전에는 아무 값이나 저장됐다).

## 2026-12-29 추가: 적합성 시험 1차 결과 반영

- 공식 스위트 5.3.6 Basic OP(`tkid-test`) 1차: 35개 중 PASSED 19 · WARNING 5 · REVIEW 4 · SKIPPED 5 · FAILED 2.
- `claims` 파라미터를 거절하지 않고 무시한다(discovery 는 계속 `claims_parameter_supported: false`). claims-essential 실패 해결.
- 앱으로 돌려보낼 수 없는 오류 화면에 원인을 보인다: 등록 안 된 client_id·redirect_uri 는 "앱으로 돌아갈 수 없습니다 … (invalid client_id or redirect_uri)". 서버는 고정 값만 `<main data-error>` 에 넣고 요청 값은 화면에 넣지 않는다.
- 로그인한 상태로 `/` 에 오면 로그인 화면 대신 계정 화면을 보인다.
- `tkid client disable <id>`: 앱을 끄고 비밀을 폐기한다. 정책 번호를 올려 기존 코드·토큰·동의가 무효가 된다.
- 그대로 둔 경고: id_token 의 email(연동 앱 호환), profile 의 없는 표준 클레임(가짜 값 금지), acr 미발급, userinfo 본문 토큰 미지원.
- 2차 재시험(같은 날): FAILED 0 — PASSED 20 · WARNING 6 · REVIEW 4(사람 확인 대기) · SKIPPED 5(주소·전화 scope, request object, refresh token). 시험용 RP 는 disable 했다.

## 2026-12-29 테마 v2와 관리자 편집기

- [테마 사용법](THEMES.md)에 따라 관리자 계정에서 `/admin/theme`을 연다. [데스크톱](screenshots/motion/editor-desktop.png)과 [375px 폰](screenshots/motion/editor-phone.png)에서 확인했다. 모션·색·배경·배치·글꼴·문구를 실제 화면 컴포넌트에 바로 반영한다. iframe과 창 간 메시지 수신 없이 CSP와 프레임 차단을 유지했다.
- DB 변경은 없다. 기존 v1 원문과 자산을 그대로 읽고 게시하며 웹에서 저장하면 새 v2 초안을 만든다. CLI와 동일한 이미지·글꼴 검증기와 게시 로직을 사용한다. 웹에서는 요청한 세션의 관리자 권한과 최근 UV를 확인한다. 변경 성공은 작업과 같은 트랜잭션에서 감사한다. 관리자 요청이 검증 중 실패한 경우도 기록한다.
- 서버 시험에서 v1 게시, v2 범위·형식, 비로그인·비관리자, CSRF 누락·잘못된 Origin, 잘못된 이미지·글꼴·tar, 최근 인증 만료, 활성·직전 버전 삭제 차단과 감사를 확인했다. 기존 로그인·동의 화면 24개 조합도 다시 실행했다.
- `node tests/screenshots.mjs --motion`은 위와 같은 브라우저 환경에서 [편집기 시험과 녹화](../tests/motion.mjs)를 실행한다. 저장 전 미리보기, 다른 출처와 같은 출처의 메시지 무시, 대비 미달, 다섯 화면 전환, 재생, reduced-motion 에뮬레이션, 탭 숨김 이벤트 모의, 이미지 업로드·저장·tar 왕복, 재인증 후 게시를 검사한다. 실제 운영 서비스는 사용하지 않는다.
- [Valley](screenshots/motion/valley.webm) · [Noir](screenshots/motion/noir.webm) · [Prism](screenshots/motion/prism.webm)에서 로그인 등장 → 패스키 확인 → 성공을 375×812로 녹화했다. 가상 인증기의 자동완성을 끄고 대기 장면을 볼 수 있도록 로컬 시험 중에만 인증 완료 응답 전달을 1.3초 늦췄다. 제품 코드의 성공 연출 대기는 최대 720ms다. ffmpeg가 없어 Chromium의 CDP 캡처와 MediaRecorder로 무음 WebM을 만들었다.
- 새 런타임 라이브러리는 없다. 앱 번들은 Vite 기준 JS 86.03 kB(gzip 32.78 kB), CSS 18.32 kB(gzip 5.22 kB)다.
- **입자 성능**은 로컬 헤드리스 Chromium의 GPU 비활성 환경에서 측정했다. Prism 로그인 화면을 375×812, 입자 72개, 속도 125%, 세기 100%로 두고 녹화를 멈춘 뒤 5초간 측정했다. requestAnimationFrame 평균 약 60.2회/초, 50ms 초과 간격 0회였다. CDP SystemInfo의 렌더러 프로세스 CPU 시간 증가량은 한 코어 기준 약 11.2%, Performance.TaskDuration 기준 메인 스레드 사용 시간은 약 7.0%였다. 가상 화면의 단일 측정값이며 실물 폰의 발열·배터리·GPU 성능은 확인하지 않았다.

## 2026-12-29 배경 그림 참고서

[배경 그림 참고서](AI-IMAGE-GUIDE.md)와 PNG 9장을 바이너리에 포함했다. 로그인 없이 `/docs/image.md`와 `/docs/img/` 아래 지정된 파일을 열 수 있다. [재생성 도구](../tools/image-guide/README.md)로 헤드리스 Chromium에서 8개 크기·두 배치·5개 화면의 카드와 배경을 측정했다. 지도와 안전 영역은 기본 문구·글꼴과 정지 그림 기준이다. DB와 인증 화면 구조는 변경하지 않았다.
