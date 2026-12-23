# 웹 인증 서버 운영

[연결 계약](web-client.md) · [VM 배포 도구](../auth/deploy/vm) · [Docker 배포 도구](../auth/deploy/oracle) · [예전 릴레이 운영 기록](relay-oracle.md)

웹과 인증 API는 하나의 전용 HTTPS 호스트에 둔다. 로그인은 구글이며 호스트명이 구글 OAuth 클라이언트의 돌아오는 주소다. 예전 계정의 패스키 RP ID이기도 하다. 운영 주소는 `https://mightycode.duckdns.org`이다. 도메인을 바꾸면 OAuth 클라이언트의 주소를 고치고, 예전 패스키는 그대로 쓸 수 없다. 웹에 배포한 코드가 기기 키로 서명을 요청할 수 있으므로 배포 권한을 서명 키만큼 엄격히 관리한다. 릴레이는 기존 Cloudflare 서비스 그대로다.

## 0. MightyTrade VM 운영 배포 (nginx + systemd)

운영 서비스는 MightyTrade·MightyWork가 도는 OCI VM에 같은 방식으로 올린다. nginx가 TLS(certbot)와 정적 웹을 맡고, 계정 서버는 systemd 서비스로 `127.0.0.1:5310`에서만 듣는다. 값은 `auth/deploy/vm/app.conf`에 있다. MC-519부터 계정 서버와 백업 프로그램은 Rust 실행 파일이다. 운영자는 로컬 웹 빌드와 검사에 Node 24.15 이상(24.x) 또는 26 이상을 쓴다. nginx와 systemd가 실행하는 새 서버에는 Node나 npm이 필요 없다.

```sh
scripts/deploy-web.sh setup      # 처음 한 번 (여러 번 실행해도 안전)
scripts/deploy-web.sh            # 업데이트: 웹 빌드 → 업로드 → DB 백업 → 재시작 → verify.mjs
scripts/deploy-web.sh backup     # 실행 중인 계정 DB에 대한 추가 백업
scripts/deploy-web.sh drill      # 최신 백업을 임시 폴더에 복원해 보는 예행 (운영 DB와 서비스는 그대로)
scripts/deploy-web.sh status     # 서비스·백업 타이머·빌드 번호·/healthz
scripts/deploy-web.sh rollback   # 직전 빌드와 맞바꾼다 (DB는 그대로, 먼저 백업)
scripts/deploy-web.sh site       # 이 사이트의 nginx 파일만 최신으로 고친다 (여러 번 실행해도 안전)
scripts/deploy-web.sh google FILE      # 구글 OAuth 클라이언트 JSON을 서버에 넣고 재시작
scripts/deploy-web.sh admins EMAIL...  # 관리자 이메일 목록을 바꾸고 재시작 (인자 없으면 지금 목록)
```

### 첫 Rust 전환과 되돌리기

같은 VM에는 한 번에 한 작업만 배포한다. 설치·업데이트·되돌리기·사이트 변경은 공유 경로 `stage/`와 `*.next`를 사용한다. 배포 도구는 `/opt/mighty-code/.deploy-web.lock`으로 중복 실행을 거부한다. SSH 연결이 끊겨 잠금이 남으면 원격 빌드와 교체 작업이 끝났는지, 중단된 `*.swap`이 없는지 확인한 뒤 해당 잠금의 빈 하위 폴더와 잠금 폴더만 정리한다.

1. 업데이트에 앞서 `scripts/deploy-web.sh status`와 `scripts/deploy-web.sh backup`으로 현재 서비스와 백업을 확인한다. 처음 전환할 때는 `scripts/deploy-web.sh site`도 먼저 실행한다. 일반 업데이트는 nginx 헤더만 교체하므로 기존 사이트에 큰 요청을 JSON으로 거절하는 규칙이 없으면 공개 주소 검사가 실패한다. VM의 `data/account.sqlite`와 `data/signing.pem`, 도메인, Google 파일, 관리자 목록은 그대로 쓴다. 진행 중인 Google 로그인은 서버를 바꾼 뒤 다시 시도한다.
2. 기본 업데이트는 Ubuntu의 `aarch64`와 `x86_64`에서 동작한다. 로컬은 웹 정적 파일과 `auth/Cargo.toml`, `Cargo.lock`, Git이 추적하는 Rust·SQL 파일을 올린다. VM에는 빌드 도구를 준비하고 `app.conf`에 고정한 버전의 Rust 공식 배포 파일을 SHA-256으로 확인해 `/opt/mighty-code/build/`에 설치한다. 배포 사용자로 `cargo build --locked --release --bins --jobs 2`를 실행한다. 설치에 필요한 디스크와 외부 패키지 다운로드를 허용할 수 있는지 먼저 확인한다.
3. VM 빌드를 생략하려면 같은 커밋의 `auth/`에서 대상 Ubuntu의 CPU·런타임에 맞춰 `cargo build --locked --release --bins`를 실행한다. 검증한 Linux 실행 파일 두 개를 로컬 한 폴더에 두고 `AUTH_BIN_DIR=/absolute/linux/bin scripts/deploy-web.sh`로 올린다. Mac에서 일반 빌드한 파일은 Linux에서 실행되지 않는다.
4. 두 경로 모두 서비스 사용자로 `mighty-code-auth --version`과 `mighty-code-backup --version`을 실행해 두 버전이 일치하는지 확인하고 DB를 백업한 뒤에만 현재 빌드를 교체한다. 실행 파일은 `/opt/mighty-code/auth/`에 있다. 서비스 시작, 루프백 `/healthz`, nginx 설정 적용이 실패하면 직전 빌드가 있을 때 자동 복귀를 시도하고 배포는 실패로 끝난다. 이때 `status`와 `logs`를 확인한다. 공개 주소 검사만 실패한 경우에는 활성 빌드를 확인한 뒤 필요하면 `rollback`을 실행한다.
5. 기존 설치에서 DB가 없거나 비어 있으면 서비스가 멈춰 있어도 배포와 복귀를 중단한다. 서명 키나 백업, 이전 서비스 설정만 남아 있을 때도 먼저 DB와 키를 확인한다. 새 설치에서만 최초 서명 키를 만든다. 첫 설치에서 서버가 DB를 만들기 전에 시작에 실패하면 원인을 고친 뒤 같은 명령을 다시 실행한다. 첫 시작에 성공할 때까지만 남는 `/opt/mighty-code/.first-install` 표시로 구분하고, 이미 만든 서명 키는 그대로 쓴다. 백업이나 SQLite 저널이 있으면 표시가 있어도 중단한다.
6. `rollback`은 웹·계정 서버·서비스와 백업 타이머 설정·nginx 헤더를 직전 빌드와 맞바꾼다. DB는 현재 상태를 유지하므로 버전 간 DB 호환성을 먼저 확인한다. 첫 전환에서는 예전 `auth.prev/src`, `auth.prev/node_modules`와 `/opt/mighty-code/node`도 복귀에 필요하다. 이 파일들은 되돌리기 기간에 보존한다. 한 번 더 `rollback`하면 Rust 빌드로 돌아온다.

복귀 직후에는 VM에 복원된 빌드 번호와 공개 페이지의 `X-Mighty-Build`를 대조한다. 이전 Node 서버로 돌아가면 당시 지원하던 로그인·HTTPS·정적 파일 검사를 실행한다. Rust 서버로 돌아오면 압축, 가입 제한, 큰 요청의 JSON 응답, 요청 횟수 제한까지 검사한다. 검사 실패 시 먼저 `status`로 현재 활성 빌드를 확인한다. 복귀를 반복하면 두 버전이 다시 바뀐다.

기기 연결에는 MC-510이 반영된 서버가 필요하다. 그 이전 Node 서버는 새 앱의 짧은 코드를 받지 못하고, 확장된 `linking` 테이블에 새 행도 쓸 수 없다. `/healthz`는 정상이라 겉으로 드러나지 않는다. 그래서 `rollback`은 바꾸기 전에 직전 빌드의 소스와 DB를 확인하고, `client`와 `ticket` 열을 쓰지 못하는 Node 빌드면 이유를 알리고 멈춘다(MC-520). 이때 지금 서비스는 그대로 돈다. 문제를 고친 커밋이나 정상이던 Rust 커밋을 체크아웃해 다시 업데이트한다. DB 표를 예전 모양으로 되돌리지 않는다. 업데이트가 실패해 자동으로 돌아갈 때는 서비스가 멈추지 않도록 그런 빌드로도 돌아가며, 새 컴퓨터를 연결할 수 없다고 알린다.

### 구글 로그인 준비 (MC-509)

1. 업데이트(`scripts/deploy-web.sh`)를 먼저 해서 서비스 파일에 `MC_GOOGLE_CLIENT`·`MC_ADMINS`가 들어가게 한다. 이전 서비스 파일이면 `google`·`admins`가 멈추고 업데이트하라고 알린다.
2. Google Cloud Console → API 및 서비스 → OAuth 동의 화면(외부, 범위 `openid`·`email`·`profile`)을 만들고, 사용자 인증 정보 → OAuth 클라이언트 ID → **웹 애플리케이션**을 만든다. 승인된 JavaScript 원본 `https://mightycode.duckdns.org`, 승인된 리디렉션 URI `https://mightycode.duckdns.org/api/google/callback`. JSON을 내려받는다.
3. `scripts/deploy-web.sh google ~/Downloads/client_secret_….json` — 이 맥에서 형식과 리디렉션 URI를 먼저 확인한다(파일 내용은 출력하지 않는다). 서버의 `data/google-oauth.json`(600)에 넣고 재시작한 뒤 `google sign-in on` 줄을 보인다. 파일은 저장소에 넣지 않는다.
4. `scripts/deploy-web.sh admins owner@example.com` — 관리자 이메일은 서버의 `data/admins`에만 둔다.
5. 예전 패스키 계정의 주인은 패스키로 로그인해 5분 안에 구글을 연결한다. 관리자 이메일의 구글 계정이면 그 계정이 관리자가 된다.

관리자는 목록의 이메일로 **처음 로그인한 구글 계정**(`sub`)에 묶인다 (MC-512). 서버의 `admins` 표에 남고, 같은 이메일을 보이는 다른 구글 계정(주소를 다시 배정받은 사람 등)은 관리자가 아니다. 이 묶음이 생기기 전부터 그 이메일로 로그인한 구글 계정이 꼭 하나 있으면 서버가 시작할 때 그 계정에 묶는다. 목록에서 이메일을 빼도 DB의 연결 기록은 남는다. `admins`의 행을 지우면 다음 시작 때 과거 계정이 다시 연결될 수 있다.

#### 같은 이메일의 Google 관리자를 교체할 때

1. 다른 관리자의 접근이 되는지 먼저 확인한다. `scripts/deploy-web.sh admins`에 남길 관리자 이메일을 모두 전달해 변경할 주소를 목록에서 뺀다. 인자를 생략하면 현재 목록만 보인다.
2. 새 Google 계정으로 로그인하고 다른 관리자가 일반 계정으로 승인한다. 운영자가 계정 소유자를 확인한 뒤 VM에서 `members`의 새 계정 ID·이메일·Google `sub`와 `admins`의 기존 `sub`를 각각 확인한다. 같은 이메일을 쓰는 계정이 여럿일 수 있으므로 이메일만으로 고르지 않는다.
3. DB를 백업하고 서비스를 멈춘다. VM에서 `sudo -u mighty-code sqlite3 /opt/mighty-code/data/account.sqlite`로 열고 아래 예시의 이메일과 세 식별자를 실제로 확인한 값으로 바꾼다.

```sql
BEGIN IMMEDIATE;
UPDATE admins SET sub='NEW_SUB', at=unixepoch()
WHERE email='admin@example.com' AND sub='OLD_SUB'
  AND EXISTS (
    SELECT 1 FROM members
    WHERE account='NEW_ACCOUNT_ID' AND email=admins.email
      AND sub='NEW_SUB' AND status='active'
  );
SELECT changes();
```

4. 변경이 정확히 한 행이고 대상이 맞을 때만 `COMMIT;`한다. 다른 결과에는 `ROLLBACK;`하고 계정을 다시 확인한다. 변경한 주소를 포함해 전체 관리자 목록을 다시 지정하고 재시작 후 새 계정만 해당 주소의 관리자 권한을 갖는지 확인한다.

파일이 없으면 구글 로그인이 꺼진 채로 돈다(`google sign-in off`). 새 가입은 기본으로 관리자 허락을 기다리고, 관리 화면에서 바꿀 수 있다.

- 접속 정보는 `auth/deploy/vm/.env.deploy`(`DEPLOY_HOST`, `DEPLOY_KEY`, git 제외)에 두고, 없으면 `~/MightyTrade/deploy/.env.deploy`의 두 값만 읽는다. 이 맥의 공인 IP가 VM 보안 목록의 SSH 허용에 있어야 한다.
- `setup`은 nginx·certbot·OpenSSL·SQLite 도구를 설치한다. 서비스 전용 사용자 `mighty-code`를 만들고 `data/`·`backups/`(700)만 그 사용자에게 준다.
- 서명 키 `data/signing.pem`(P-256)은 처음에만 VM에서 만든다. DB가 있는데 키가 없으면 새 키로 덮지 않고 멈춘다. 키는 저장소·로그·백업 폴더에 넣지 않는다.
- nginx 사이트 파일은 처음에만 놓는다(이후 certbot이 고친 파일을 유지). 보안 헤더, `X-Mighty-Build`, 압축(gzip: JS·CSS·SVG·텍스트. API JSON은 작고 비밀을 담아 BREACH를 피하려고 압축하지 않는다)은 `/etc/nginx/snippets/mighty-code-web.conf`에 있고 업데이트마다 다시 쓴다. 압축은 VM을 함께 쓰는 다른 사이트에 닿지 않도록 `http{}`가 아니라 이 조각에 둔다. 헤더와 경로 규칙은 Docker 배포의 Caddyfile과 같고, `verify.mjs`가 같은 기준으로 검사한다.
- 사이트 파일이 처음 뒤에 바뀐 내용은 `scripts/deploy-web.sh site`(`setup`도 끝에 실행)가 `auth/deploy/vm/nginx-site-patch.py`로 이 사이트 파일 하나에만 넣는다. 다른 사이트 파일과 `nginx.conf`는 건드리지 않고, 이미 들어 있으면 바꾸지 않으며, `nginx -t`가 실패하면 원래 파일로 되돌린다. 지금 넣는 것 (MC-512): certbot이 만든 80번 리디렉션 server까지 모든 server에 `server_tokens off`(응답에 nginx 버전을 보이지 않음), 32KB를 넘는 요청 본문에 nginx의 HTML 대신 계정 서버와 같은 JSON `{"error":413}`.
- `verify.mjs`는 80번 리디렉션의 버전 숨김, JS·CSS 압축, 패스키 가입이 닫힌 것(`register/options` 404), JSON 413, 그리고 마지막으로 `X-Real-IP`·`X-Forwarded-For`를 속여도 로그인 횟수 제한(1분 20번)을 벗어나지 못하는 것을 확인한다. 마지막 검사는 이 맥의 로그인 횟수를 1분 동안 다 쓰므로, 그동안 이 맥에서 `verify`를 다시 돌리거나 패스키로 로그인하면 429가 난다.
- 구글 로그인 중인 흐름은 서버가 시작할 때 만든 키로 봉인한 쿠키에 담기므로, 업데이트·되돌리기·재시작 때 구글에 가 있던 로그인은 실패하고 다시 하면 된다. 세션은 회전해도 마지막 로그인에서 90일이 지나면 끝난다. 거절된 요청(401·429)은 하나씩 기록하지 않고 메모리에서 세어 1분마다 종류별 한 줄로 `refusals` 표에 쓴다 (MC-512).
- 계정 서버는 `MC_TRUST_PROXY=1`, `HOST=127.0.0.1`로 돈다. nginx가 `X-Real-IP`를 실제 접속 주소로 덮어쓰므로, 외부에서 계정 서버에 직접 닿거나 주소를 속일 수 없다.
- 백업은 `mighty-code-backup.timer`가 매일 04:30(UTC)부터 15분 이내에 스냅샷 API로 만들고 7일 뒤 지운다. 업데이트와 되돌리기 직전에도 하나씩 만든다. 복원은 아래 3절과 같다.
- `/healthz`는 `{"ok":true,"backup":"ok"}`처럼 답한다(MC-394). `backup`은 최신 백업이 26시간보다 오래되면 `late`, 백업이 없거나 백업 폴더를 지정하지 않았으면 `none`이다. 폴더는 1분에 한 번만 읽는다. 백업이 밀려도 `ok`와 상태 코드는 바뀌지 않으므로 배포나 컨테이너 재시작에 영향이 없다. 예전 서버에는 이 값이 없다. 시각, 크기, 경로는 공개하지 않는다. 밖에서 이 값을 확인하는 작업은 [밖에서 지켜보기](web-release.md#밖에서-지켜보기)에 있다.
- `scripts/deploy-web.sh drill`은 최신 백업을 서비스 사용자만 여는 `/tmp`의 임시 폴더에 복원하고, 무결성을 검사한 뒤 계정과 컴퓨터 수를 보인다. 살아 있는 세션·브라우저·연결 코드가 남아 있으면 실패한다. 끝나면 결과와 관계없이 임시 폴더를 지운다. `data/`를 읽거나 쓰지 않고 서비스를 멈추지 않는다. 이메일과 식별자는 출력하지 않는다.
- 업데이트는 커밋된 소스만 올린다. 빌드 번호는 커밋 해시 12자리다. 웹 배포는 데스크톱 앱 릴리스와 따로 한다.

아래 1~4절은 전용 VM에 Docker와 Caddy로 올리는 방법이다. 시험 환경을 따로 만들 때 쓴다. 복원과 키 관리 원칙은 운영 VM에도 적용한다.

## 1. 서버 한 대 준비

1. 운영자가 홈 리전·비용·공개 주소·SSH 관리자 한 명의 공인 IP를 확인한다. 별도 컴파트먼트와 최소 권한 프로필로 OCI CLI에 로그인한다. 소스와 명령 인자에 세션 토큰이나 개인 키를 넣지 않는다.
2. 아래 예시는 계획만 표시한다. 같은 인자에 `--apply`를 붙여 승인한 환경에서만 실행한다. VCN, 인터넷 게이트웨이, 전용 라우팅과 보안 목록, 서브넷, Ubuntu 24.04 A1 한 대와 예약 IP를 생성한다. SSH는 관리자 /32, 인터넷은 TCP 80과 443만 연다. 같은 이름과 태그의 자원을 찾아 재사용한다. 기존 자원이나 다른 VM의 IP를 가져오지 않는다. 용량이 부족하면 다른 가용 도메인을 확인하고 다시 실행한다.
3. 출력된 IP로 A 레코드를 지정하고 잘못된 AAAA가 없는지 확인한다. 미리 확인한 SSH 호스트 키와 대조한 뒤 접속한다. 검토한 릴리스의 소스를 VM에 준비한다. 웹 릴리스는 데스크톱 앱 업데이트와 따로 올린다.

```sh
bash auth/deploy/oracle/provision.sh --profile mighty --name mc-web-stage \
  --compartment "$COMPARTMENT" --ad "$AD" --admin 192.0.2.10/32 --public-key "$HOME/.ssh/mighty-web.pub"
```

[Oracle의 무료 자원 기준](https://docs.oracle.com/en-us/iaas/Content/FreeTier/freetier_topic-Always_Free_Resources.htm)에 따르면 홈 리전 A1 무료분은 월 1,500 OCPU 시간과 9,000 GB 시간, 부트·블록 볼륨은 합계 200 GB다. 이 구성 한 대를 31일 내내 켜면 744 OCPU 시간과 4,464 GB 시간이다. 시험·운영 두 대와 다른 VM의 합계를 확인한다. 무료 범위 안의 해당 연산 비용은 0이며, 초과분과 IP·도메인·백업·전송·감시는 별도 요율을 확인한다. 7일 동안 유휴인 무료 인스턴스는 회수될 수 있다. 운영은 소유자가 Pay As You Go 전환과 가용성 요구를 검토하고 회수가 허용되지 않으면 유료 용량을 선택한다. 무의미한 부하로 회수를 피하지 않는다. [예산 알림](https://docs.oracle.com/en-us/iaas/Content/Billing/Concepts/budgetsoverview.htm)은 예를 들어 월 1달러 예상·실제 지출에 각각 설정한다. 평가 주기는 24시간이고 지출을 강제로 멈추지 않는다.

## 2. 시험 배포와 승격

```sh
export WEB_HOST=web.example.org RELEASE="$(git rev-parse --short=12 HEAD)"
sudo env WEB_HOST="$WEB_HOST" RELEASE="$RELEASE" bash auth/deploy/oracle/setup.sh deploy
node auth/deploy/oracle/verify.mjs "https://$WEB_HOST" "$RELEASE"
```

- 첫 실행은 Docker Compose, 최초 서명 키, 방화벽, Caddy 자동 TLS와 두 컨테이너를 준비한다. `/var/lib/mighty-web/domain`과 키를 재사용한다. 이미 DB가 있는데 키가 없거나 도메인이 바뀌면 중단한다. 소스가 달라지면 새 릴리스 ID를 쓴다. 컨테이너에 원격 개발 도구나 앱 자격 증명을 넣지 않는다.
- 웹 화면은 Node 빌드 단계에서 만든 뒤 Caddy가 정적 파일을 제공한다. 계정 이미지는 Debian 기반이며 `1000:1000`으로 실행해 기존 볼륨 소유자를 유지한다. 호스트에 계정 서버 포트를 공개하지 않는다. Caddy와 통신하는 내부망 외에 Google 로그인용 외부 연결망을 쓴다. 상태 검사는 컨테이너 안에서 `curl`로 루프백 `/healthz`를 확인한다. 교체할 때는 서버가 최대 25초 동안 진행 중인 요청을 마치고 집계를 저장할 수 있도록 종료 대기 시간을 35초로 둔다.
- 처음 설치한 전용 VM에서는 미리 검증한 두 이미지를 함께 올리거나 같은 태그로 둘 다 빌드한다. 한쪽 이미지만 있는 태그는 덮어쓰지 않고 중단한다. 기존 도메인·이미지 ID·키·백업 또는 중지된 컨테이너 기록이 남아 있는데 DB가 없거나 비어 있으면 먼저 복구한다.
- 시험 환경에서 새 프로필로 구글 로그인·관리자 허락·해제(시험 환경용 OAuth 클라이언트와 돌아오는 주소를 따로 만든다), Mac과 Windows에서 최초 승인·재접속·철회를 확인한다. 같은 커밋의 검증된 두 이미지를 다이제스트로 대조한 뒤 운영 VM에서 같은 태그로 로드하고 배포한다. 계정·패스키·인증 키를 시험에서 운영으로 복사하지 않는다. 앱에는 운영 주소를 `MIGHTY_WEB_ORIGIN`으로 빌드하거나 앱의 웹 연결 탭에서 직접 지정한다.
- 운영자는 외부 HTTPS 감시에 `/healthz`의 200과 `"ok":true`, 인증서 만료일, `/` 빌드 번호를 등록한다. 1분 간격 3회 실패나 인증서 잔여 14일 미만, 디스크 80% 초과, 백업 26시간 이상 지연 시 담당자에게 알린다. SQLite와 외부 TLS를 둘 다 확인한다. 쿠키, IP, 폼, 응답, 대화, URL 쿼리를 기록하지 않는다. 서버의 이벤트 종류·시간·계정 ID 기록은 30일 뒤 정리한다.

## 3. 복원과 키 교체

- Docker 환경에서는 매일 `setup.sh backup`을 실행한다. 배포와 되돌리기도 전환 직전에 자동으로 백업한다. 백업 프로세스는 네트워크를 끄고 서명 키를 마운트하지 않는다. 실행 중인 SQLite를 스냅샷 API로 읽고 무결성과 외래 키를 검사한다. 파일을 그대로 복사하면 WAL 변경을 잃을 수 있다. 백업은 시간이 들어간 이름으로 새로 만들고 기존 파일을 덮어쓰지 않는다. `backups` 볼륨은 일회성 백업 프로세스만 연다. 백업은 운영자 전용 암호화 저장소에 보관하고 7일 후 폐기한다. 삭제·폐기 기록이 복원으로 되살아나지 않도록 복원 전 대조한다.
- 운영 VM의 복원 예행은 `scripts/deploy-web.sh drill`로 한다. 직접 할 때는 접근 권한을 제한한 임시 폴더에서 `mighty-code-backup restore backup.sqlite new.sqlite`를 실행한다. 운영 VM의 실행 파일 경로는 `/opt/mighty-code/auth/mighty-code-backup`이며 `mighty-code` 사용자로 실행한다. Docker에서는 아래 예시처럼 검증한 Rust 이미지를 사용한다. 이 명령은 새 경로에서 세션과 브라우저 키를 폐기하고 연결 중인 코드를 지운다. 기존 파일이나 SQLite 저널이 있으면 덮어쓰지 않는다. `PRAGMA integrity_check`, 계정 수와 연결한 컴퓨터 목록을 확인한다. 실제 장애에는 외부 접근과 앱 웹 연결을 먼저 차단하고 서비스와 백업 타이머 또는 컨테이너를 멈춘 뒤 DB 디렉터리 전체를 따로 보존한다. 빈 디렉터리에 복원하고 오래된 WAL을 섞지 않는다. 구글로 다시 로그인하고 컴퓨터에서 브라우저를 다시 승인한다. 백업 이후의 계정 삭제, 복구 코드 교체와 컴퓨터 해제 이력을 대조할 수 없으면 계정 데이터를 재공개하지 않는다. 폐기된 인증서가 유효할 가능성이 있으면 키를 교체하고 호스트를 다시 연결한다.
- `signing.pem`은 P-256 개인 키다. VM의 전용 디렉터리와 별도 암호화 금고만 허용하고 DB와 같은 매체에 백업하지 않는다. 이미지·Git·환경변수·로그에 키 내용을 넣지 않는다. 의심 시 앱 웹 접근과 API를 차단하고 새 키를 만든 뒤 승인된 운영자가 공개키 지문을 대조한다. 호스트는 서명 키가 달라지면 거부한다. 연결 해제와 재연결을 거쳐 새 브라우저를 승인한다. 기존 인증서는 최대 12시간 동안 오프라인 호스트에서 검증될 수 있다. 사고 시 그 기간까지 호스트 웹 접근을 차단한다. 로그아웃이나 계정 기기 해제만으로 네트워크가 끊긴 호스트가 즉시 알 수는 없다.

Docker 복원 예행은 UID 1000만 읽고 쓸 수 있는 새 폴더에 백업 사본 `backup.sqlite`를 준비한 뒤 실행한다. `DRILL`은 그 폴더의 절대 경로다. 서비스 중인 DB 디렉터리와 서명 키는 연결하지 않는다.

```sh
docker run --rm --pull never --network none --read-only --user 1000:1000 \
  --cap-drop ALL --security-opt no-new-privileges -v "$DRILL:/drill" \
  "mighty-auth:$RELEASE" /app/mighty-code-backup restore /drill/backup.sqlite /drill/new.sqlite
```

## 4. Docker 되돌리기

직전 빌드의 두 이미지와 호환되는 DB를 확인한다. `RELEASE`를 이전 태그로 지정해 `setup.sh rollback`을 실행한다. 이 명령은 먼저 백업하고 로컬 이미지만 사용한다. 이전 Node 이미지로 돌아갈 때만 `compose.legacy.yaml`의 상태 검사를 추가한다. MC-510 이전 Node 이미지는 새 컴퓨터 연결을 쓰지 못하므로 백업과 전환 전에 거부한다(MC-520). Docker 구성은 계정 서버에 백업 폴더를 연결하지 않아 `/healthz`의 `backup`이 `none`이다. 백업 지연은 `setup.sh backup`을 실행하는 쪽에서 감시한다. 백업에는 첫 Rust 배포 시 `/var/lib/mighty-web/rust-image`에 기록한 이미지 ID를 사용하므로 그 이미지도 보관한다. 해당 기록이 없는 예전 설치에서는 그때의 도구를 쓴다. 이전 태그의 `verify.mjs` 결과와 기존 세션의 재인증·조회 전용 제한을 확인한다. DB 스키마가 다르면 먼저 위 복원 절차를 따른다. 웹만 멈추려면 앱의 설정 → 원격 연결 → 웹을 끄고 Caddy의 웹 사이트를 내린다. 폰·컴퓨터 간 기존 릴레이와 로컬 작업을 정지하지 않는다.

## 로컬 검증

```sh
node scripts/install-web.mjs web
(cd native/windows/web && npm ci --ignore-scripts --no-audit --no-fund)
node scripts/install-web.mjs auth
(cd web && node_modules/.bin/tsc --noEmit && node_modules/.bin/vite build && node_modules/.bin/vitest run)
(cd auth && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked)
(cd auth && cargo build --locked --bin mighty-code-auth --bin mighty-code-backup)
bash -n scripts/deploy-web.sh && bash -n auth/deploy/vm/runtime.sh && bash -n auth/deploy/oracle/setup.sh
python3 -B -m unittest discover -s auth/deploy/oracle/tests
node auth/deploy/oracle/runtime-check.mjs
CADDY=/absolute/path/to/caddy node auth/deploy/oracle/local-check.mjs
```

`runtime-check.mjs`는 임시 DB와 소프트웨어 패스키를 사용해(이 검사만 `MC_PASSKEY_SIGNUP=1`로 패스키 가입을 켠다. 운영 서비스에는 넣지 않는다) 로그인, 실행 중 백업, 정상 종료와 재시작, 세션 갱신과 복원 후 재로그인을 확인한다. 로컬 검사기는 `auth/target/debug`에서 두 실행 파일을 찾는다. 릴리스 빌드를 검사할 때는 `CANDIDATE_AUTH=auth/target/release`로 두 실행 파일이 있는 폴더를 지정한다. `node scripts/install-web.mjs auth`는 이 검사의 소프트웨어 패스키 도구만 설치한다. 두 로컬 검사기는 같은 포트(`PORT`, 기본 4256)를 쓰므로 차례로 실행한다.

이전 릴리스의 빌드 결과가 있으면 `PREVIOUS_WEB=/absolute/previous/dist`를 마지막 명령에 함께 지정한다. 검사기는 같은 인증 서버와 DB를 유지하면서 현재 → 이전 → 현재 순으로 로컬 사이트를 교체한다. 매번 빌드 헤더와 보안 정책을 검사하고, 돌아온 정적 파일 목록이 최초와 일치하는지 확인한다. 공용 라이브러리와 화면 코드는 해시가 붙은 별도 파일로 배포한다. `/licenses.txt`와 `/icons-license.txt`에 사용된 라이브러리와 아이콘의 고지 내용을 제공한다.

Python 검사는 임시 파일과 모의 시스템 명령을 사용해 기존 서비스 복귀, 빌드·백업·기동 실패 처리와 컨테이너 명령을 확인한다. 실제 Ubuntu 서비스와 컨테이너 동작은 별도 시험 환경에서 확인한다.

마지막 검사는 임시 TLS 인증서와 실제 정적 빌드, 임시 인증 DB를 루프백으로 검증한다. 공개 DNS, 운영 인증서, 결제나 실기 검증은 포함하지 않는다.
