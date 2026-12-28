# 단일 호스트 배포

Linux Docker와 로컬 파일 잠금·원자적 디렉터리 교환(리눅스 renameat2의 RENAME_EXCHANGE)을 지원하는 영속 볼륨을 사용한다. SQLite를 여러 복제본이나 네트워크 파일 시스템에서 공유하지 않는다. 컨테이너는 UID/GID 10001이며 데이터 볼륨의 `data/`를 교체할 수 있도록 부모 `/var/lib/tkid`를 마운트한다. 기존 설치의 DB가 볼륨 바로 아래에 있다면 먼저 중지하고 백업한 뒤 DB·WAL·SHM·암호화 키를 함께 하위 디렉터리로 옮긴다.

## 최초 실행

아래는 운영자가 호스트에서 수행할 예시다. issuer를 실제 HTTPS 출처로 바꾼다. 루트 키는 최초 한 번만 생성한다. 예시는 사용자 네임스페이스 재매핑이 없는 호스트를 가정한다. 재매핑 환경에서는 컨테이너 UID에 대응하는 호스트 UID로 읽기 권한을 맞춘다.

```sh
docker build -t tkid:local .
docker volume create tkid-state
sudo install -d -m 0700 /etc/tkid
sudo sh -c 'umask 077; set -C; openssl rand 32 > /etc/tkid/root.key'
sudo chown 10001:10001 /etc/tkid/root.key
sudo chmod 0400 /etc/tkid/root.key

tkid_run() {
  docker run --rm --read-only \
    --mount type=volume,src=tkid-state,dst=/var/lib/tkid \
    --mount type=bind,src=/etc/tkid/root.key,dst=/run/secrets/tkid-root,readonly \
    -e TKID_ISSUER=https://id.example.org "$@"
}
tkid_run -it tkid:local init admin admin@example.org
tkid_run -d --name tkid -p 127.0.0.1:3000:3000 tkid:local serve
docker exec tkid tkid healthcheck
curl -fsS http://127.0.0.1:3000/.well-known/openid-configuration
```

초기화 출력은 보호된 터미널에서만 확인하고 10분 안에 HTTPS의 /enroll에서 사용한다. 루트 키를 별도로 안전하게 백업한다. 분실하면 서명 키를 복호화할 수 없다. 이미지의 HEALTHCHECK는 루프백 GET /healthz로 프로세스와 DB 응답을 확인한다. 공개 경로에서 /healthz를 차단한다.

## Cloudflare Tunnel

위 루프백 포트 예시는 직접 모드다. Tunnel 운영 시 포트 공개를 빼고 전용 Docker 네트워크에서 cloudflared만 원본에 연결한다. 예를 들어 네트워크가 172.29.50.0/24이고 cloudflared에 예약한 고정 IP가 172.29.50.2이면 다음처럼 실행한다. 실제 피어 IP와 충돌 없는 서브넷을 먼저 확인한다.

```sh
docker stop tkid
docker network create --subnet 172.29.50.0/24 tkid-origin
tkid_run -d --name tkid --network tkid-origin \
  -e TKID_TRUSTED_PROXIES=172.29.50.2 tkid:local serve
```

Tunnel의 원본 서비스는 http://tkid:3000 이다. config.toml 사용 시 `trusted_proxies = ["172.29.50.2"]`에 해당한다. 환경변수가 우선한다. Cloudflare가 CF-Connecting-IP를 단일 실제 방문자 IP로 덮어쓰는지 확인한다. Worker를 경유하거나 다른 컨테이너가 같은 피어로 보이는 구성을 피한다. 원본 직접 접근, IP 헤더 누락·복수 값과 CF-Worker 요청이 거절되는지 검사한다. 외부 discovery의 issuer와 TLS, 브라우저 패스키 및 RP 로그인을 확인한다.

## 백업과 업그레이드

1. 기존 이미지 ID·설정과 루트 키 보관 위치를 기록한다. 매일과 교체 직전에 `docker exec tkid tkid backup /var/lib/tkid/backups`를 실행한다. `docker cp tkid:/var/lib/tkid/backups ./`로 tar와 .sha256을 함께 가져와 백업 폴더에서 `sha256sum -c 파일명.tar.sha256`을 확인한다. tar에는 사용자 정보, 암호화된 서명 키, 테마가 있다. 루트 키와 설정은 빠진다. SHA-256은 손상만 탐지하므로 신뢰하는 보관소에 별도로 암호화해 둔다.
2. 새 이미지를 다른 태그로 빌드하고 격리된 볼륨으로 복원 시험한다. 트래픽을 닫고 기존 컨테이너를 중지한다. 같은 볼륨·키·issuer와 새 이미지로 시작하면 마이그레이션을 적용한다. healthcheck, discovery, JWKS, 로그인과 동의를 점검한 뒤 다시 연다.
3. 실패하면 컨테이너를 중지하고 이전 이미지와 해당 백업을 사용한다. `tkid_run tkid:local restore /var/lib/tkid/backups/파일명.tar`로 복원한다. 데이터 폴더 옆에 기존 폴더가 남으므로 여유 공간을 확보한다. 교환이 성공하면 기존 디렉터리를 tkid-before-restore-*에 보관한다. 이 기능을 지원하지 않는 파일 시스템에서는 원본을 유지하고 중단한다.
4. 복원하면 기존 세션·거래·코드·토큰·등록권은 폐기된다. 백업 이후 중지한 사용자, 없앤 기기, 교체한 비밀과 권한을 외부 기록과 대조해 다시 처리한다. RP 자체 세션도 별도 확인한다.
