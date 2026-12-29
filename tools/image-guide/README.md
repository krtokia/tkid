# 배경 참고서 그림 다시 만들기

저장소 루트에서 실행한다. Node.js 24, Python 3.11 이상(표준 tomllib), 설치된 ui 의존성, playwright-core, 헤드리스 Chromium과 한글 시스템 글꼴이 필요하다. 이 저장소의 tests/screenshots.mjs와 같은 환경변수를 받는다.

```sh
npm --prefix ui run build
mkdir -p target/image-guide
export TMPDIR="$PWD/target/image-guide"
export PLAYWRIGHT_MODULE=/path/to/playwright-core/index.mjs
export CHROMIUM=/path/to/chromium
node tools/image-guide/generate.mjs
```

Node에서 playwright-core를 직접 찾을 수 있거나 Playwright 기본 브라우저가 설치되어 있다면 해당 변수는 생략한다. 수록본은 playwright-core 1.66.1, Linux Chromium 158.0.8127.0, DejaVu Sans와 Noto Sans CJK가 있는 환경에서 만들었다. 글꼴과 브라우저가 달라지면 줄바꿈과 수치가 달라질 수 있다.

- `generate.mjs`가 Playwright로 모든 요청을 가로채 로컬 `ui/dist`의 실제 App을 `/admin/preview`에서 구동한다. 서버·DB·계정이 필요 없다. 테마 응답은 내장 기본값과 편집기의 previewStyle을 쓰고, 서버 CSS처럼 그림 URL과 vw 여백을 적용한다.
- `draw.mjs`는 Canvas로 격자와 달밤 원화를 그리고 캡처와 측정값으로 비교 그림과 지도를 만든다. 지도에서 폰 세 개는 경계가 거의 같아 375px 선으로 대표한다. 로그인 카드의 외접 사각형을 원본으로 역산해 합친 뒤 빗금을 친다.
- 결과는 `docs/img/*.png` 9개와 `target/image-guide/{center,split}.json`이다. JSON의 화면별 높이와 로그인 카드 위쪽 좌표(top, split에서 mobile=center인 경우 middle), 배경 높이(band)는 CSS px이다. crop과 mask는 원본의 [왼쪽, 위, 폭, 높이] %다.
- 스크립트는 8개 크기 × 두 배치 × 5개 화면에서 추천 영역이 잘리거나 카드와 겹치면 실패한다. PNG 크기도 검사한다. 변경 후 [참고서](../../docs/AI-IMAGE-GUIDE.md)의 수치와 비교하고, 파일명을 바꾸면 src/web.rs의 공개 목록도 갱신한다.
