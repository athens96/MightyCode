# Mighty Code 웹 계정 서버

`mighty-code-auth`는 웹과 데스크톱에서 쓰는 계정 API를 제공한다. 로그인과 세션, 가입 승인, 기기 연결, 브라우저 인증서를 관리한다. `mighty-code-backup`은 실행 중인 SQLite 데이터베이스를 백업하거나 백업을 새 파일에 복원한다. 두 실행 파일을 같은 커밋에서 빌드한다.

[접속 계약](../docs/web-client.md) · [웹 화면 검사](../docs/web-qa.md) · [설치와 복구](../docs/web-oracle.md)

## 빌드와 검사

저장소 루트에서 실행한다. 빌드에는 최신 안정판 Rust와 C 컴파일러가 필요하다. SQLite는 실행 파일에 포함된다. 패스키 테스트에서 서명을 독립적으로 생성하려면 OpenSSL 개발 파일과 `pkg-config`가 필요하다. Ubuntu의 패키지 이름은 `libssl-dev`, `pkg-config`이다. 웹 클라이언트와 상호 운용성 검사에는 Node 24.15 이상인 24.x 또는 Node 26 이상과 npm을 사용한다.

```sh
node scripts/install-web.mjs auth
(cd auth && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings \
  && cargo build --locked --bins && cargo test --locked \
  && node_modules/.bin/tsc --noEmit && node --test test/*.test.ts)
node auth/deploy/oracle/runtime-check.mjs
python3 -B -m unittest discover -s auth/deploy/oracle/tests
```

검사에서는 임시 폴더의 키와 DB로 서버를 시작하고 루프백으로 요청을 보낸다. Google 응답을 대체하는 코드는 Rust 단위 테스트에만 포함된다. `test/legacy.test.ts`에서는 기존 등록 형식과 세션을 읽고, 새 패스키를 기존 라이브러리로 다시 확인한다. Linux 배포용 실행 파일을 만들 때는 해당 호스트의 CPU와 시스템 라이브러리에 맞는 환경에서 빌드한다.

```sh
(cd auth && cargo build --locked --release --bins)
CANDIDATE_AUTH="$PWD/auth/target/release" node auth/deploy/oracle/runtime-check.mjs
```

## 실행 설정

| 변수 | 의미 |
|---|---|
| `WEB_ORIGIN` | 웹과 API가 함께 쓰는 전용 HTTPS 출처. 끝에 슬래시를 넣지 않는다. 기존 패스키와 연결을 유지하려면 호스트명을 고정한다. |
| `MC_DATABASE` | SQLite 파일 경로. 기존 설치는 같은 DB를 사용한다. |
| `MC_SIGNING_KEY` | 브라우저 인증서 발급용 P-256 개인 키의 PEM 파일 경로. 기존 컴퓨터가 신뢰하는 키를 유지한다. |
| `HOST`, `PORT` | 기본값은 `127.0.0.1`과 `8080`이다. VM용 서비스는 `app.conf`에 지정한 포트를 쓴다. |
| `MC_TRUST_PROXY` | 로컬 프록시가 `X-Real-IP`를 덮어쓸 때만 `1`로 설정한다. VM에서는 루프백에만 바인딩한다. |
| `MC_BEHIND_CADDY` | 격리된 Compose 네트워크의 프록시 설정이다. 컨테이너의 API 포트를 호스트에 공개하지 않는다. |
| `MC_GOOGLE_CLIENT`, `MC_ADMINS` | Google 웹 클라이언트 JSON 파일과 관리자 이메일 목록의 경로다. 클라이언트 파일이 없으면 Google 로그인 시작은 503을 반환한다. |
| `MC_RELEASE_FILE`, `MC_BACKUPS` | 관리자 화면에 표시할 릴리스 번호 파일과 백업 폴더다. 백업 폴더는 `/healthz`의 `backup`에도 쓴다. |
| `MC_PASSKEY_SIGNUP` | 격리한 검사 환경에서만 `1`로 설정한다. 운영 기본값에서는 기존 패스키 로그인만 허용하고 신규 패스키 등록과 복구는 닫혀 있다. |

`GET /healthz`는 DB를 열어 계정 테이블에 접근할 수 있는지 검사하고 `{"ok":true,"backup":"ok"}`처럼 답한다. `backup`은 `MC_BACKUPS` 폴더의 최신 백업이 26시간보다 오래되면 `late`, 백업이나 폴더 지정이 없으면 `none`이며 `ok`와 상태 코드에는 영향을 주지 않는다. 브라우저 요청은 같은 출처의 `/api/`를 사용한다. 데스크톱의 `/api/host/` 요청은 별도 인증 정보를 사용한다. Unix에서 SIGTERM과 SIGINT를 받으면 신규 연결을 멈추고 처리 중인 요청 및 거절 집계를 마무리한다.

## 기존 설치에서 전환할 때

1. 현재 DB와 서명 키의 경로, 파일 소유자, 서비스 접근 권한, 도메인을 확인한다. 키는 DB 백업에 포함되지 않으므로 별도로 보관한다.
2. [배포 절차](../docs/web-oracle.md#첫-rust-전환과-되돌리기)에서 기존 DB의 온라인 백업이 끝난 뒤 실행 파일과 웹 빌드를 전환한다. Google 로그인과 패스키 등록 중이던 사용자는 해당 단계부터 다시 시작한다. 로그인 완료 후 발급된 세션은 SQLite에 유지된다.
3. 배포를 되돌릴 때는 같은 DB와 키를 둔 채 직전 웹·서버 쌍을 복귀시킨다. MC-510 이전 Node 빌드는 새 컴퓨터 연결을 쓰지 못하므로 배포 도구가 복귀를 거부한다. 백업을 실제로 복원하는 경우에는 새 경로에 쓰며 이전 세션과 브라우저 인증을 폐기하고 남은 연결 코드를 취소한다.

```sh
auth/target/release/mighty-code-backup backup account.sqlite first-copy.sqlite
auth/target/release/mighty-code-backup restore first-copy.sqlite restored.sqlite
```

백업과 복원 경로에는 기존 파일이나 SQLite 저널이 없어야 한다. 원본이 손상되었거나 기존 데이터가 사라졌다면 새 DB 생성 전에 [복원과 키 교체](../docs/web-oracle.md#3-복원과-키-교체)를 먼저 확인한다.
