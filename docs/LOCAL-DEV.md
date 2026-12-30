# 로컬에서 화면 고치기

로그인 화면을 직접 고치고 싶을 때 쓰는 두 가지 방법이다. 평소에는 **1. 화면 미리보기**만으로 충분하다. 다 고친 뒤 실제 패스키 로그인까지 확인하고 싶으면 **2. 로컬 실제 실행**을 쓴다.

## 고칠 파일

| 파일 | 내용 |
|---|---|
| `ui/src/screen.css` | 모든 화면의 스타일(카드, 버튼, 글자, 배치) |
| `ui/src/motion.css` | 등장·대기·성공 애니메이션과 배경 움직임 |
| `ui/src/App.svelte` | 로그인·등록·동의·계정·오류 화면의 구조와 문구 |
| `ui/src/Backdrop.svelte` | 배경 그림과 배경 효과 |

색·글꼴·배치·배경 그림처럼 테마로 바꿀 수 있는 것은 코드를 고치지 말고 관리자 테마 편집기(`/admin/theme`)나 테마 파일을 쓴다. 테마 형식은 [테마](THEMES.md)와 [AI용 테마 안내서](AI-THEME-GUIDE.md)에 있다.

테마 값은 CSS 변수로 들어온다(색은 `--background`·`--surface`·`--text`·`--accent`·`--button-text`·`--error`·`--focus`·`--mark`, 배치는 `--width`·`--padding`·`--radius`, 글자는 `--font`·`--size`·`--weight`·`--leading`). 새 스타일도 색은 이 변수를 쓰면 모든 테마와 밝게/어둡게에서 함께 바뀐다.

## 1. 화면 미리보기 (Node.js만 필요)

서버 없이 가짜 데이터로 화면을 띄운다. 파일을 저장하면 브라우저가 바로 바뀐다. Rust는 필요 없다.

```sh
git clone https://github.com/krtokia/tkid.git
cd tkid
npm --prefix ui ci
npm --prefix ui run dev
```

브라우저가 `http://localhost:5173/dev.html`을 연다. 위쪽에서 고르는 것:

- 오른쪽 위: 테마(기본 `tkid`와 `examples/themes`의 예제들)
- 화면: 로그인 · 등록 · 동의 · 오류 · 계정
- 밝게/어둡게, 폰(375×812)/데스크톱(1120×760)
- 다시 재생: 패스키 버튼을 누른 뒤의 대기 → 성공 애니메이션을 재생한다
- 아래 English/한국어: 문구 언어

이 페이지(`ui/dev.html`, `ui/src/dev/`)와 `ui/dev/themes.json`은 개발용이라 서버 바이너리에 들어가지 않는다.

## 2. 로컬 실제 실행 (Rust + Node.js)

실제 서버를 `http://localhost:3000`으로 띄워 패스키 등록·로그인·계정 화면을 진짜로 써 본다. 운영 서버는 HTTPS 도메인만 받지만, 개발용으로 정확히 `http://localhost[:포트]`만 예외로 허용한다. 브라우저가 localhost를 안전한 출처로 취급해 패스키가 동작하기 때문이다.

준비물: Rust(rustup, 저장소의 `rust-toolchain.toml`대로 1.101.0이 설치된다), Node.js 24, OpenSSL 개발 헤더와 pkg-config. macOS는 `brew install openssl@3 pkg-config`. [mise](https://mise.jdx.dev)를 쓰면 저장소의 `mise.toml`대로 `mise install` 한 번에 Node.js와 Rust가 맞춰진다. 셸에 mise를 연결하지 않았다면 명령 앞에 `mise exec --`를 붙인다.

```sh
# 화면을 고쳤으면 먼저 화면을 다시 만든다(바이너리에 박히는 파일)
npm --prefix ui ci
npm --prefix ui run build
cargo build

# 개발용 자료는 저장소 밖에 둔다. 루트 키는 데이터 폴더 밖에 있어야 한다.
mkdir -p ~/tkid-dev
head -c 32 /dev/urandom > ~/tkid-dev/root.key
chmod 400 ~/tkid-dev/root.key
export TKID_ISSUER=http://localhost:3000
export TKID_LISTEN=127.0.0.1:3000
export TKID_DATA_DIR=~/tkid-dev/data
export TKID_ROOT_KEY_FILE=~/tkid-dev/root.key

target/debug/tkid init admin admin@example.test --name '관리자'   # 등록 토큰이 한 번 나온다
target/debug/tkid serve
```

브라우저로 `http://localhost:3000/enroll`을 열어 10분 안에 토큰을 넣고 패스키를 만든다. 그 뒤 `http://localhost:3000/`에서 로그인, `http://localhost:3000/admin/theme`에서 테마 편집기를 쓴다.

- 주소는 꼭 `localhost`로 연다. `127.0.0.1`로 열면 주소가 달라 패스키가 거절된다.
- **Chrome을 권장한다.** 로그인 쿠키에 `Secure`가 붙는데, Chrome과 Firefox는 localhost에서 이를 허용한다. Safari는 로그인이 유지되지 않을 수 있다.
- 여기서 만든 패스키는 `localhost` 전용이다. 비밀번호 관리자에 `localhost` 항목으로 남으니 다 쓰면 지워도 된다. 운영 tkid의 패스키와 섞이지 않는다.
- 화면을 또 고치면 `npm --prefix ui run build` → `cargo build` → `tkid serve` 재시작. 그래서 디자인 작업은 1번 미리보기로 하고 여기서는 마무리 확인만 하는 게 편하다.
- 처음부터 다시 하려면 `tkid serve`를 끄고 `~/tkid-dev/data`를 지운다.

## 반영

고친 것을 커밋해 push하면 운영자가 시험(`docs/STATUS.md`의 명령 전체)을 돌리고 배포한다. `ui/dist`는 커밋에 포함되므로 push 전에 `npm --prefix ui run build`를 한 번 돌려 둔다.

예제 테마(`examples/themes`)나 기본 테마를 고쳤다면 미리보기용 목록도 다시 만든다: `TKID_UPDATE_DEV=1 cargo test dev_preview_themes`. 안 맞으면 `cargo test`가 실패해서 알려 준다.
