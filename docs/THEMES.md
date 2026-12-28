# 테마 v1

[기본값](../src/theme/default.toml), [좌우 분할](../examples/themes/valley/theme.toml), [미니멀 다크](../examples/themes/noir/theme.toml)를 참고한다. 관리할 디렉터리에는 theme.toml과 참조하는 자산만 둔다.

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

| 설정 | 값 |
| --- | --- |
| schema_version, name | 정수 1과 1~64자의 이름이 필수다. 나머지는 내장 기본값을 쓴다. 알 수 없는 필드는 거절한다. |
| background | kind는 solid, gradient, image 중 하나다. image일 때만 image에 자산 ID를 넣는다. align은 center, left, right, top, bottom, fit은 cover 또는 contain, overlay는 검정 불투명도 0~80%다. |
| colors.light, colors.dark | background, surface, text, accent, error, focus에 #RRGGBB를 쓴다. 표면 대비 본문·강조·오류 4.5 이상, 포커스 3 이상을 요구한다. 버튼 글자색은 자동으로 고른다. |
| typography | font는 system 또는 WOFF2 자산 ID, size는 14~20px, weight는 400·500·600, leading은 1.35~1.9다. 보안 정보와 버튼은 시스템 글꼴로 표시한다. |
| layout | placement는 center 또는 split, width는 340~560px, padding은 16~48px, radius는 0~36px, mobile은 center 또는 top이다. 치수는 단위 없는 정수다. |
| copy.ko, copy.en | 로그인 제목 title 48자, 환영 문구 welcome 160자, 도움말 help 120자까지다. 브라우저 언어가 영어면 en을 쓴다. HTML, CSS, URL을 넣을 수 없다. 동의 문구는 고정한다. |

자산 ID는 영문자, 숫자, 밑줄, 하이픈으로 1~48자다. `assets/ridge`처럼 확장자 없이 둔다. 매니페스트 64 KiB, 이미지 1개 6 MiB, 글꼴 1개 2 MiB까지다. 심볼릭 링크, 하위 경로, 참조하지 않은 파일은 거절한다. PNG·JPEG·WebP는 변당 4096px 및 800만 화소 이하로 제한하고 PNG로 다시 인코딩한다. 결과는 12 MiB까지다. WOFF2는 중간 데이터와 복원 결과를 각각 12 MiB로 제한하며 단일 글꼴을 디코딩하고 글꼴 테이블을 파싱한다. SVG 글리프는 허용하지 않는다. 신뢰할 수 있는 글꼴만 사용한다.
