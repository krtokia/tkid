# tkid 테마 작성 안내 (AI용)

이 문서는 사람 대신 **AI 가 tkid 로그인 화면 테마를 만들 때** 읽는 명세다. tkid 는 패스키 전용 OpenID Connect 로그인 서버이고, 화면 모양은 `theme.toml` 한 장(+선택 자산)으로만 바꾼다. 이 문서는 서버 버전과 함께 배포되므로 여기 적힌 값이 곧 서버가 받는 값이다.

- [배경 그림 참고서](/docs/image.md)에서 배치별 안전 영역, 실제 화면, 이미지 AI 프롬프트를 확인한다.
- 사람용 원문: https://github.com/krtokia/tkid/blob/main/docs/THEMES.md
- 예시: https://github.com/krtokia/tkid/tree/main/examples/themes

## 1. 먼저 알아 둘 원칙

- **바꿀 수 있는 것은 아래 표의 항목뿐이다.** 임의 CSS·HTML·JavaScript·SVG·외부 URL(그림·글꼴 포함)은 어디에도 넣을 수 없다. 모르는 필드가 하나라도 있으면 테마 전체가 거절된다.
- **고정 영역은 테마가 못 바꾼다:** 맨 위 tkid 로고·이름과 발급자 주소, 로그인하려는 앱 이름·주소, 동의 화면의 제공 정보 목록, 허용·거절 버튼, 동의 문구. 피싱 방지용이다. 이 영역을 숨기거나 옮기거나 문구를 바꾸려는 설계는 하지 말 것.
- 바꿀 수 있는 문구는 로그인 화면의 제목·환영 문구·도움말 세 개(한국어·영어)뿐이다.
- 색은 **대비 기준을 통과해야 저장된다**(아래 4절). 예쁜 색이어도 기준 미달이면 거절된다.
- 움직임(애니메이션)은 **정해진 프리셋을 고르고 속도·세기만 조절**한다.

## 2. 결과물 형식

사람에게 넘길 결과물은 둘 중 하나다.

1. **`theme.toml` 텍스트만** (그림·글꼴 없이 단색·그라데이션 배경일 때). 사람이 편집 화면에서 새로 만들기 후 값을 옮기거나, 파일 가져오기로 넣는다.
2. **`theme.tar`** (그림·글꼴이 있을 때): 압축하지 않은 tar, 루트에 `theme.toml` 과 `assets/<자산ID>` 일반 파일만. 디렉터리 항목·링크·참조하지 않은 파일·추가 경로가 있으면 거절된다.
   - 만드는 예: `tar --format=ustar --no-recursion -cf theme.tar theme.toml assets/ridge`

넣는 곳: 관리자로 로그인 → `https://tkid.krtokia.dev/admin/theme` → **파일 → 가져오기**(새 초안이 됨) → 미리보기 확인 → **게시**(패스키 재확인).

## 3. theme.toml 전체 구조

`schema_version` 과 `name` 은 필수다. v2에서는 빈 표라도 `[motion]` 이 있어야 한다. 나머지 절·항목은 생략하면 내장 기본값을 쓴다. 아래는 **기본값 그대로의 전체 예시**다.

```toml
schema_version = 2          # 1 또는 2. 움직임을 쓰려면 2 ([motion] 절 필요, 비어 있어도 됨)
name = "tkid"               # 1~64자, 관리용 이름

[background]
kind = "solid"              # solid | gradient | image
# image = "ridge"           # kind = "image" 일 때만. 자산 ID
align = "center"            # center | left | right | top | bottom (그림 정렬)
fit = "cover"               # cover | contain
overlay = 0                 # 0~80, 그림 위 검정 막 불투명도(%)

[colors.light]              # 밝은 모드
background = "#f1f5fc"      # 페이지 배경
surface = "#ffffff"         # 카드 배경
text = "#16243d"            # 본문 글자
accent = "#2753cb"          # 강조(주 버튼 배경·링크)
error = "#ac2639"           # 오류 글자
focus = "#3164d4"           # 키보드 포커스 테두리
# mark = "#b3202a"          # (선택) 포인트: 로고와 작은 장식. 생략하면 accent 를 쓴다

[colors.dark]               # 어두운 모드(기기 설정을 따름). 항목은 light 와 같다
background = "#0d1526"
surface = "#182339"
text = "#f0f4fe"
accent = "#a5bfff"
error = "#ff9696"
focus = "#91b5ff"

[typography]
font = "system"             # system 또는 WOFF2 자산 ID
size = 16                   # 14~20 (px, 정수)
weight = 400                # 400 | 500 | 600
leading = 1.55              # 1.35~1.9 (줄 간격)

[layout]
placement = "center"        # center(가운데 카드) | split(왼쪽 배경 그림 + 오른쪽 카드)
width = 448                 # 340~560 (카드 폭 px)
padding = 36                # 16~48 (카드 안쪽 여백 px)
radius = 22                 # 0~36 (카드 모서리 px)
mobile = "center"           # center | top (폰에서 카드 위치)

[copy.ko]                   # 비우면 기본 번역
# title = "..."             # 최대 48자
# welcome = "..."           # 최대 160자
# help = "..."              # 최대 120자

[copy.en]                   # 브라우저 언어가 영어일 때

[motion]                    # v2 전용
background = "none"         # none | drift | aurora | kenburns | particles | waves
speed = 100                 # 50~200 (%)
intensity = 65              # 1~100 (%)
entrance = "none"           # none | fade | rise | scale | blur
stagger = false             # true 면 제목·설명·아이콘이 차례로 등장
interaction = "calm"        # calm | lively
waiting = "none"            # none | pulse | ring
success = "none"            # none | check | burst
```

- 색은 반드시 `#RRGGBB` 6자리(알파·이름·rgb() 불가). 치수는 단위 없는 정수.
- 문구에는 HTML·CSS·URL 을 넣을 수 없다. 일반 텍스트만.
- v1 문서에 `[motion]` 을 넣으면 거절된다.

## 4. 색 대비 규칙 (저장 조건)

밝은·어두운 모드 **각각** 카드 배경(`surface`) 기준으로 계산한다(WCAG 상대 휘도 대비).

| 대상 | 최소 대비 |
| --- | --- |
| `text` 대 `surface` | 4.5 |
| `accent` 대 `surface` | 4.5 |
| `error` 대 `surface` | 4.5 |
| `focus` 대 `surface` | 3 |
| `mark` 대 `surface` (적었을 때만) | 3 |

- 주 버튼 글자색(흰색/검정)은 `accent` 를 보고 서버가 자동으로 고른다.
- `background`(페이지 배경)는 대비 검사 대상이 아니지만 카드와 구분되게 고르는 게 좋다.
- 제출 전에 직접 계산해서 확인할 것. 한 모드라도 미달이면 저장이 안 된다.

## 5. 배경

| kind | 모양 |
| --- | --- |
| `solid` | `colors.*.background` 단색 |
| `gradient` | 135° 선형 그라데이션: `background` → `accent` 를 24% 섞은 `background`. 별도 색 지정 칸은 없다 |
| `image` | 자산 그림. `align`·`fit`·`overlay` 적용. `placement = "split"` 이면 컨테이너 폭 800px 이상에서 왼쪽 절반, 미만에서 위쪽 띠에 그림 |

## 6. 움직임 (`[motion]`)

| 항목 | 값과 동작 |
| --- | --- |
| `background` | `none` 정지 · `drift` 강조색·포커스색 띠가 천천히 흐름 · `aurora` 빛의 띠 · `kenburns` 그림 천천히 확대·이동(**그림 배경 전용**) · `particles` 오로라 + 떠오르는 빛 입자(최대 72개) · `waves` 물결 |
| `speed` | 50~200%. 배경 이동·등장·대기 속도 |
| `intensity` | 1~100%. 빛 농도, 입자 수·크기, 확대 거리, 흐림 정도, 버튼 들림 |
| `entrance` | 카드 등장: `none` · `fade` · `rise` · `scale` · `blur`. 등장 때 카드 가장자리에 빛이 퍼지고, 화면 전환(로그인→동의→완료) 때도 적용 |
| `stagger` | true 면 제목·설명·아이콘이 순차 등장(최대 약 0.55초 안에 끝남) |
| `interaction` | `calm` 기본 · `lively` 버튼 들림·눌림·물결, 입력 포커스 강조 |
| `waiting` | 패스키 확인 중 버튼 표시: `none` · `pulse` 맥박 · `ring` 회전 |
| `success` | 로그인·등록 성공 순간: `none` · `check` 체크 · `burst` 체크+폭죽(최대 0.72초) |

알아 둘 제약:
- `aurora`·`particles` 의 빛 색은 **고정(청록·자홍·보라 계열)** 이다. 테마 색을 따르지 않으니 어두운 배경·보라/청록 계열 테마와 잘 어울린다. 강조색을 따라가는 효과가 필요하면 `drift` 를 쓴다.
- 기기에서 "동작 줄이기"를 켜면 모든 움직임이 꺼진다. 움직임 없이도 보기 좋은지 함께 생각할 것.
- 고정 영역(앱 정보·동의 목록·거절 버튼)에는 등장 효과가 적용되지 않는다.

## 7. 자산 (그림·글꼴)

- 자산 ID: 영문자·숫자·`_`·`-` 1~48자. 파일은 `assets/<ID>` 로 **확장자 없이** 둔다. 테마에서 `image = "<ID>"`, `font = "<ID>"` 로 참조.
- 그림: PNG·JPEG·WebP, 파일 1개 6 MiB 이하, 변 4096px·800만 화소 이하. 서버가 PNG 로 다시 인코딩한다(결과 12 MiB 이하). 배경용이면 1600~2400px 폭이면 충분하다.
- 글꼴: WOFF2 1개, 2 MiB 이하, 단일 글꼴. SVG 글리프 불가. 라이선스상 재배포 가능한 글꼴만. 보안 정보와 버튼은 글꼴 설정과 무관하게 시스템 글꼴로 나온다.
- `theme.toml` 은 64 KiB 이하. 참조하지 않는 자산 파일이 들어 있으면 거절된다.

## 8. 완성 예시

### 단색·움직임 없는 차분한 테마
```toml
schema_version = 2
name = "Paper"

[colors.light]
background = "#f6f3ea"
surface = "#fffdf8"
text = "#2b2620"
accent = "#8a4b1c"
error = "#a3262a"
focus = "#9a5a2a"

[colors.dark]
background = "#1b1814"
surface = "#26221d"
text = "#f4efe6"
accent = "#f0b37e"
error = "#ff9a8f"
focus = "#e8a874"

[layout]
radius = 12

[copy.ko]
title = "어서 오세요"

[motion]
entrance = "fade"
```

### 화려한 테마 (서버 예시 Prism)
```toml
schema_version = 2
name = "Prism"

[background]
kind = "gradient"

[colors.light]
background = "#201554"
surface = "#faf9ff"
text = "#241555"
accent = "#6533de"
focus = "#7642d7"

[colors.dark]
background = "#0b0732"
surface = "#1b1642"
text = "#faf8ff"
accent = "#75f5e1"
focus = "#be98ff"

[layout]
width = 416
radius = 32
padding = 32

[copy.ko]
title = "다시 만나 반가워요"
welcome = "패스키로 나만의 공간을 열어 보세요."

[copy.en]
title = "Welcome back"
welcome = "Unlock your space with a passkey."

[motion]
background = "particles"
speed = 125
intensity = 100
entrance = "scale"
stagger = true
interaction = "lively"
waiting = "ring"
success = "burst"
```

### 그림 배경 + 좌우 분할 (tar 로 넘김)
```toml
schema_version = 2
name = "Valley"

[background]
kind = "image"
image = "ridge"            # tar 안 assets/ridge
align = "center"
fit = "cover"
overlay = 4

[layout]
placement = "split"
mobile = "top"

[motion]
background = "kenburns"
speed = 80
intensity = 40
entrance = "rise"
```

## 9. 넘기기 전 점검표

- [ ] `schema_version`·`name` 있음, 움직임을 썼다면 `schema_version = 2`
- [ ] 표에 없는 필드·절 없음, 값이 허용 목록·범위 안
- [ ] 색은 전부 `#RRGGBB`, 두 모드 모두 대비 기준 통과(계산값을 함께 적어 주면 좋다)
- [ ] `kenburns` 는 `kind = "image"` 일 때만
- [ ] 문구 길이 제한(48/160/120자) 안, HTML·URL 없음
- [ ] 자산을 쓰면 tar 루트에 `theme.toml` + `assets/<ID>` 만, ID 와 참조 일치
- [ ] 고정 영역(로고·앱 정보·동의·거절 버튼)을 바꾸려는 내용 없음
