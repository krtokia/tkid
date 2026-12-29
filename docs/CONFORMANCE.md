# 배포 후 OpenID Foundation 시험 준비

v0.1 2단계에서는 공식 시험을 실행하지 않았다. 공개 HTTPS로 격리한 시험 issuer와 가상 계정을 준비한 뒤 [공식 OP 안내](https://openid.net/certification/connect_op_testing/)와 [호스팅 스위트](https://www.certification.openid.net/)의 해당 버전을 확인한다. 운영 사용자와 운영 RP의 비밀은 사용하지 않는다.

1. 제공자 시험에서 Config OP 계획을 만들고 고유한 ALIAS를 정한다. issuer는 마지막 슬래시가 없는 HTTPS 출처를 사용한다. 예시 discovery 주소는 `https://id.example.org/.well-known/openid-configuration`이다. 외부에서 인증 없이 discovery와 JWKS를 읽을 수 있어야 한다.
2. 아래 콜백의 `<ALIAS>`를 실제 값으로 바꾼 뒤 스위트가 표시한 원문과 대조한다. 두 시험 RP를 보호된 로컬 터미널에서 등록한다. 각각의 일회성 출력을 시험 설정의 해당 클라이언트 비밀 칸에만 옮긴다.

```sh
callback='https://www.certification.openid.net/test/a/<ALIAS>/callback'
tkid client add suite-a --name 'Suite A' --redirect "$callback" \
  --auth client_secret_basic --scope 'openid email profile'
tkid client add suite-b --name 'Suite B' --redirect "$callback" \
  --auth client_secret_basic --scope 'openid email profile'
```

3. Config OP는 discovery를 점검한다. 두 등록은 이후 서로 다른 클라이언트에 코드를 바꿔 넣는 시험에도 쓸 수 있다. [정적 등록 안내](https://openid.net/certification/connect_op_testing/)에 따르면 Basic OP 전체를 실행할 때는 POST 방식 클라이언트도 필요하다. tkid는 하나의 클라이언트에 인증 방식을 하나만 허용하므로 그때 별도 세 번째 RP가 필요하다.
4. 공식 시험기는 대부분의 요청에서 PKCE 를 보내지 않는다(OpenID Connect Core 는 PKCE 가 선택). 시험 RP 에만 `tkid client set suite-a --pkce-optional true`(suite-b 도)를 준다. 이 옵션은 PKCE 를 **아예 안 보낸** 요청만 받고, 일부라도 보내면 S256 으로 끝까지 검사하며, PKCE 없이 시작한 코드에 verifier 가 오면 거절한다. 기본값은 필수 그대로다.
5. 코드 흐름, RS256, S256(보낸 경우), 정확한 redirect_uri 비교, 일반 RP 동의와 패스키 UV를 전제로 한다. 양성 시험이 PKCE를 생략하거나 동적 등록, 다른 응답 모드, RP 로그아웃을 요구하면 계획과 요청을 확인하고 충돌을 기록한다. 통과를 위해 정책을 완화하지 않는다.
6. 도구 버전, 실행 ID와 결과를 보관하고 비밀·코드·토큰·쿠키를 지운 증거만 남긴다. FAILED와 INTERRUPTED는 해결 후 재실행하고 REVIEW·WARNING·SKIPPED는 근거를 기록한다. 시험 종료 후 격리 환경을 폐기한다.
