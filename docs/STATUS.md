# tkid v0.1 1단계 구현 현황

2026-12-28 기준으로 로컬 시험을 마쳤다. 외부 RP 연결과 운영 배포는 아직 검증하지 않았다. 전체 계약과 다음 단계는 [설계서](DESIGN.md)에 있다.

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
cargo clippy -- -D warnings
cargo test
cargo build --locked
node tests/rp.mjs
```

위 명령을 모두 통과했다. `cargo test`는 백오프 단위 시험과 실제 HTTP 통합 시험을 실행한다. 마지막 명령은 같은 RP 흐름만 별도로 재현한다. 스크립트가 target 아래에 일회용 SQLite와 시험용 키 파일을 만들고 루프백의 임시 포트에서 `tkid serve`를 직접 실행한다. 완료 후 프로세스와 임시 자료를 정리한다. 별도 인증서나 외부 서비스, 서버의 인증 우회 기능이 필요 없다.

## 설정과 실행

기본값에 현재 디렉터리의 config.toml, 이어서 환경변수를 적용한다. 아래의 파일 경로는 예시다. 루트 키 파일은 운영자가 별도로 제공하는 **데이터 디렉터리 밖의 읽기 전용 32바이트 원본 파일**이다. 환경변수에 키 값을 넣지 않는다. 파일이 없거나 기존 서명 키를 복호화하지 못하면 시작하지 않는다.

```toml
issuer = "https://tkid.krtokia.dev"
listen = "127.0.0.1:3000"
data_dir = "/var/lib/tkid"
root_key_file = "/etc/tkid/root.key"
trusted_proxies = []
```

- 환경변수는 `TKID_ISSUER`, `TKID_LISTEN`, `TKID_DATA_DIR`, `TKID_ROOT_KEY_FILE`, `TKID_TRUSTED_PROXIES`다. 프록시 IP 여러 개는 쉼표로 구분한다.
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

## 구현과 검증

| 영역 | 확인한 동작 |
| --- | --- |
| OIDC | discovery, JWKS, GET·POST authorize, 폼 token, GET·POST Bearer UserInfo. 공식 PKCE S256 벡터와 누락·plain·오답, 콜백 원문과 유사 호스트·포트·쿼리·이중 인코딩·localhost 차이, 중복 필드, Basic·POST 혼용 거절 |
| 인가와 발급 | 5분 거래, 60초 단일 사용 코드, 동시 교환 한 번만 성공, 재사용 시 연관 토큰 폐기와 감사. prompt=none의 세 오류, 강제 로그인·재동의, max_age=0, 동의 거절·확대·생략, 서명한 힌트와 사용자 대조 |
| 클레임 | ID 토큰 5분, 액세스 토큰 10분. Node.js crypto와 RustCrypto 기반 jsonwebtoken으로 회전 전후 RS256 서명·iss·aud·nonce·auth_time·exp를 검사했다. 변조 거절, UserInfo sub 일치와 범위 밖 정보 제외도 확인했다. |
| 계정과 패스키 | 초기화·초대·등록·계정 선택·로그인명 경로, 다른 origin·RP ID·사용자 핸들·교차 출처·UV 누락·카운터 역행과 반복 거절. 재시작 시 진행 상태 소멸, 마지막 관리자 중지 차단, 사용자 중지와 세션 교체 후 기존 토큰 거절 |
| HTTP와 저장소 | 브라우저별 거래 격리, CSRF·Origin, 쿠키 속성, CSP·no-store, IP 백오프와 프록시 위조 거절, 잘못된 루트 키 거절. SQLx 내장 마이그레이션, WAL·외래 키·쓰기 대기, 시작 시와 5분 간격 만료 자료 정리, 감사 90일 보존 |
| 화면 | Svelte 내장 정적 빌드, 색·글꼴·배치 변수, 발급자·앱·콜백 호스트·범위·거절 버튼 고정. 별도 헤드리스 Chromium 가상 인증기로 375px 화면에서 등록·로그인·동의와 코드 발급을 확인했다. 시험용 HTTPS 요청과 리다이렉트는 로컬에서 중계했다. |

## 설계와의 차이 및 남은 일

- webauthn-rs 0.6.3의 일반 Passkey 등록은 기본적으로 기기 저장을 강제하지 않는다. 브라우저 옵션에 residentKey=required와 requireResidentKey=true를 설정했다. 서버는 UV·서명과 소유 관계를 검증한다. 기기에 실제로 저장됐는지는 등록 응답만으로 보증할 수 없다.
- 두 로그인 경로에서 discoverable 인증 상태와 단일 키 검증 API인 finish_discoverable_authentication_v2를 사용한다. 기기 선택 시 UUID 핸들을 필수로 대조한다. 예비 경로에서는 로그인명과 키 소유자를 대조하고, 핸들이 오면 함께 확인한다. 가짜 ID로 후보를 8개로 맞췄지만 실제 ID 길이와 기기 반응의 차이는 남는다. 진행 상태는 2분, 브라우저별 8건·전체 1,024건으로 제한한다.
- 시험 인증기는 tests/authenticator.mjs에서 시험용 ES256 키와 서명, none 형식 등록 응답을 만든다. 카운터·origin·RP ID·UV를 독립적으로 바꾸기 위해 이 방식을 택했다. 실물 모바일·하드웨어 인증기와 자동완성의 기기별 호환성은 미확인이다.
- 일반 세션은 유휴 30분·절대 12시간이다. 초기 등록과 초대 등록만 구현했다. 로그인 후 추가 패스키 등록·목록·삭제, 계정과 IP를 조합한 제한, 내부 상태 확인 경로는 남았다. IP별 실패 기록과 진행 상태는 재시작 시 초기화된다.
- CLI는 로컬 실행 권한을 신뢰한다. 최근 관리자 인증 검사는 인스턴스의 활성 관리자 세션 기준이다. 개별 CLI 호출자와 브라우저를 연결하는 동작별 승인 절차는 없다. 실제 운영 전 접근 통제와 재인증 절차를 검토해야 한다.
- 2단계의 테마 파일·미리보기, Docker, 백업 명령과 Config OP 시험은 진행하지 않았다. 실제 도메인 인증서, Cloudflare Access·Tunnel 연동, 공식 적합성 시험, 복구·로그아웃·그룹·선택 인증·관리 화면도 이번 범위에서 제외했다.
