# 테마 v2와 웹 편집기

AI 에게 테마를 맡길 때는 [AI용 안내서](AI-THEME-GUIDE.md)(서버에서는 `/docs/theme.md`)를 주면 된다. 예시는 모두 `tkid theme validate` 를 통과한다.

[기본값](../src/theme/default.toml), [좌우 분할](../examples/themes/valley/theme.toml), [미니멀 다크](../examples/themes/noir/theme.toml), [Prism](../examples/themes/prism/theme.toml), [금 상감](../examples/themes/inlay/theme.toml)을 참고한다. 관리할 디렉터리에는 theme.toml과 참조하는 자산만 둔다.

배경을 만들거나 고를 때는 [배경 그림 참고서](AI-IMAGE-GUIDE.md)(서버에서는 [이미지 AI용 공개본](/docs/image.md))의 캔버스 지도와 화면별 잘림 표를 참고한다.

## 웹에서 편집하기

1. 관리자 패스키로 로그인하고 **내 패스키 관리 → 테마 편집**으로 이동하거나 `/admin/theme`을 연다. 세션이 없거나 관리자가 아니면 편집 화면과 API 모두 403을 반환한다.
2. 목록에서 게시 표시와 만든 시각을 보고 버전을 선택한다. **새로 만들기**는 내장 기본값에서 시작하고 **복제**는 선택한 저장본의 자산과 설정을 복사한다. 이름을 바꿔도 기존 버전은 보존된다.
3. 움직임·색상·배경·레이아웃·글꼴·문구 탭에서 조정한다. 색상 탭의 수치는 카드와의 실제 대비와 최소 기준이다. 양쪽 모드 중 하나라도 기준에 미달하면 저장할 수 없다. 그림과 글꼴은 놓거나 눌러 선택한다. 서버에서 검증한 뒤 미리보기에 반영하며, 저장할 때도 원본을 재검증한다. 문구 입력을 비우면 기본 번역을 사용한다.
4. 미리보기에서 화면, 밝기, 폰(375×812)과 데스크톱(1120×760), 한국어와 영어를 바꾼다. **다시 재생**은 등장을 다시 보여 준다. 로그인·등록에서는 대기와 완료까지 재생한다. 실제 App 컴포넌트에 편집값과 가상 데이터를 직접 전달하고 인증과 입력은 비활성화한다. iframe과 postMessage를 쓰지 않으며 다른 창의 메시지는 받지 않는다. 화면 폭이 좁으면 미리보기 아래에 폼을 배치한다.
5. **새 초안 저장**으로 변경할 수 없는 새 v2 버전을 만든 후 **게시**한다. 게시·직전으로 되돌리기·기본으로 복귀에는 현재 관리자 세션에서 5분 이내에 받은 패스키 사용자 검증(UV)이 필요하다. 만료되면 **다시 인증**으로 같은 로그인명을 확인하고 보류한 작업을 이어 간다. 다른 관리자의 인증으로 대신할 수 없다. 내장 기본, 게시 중, 직전 버전은 삭제할 수 없다.
6. **파일**에서 선택한 저장본의 `theme.tar`를 내보내거나 새 초안으로 가져온다. 저장 전 변경은 내보내기에 포함되지 않는다. 비압축 tar 루트에 `theme.toml`과 참조한 `assets/<ID>` 일반 파일만 넣는다. 디렉터리 항목, 링크, 중복·추가 경로는 허용하지 않는다. 내보낸 이미지는 저장된 PNG다. 재인코딩 결과가 6 MiB를 넘으면 다시 가져오기 전에 이미지를 6 MiB 이하로 줄여야 한다.

[데스크톱 화면](screenshots/motion/editor-desktop.png) · [폰 화면](screenshots/motion/editor-phone.png)

## CLI와 저장 버전 미리보기

```sh
tkid theme validate examples/themes/valley
id=$(tkid theme import examples/themes/valley)
tkid theme list
tkid theme publish "$id"
tkid theme rollback
tkid theme reset
```

validate는 인스턴스 없이 실행할 수 있다. import는 변경할 수 없는 초안 ID를 반환한다. 게시·직전 버전과 교환·내장 기본 복귀는 5분 안에 관리자 패스키로 로그인한 상태에서 실행한다. 수정한 테마는 다시 가져온다. 게시하지 않은 버전과 자산도 백업에 포함된다.

관리자 세션으로 `/admin/preview?theme=<id>&screen=login&mode=light`를 연다. 내장 테마 ID는 `default`다. screen은 login, enroll, consent, error, account 중 하나이고 mode는 light 또는 dark다. 가상 데이터로 같은 화면을 렌더링하고 입력과 인증을 막는다. 실제 화면은 기기의 색 모드를 따른다.

## 공통 설정

| 설정 | 값 |
| --- | --- |
| schema_version, name | 정수 1 또는 2와 1~64자의 이름이 필수다. v2는 [motion] 표도 필요하다. 나머지는 내장 기본값을 쓴다. 알 수 없는 필드는 거절한다. |
| background | kind는 solid, gradient, image 중 하나다. image일 때만 image에 자산 ID를 넣는다. align은 center, left, right, top, bottom, fit은 cover 또는 contain, overlay는 검정 불투명도 0~80%다. |
| colors.light, colors.dark | background, surface, text, accent, error, focus에 #RRGGBB를 쓴다. 표면 대비 본문·강조·오류 4.5 이상, 포커스 3 이상을 요구한다. 버튼 글자색은 자동으로 고른다. mark(포인트)는 선택 항목으로 로고와 카드 윗선, 목록 표시 같은 작은 장식에 쓴다. 적으면 표면 대비 3 이상이어야 하고 생략하면 accent를 쓴다. |
| typography | font는 system 또는 WOFF2 자산 ID, size는 14~20px, weight는 400·500·600, leading은 1.35~1.9다. 보안 정보와 버튼은 시스템 글꼴로 표시한다. |
| layout | placement는 center 또는 split, width는 340~560px, padding은 16~48px, radius는 0~36px, mobile은 center 또는 top이다. 치수는 단위 없는 정수다. |
| copy.ko, copy.en | 로그인 제목 title 48자, 환영 문구 welcome 160자, 도움말 help 120자까지다. 브라우저 언어가 영어면 en을 쓴다. HTML, CSS, URL을 넣을 수 없다. 동의 문구는 고정한다. |

자산 ID는 영문자, 숫자, 밑줄, 하이픈으로 1~48자다. `assets/ridge`처럼 확장자 없이 둔다. 매니페스트 64 KiB, 이미지 1개 6 MiB, 글꼴 1개 2 MiB까지다. 심볼릭 링크, 하위 경로, 참조하지 않은 파일은 거절한다. PNG·JPEG·WebP는 변당 4096px 및 800만 화소 이하로 제한하고 PNG로 다시 인코딩한다. 결과는 12 MiB까지다. WOFF2는 중간 데이터와 복원 결과를 각각 12 MiB로 제한하며 단일 글꼴을 디코딩하고 글꼴 테이블을 파싱한다. SVG 글리프는 허용하지 않는다. 신뢰할 수 있는 글꼴만 사용한다.

## 움직임

v1 문서는 그대로 가져오고 게시할 수 있다. 기존 원문과 체크섬은 바꾸지 않는다. v1의 `[motion]`은 거절하고 읽을 때 아래 기본값을 적용한다. v2는 빈 `[motion]`도 가능하다. 생략한 항목만 기본값으로 채운다.

```toml
schema_version = 2
name = "기본 움직임"

[motion]
background = "none"
speed = 100
intensity = 65
entrance = "none"
stagger = false
interaction = "calm"
waiting = "none"
success = "none"
```

| 항목 | 값과 동작 |
| --- | --- |
| background | `none` 정지, `drift` 색 흐름, `aurora` 빛의 띠, `kenburns` 그림 확대·이동, `particles` 오로라와 떠오르는 빛 입자, `waves` 물결. 확대·이동은 그림 배경 전용이다. 나머지는 모든 배경과 조합할 수 있다. |
| speed | 정수 50~200%. 배경 이동, 등장, 대기 속도를 조절한다. |
| intensity | 정수 1~100%. 효과에 따라 빛 농도, 입자 수·크기, 확대·이동 거리, 흐림 또는 버튼 들림에 적용한다. |
| entrance, stagger | `none`, `fade`, `rise`, `scale`, `blur` 중 하나. true면 제목·설명·아이콘을 순차 표시한다. 등장 시 카드 가장자리에 빛이 퍼지며 화면 전환 때도 적용된다. |
| interaction | `calm` 기본 반응, `lively` 버튼 들림·눌림·물결과 입력 포커스 강조. |
| waiting | `none`, `pulse` 맥박, `ring` 회전. 사용자가 시작한 패스키 확인 중 버튼에 표시한다. |
| success | `none`, `check` 체크, `burst` 체크와 폭죽. 로그인·등록 성공 후 이동이 필요한 경우 최대 720ms를 배정한다. 탭을 숨기거나 동작 줄이기를 쓰면 대기하지 않는다. |

발급자·앱·호스트·동의 정보와 거절 버튼에는 등장 애니메이션을 적용하지 않는다. 제목과 설명 등은 지연 포함 최대 555ms 안에 등장한다. 배경 레이어는 입력을 받지 않는다. 동작 줄이기에서는 키프레임과 전환, 입자 렌더링을 끈다. 숨긴 탭에서는 모든 애니메이션을 멈추고 배경이 화면 밖에 있을 때도 배경 효과와 입자 그리기를 멈춘다. 입자는 최대 72개, 캔버스는 최대 1440×1200이며 requestAnimationFrame으로 그린다.

편집 API는 `/api/v1/admin/themes` 아래에 있다. 변경은 JSON POST로만 받으며, 기존 Origin·세션 CSRF 검사와 감사 기록을 사용한다. 편집기와 실제 화면은 고정된 CSS 속성과 서버가 확인한 로컬 자산만 쓴다. 외부 URL, 임의 스타일·마크업·스크립트는 허용하지 않는다. CSP와 프레임 차단 정책은 유지한다.
