# Mighty Code 웹 개발

웹은 선택한 데스크톱 앱으로 요청을 보낸다. 브라우저 UI와 [계정 서버](../auth)는 따로 빌드한다. 공개 서비스에서는 같은 HTTPS 주소를 쓴다. [접속 계약](../docs/web-client.md), [검증 기록](../docs/web-qa.md), [출시 조건](../docs/web-release.md)을 참고한다.

## 로컬에서 확인하기

화면 검사에는 Node 24.15 이상인 24.x 또는 Node 26 이상과 npm, Rust가 필요하다. 저장소 루트에서 실행한다. 웹이 데스크톱 아이콘, 번역과 모바일 암호화 모듈을 직접 읽으므로 저장소의 디렉터리 구조를 유지한다.

```sh
(cd native/windows/web && npm ci --ignore-scripts --no-audit --no-fund)
node scripts/install-web.mjs web
node scripts/install-web.mjs auth
(cd web && node_modules/.bin/tsc --noEmit && MIGHTY_WEB_BUILD=preflight node_modules/.bin/vite build && node_modules/.bin/vitest run)
(cd auth && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings \
  && cargo build --locked --bins && cargo test --locked \
  && node_modules/.bin/tsc --noEmit && node --test test/*.test.ts)
node web/qa/bundle.mjs
node web/qa/loopback.mjs
node web/qa/journey.mjs
node web/node_modules/playwright/cli.js install webkit
node web/qa/browser.mjs
```

서버와 백업 도구는 [Rust로 빌드](../auth/README.md)한다. 설치 도구는 브라우저와 계정 테스트에 필요한 패키지를 각 폴더의 `package-lock.json`으로 확인한다. 배포 서버에는 Rust 실행 파일 두 개만 설치한다.

번들 검사는 빌드한 웹 화면의 첫 진입과 인증 장애 안내를 네 언어로 확인한다. `loopback.mjs`, `journey.mjs`, `browser.mjs`는 임시 계정 서버, 두 개의 임시 호스트와 로컬 릴레이를 사용한다. 연결 검사는 요청과 응답을 직접 대조하고 화면 검사는 빌드된 UI에서 같은 이름의 두 컴퓨터를 번갈아 선택한다. `browser.mjs`는 실제 Chromium과 WebKit에서 화면 크기, 색, 보안 정책과 화면별 사례 42개를 확인한다. `MIGHTY_WEB_BUILD=preflight`로 빌드한 뒤 돌리고, `--case <이름 일부>`로 하나만 돌릴 수 있다. 테스트용 키와 코드가 오가는 내부 파이프의 내용을 출력하지 않는다.

## 화면 개발

```sh
cd web
node_modules/.bin/vite
```

서버는 `127.0.0.1`에서 `PORT`를 사용한다. 기본 포트는 4256이다. 이 서버는 화면만 제공한다. 계정 요청은 같은 주소의 `/api`로 전송되므로 개발 서버만 실행하면 인증 서버에 연결할 수 없다는 안내가 뜬다. 로그인과 패스키를 브라우저에서 확인할 때는 [전용 HTTPS 시험 환경](../docs/web-oracle.md)을 사용한다.

검토용 빌드에는 `MIGHTY_WEB_BUILD`에 짧은 커밋 ID를 지정한다. 결과물은 `web/dist`에 생긴다. 데스크톱 앱의 계정 연결 칸은 공개 서비스 주소 `https://mightycode.duckdns.org`로 시작한다. 다른 주소로 시작하려면 앱을 빌드할 때 `MIGHTY_WEB_ORIGIN`을 지정한다. 사용자는 앱에서 주소를 바꿀 수 있다.

웹은 기본 릴레이 `wss://mighty-relay.athens96.workers.dev`에 연결한다. 다른 릴레이를 쓰려면 빌드할 때 `VITE_MIGHTY_RELAY=wss://relay.example.org`처럼 경로 없는 `wss://` 출처를 지정한다. 형식이 다르면 빌드가 실패한다. 사이트 CSP의 `connect-src`에도 같은 주소를 넣어야 하고 호스트가 발급하는 웹 정보의 릴레이도 같아야 한다.
