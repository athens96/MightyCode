# 릴리스 순서 (Windows PC에서 한 단계씩)

`scripts/release.py`가 릴리스를 열 단계로 나눠 한 번에 하나씩 돌린다. 단계마다 앞 단계가 끝났는지 확인하고(`--force`로 건너뛸 수 있지만 `push`·`upload`·`github`에는 쓸 수 없다), 진행 상태는 `release/<버전>/state.json`에 남긴다(`release/`는 git에 올라가지 않는다). 밖으로 내보내는 단계(`push`, `upload`, `github`)는 `--yes`가 없으면 할 일만 보여 주고 멈춘다.

```
check → version → push → ci → download → manifest → page → upload → github → verify
```

`python scripts/release.py status`가 끝난 단계와 다음 단계를 보여 주고, `python scripts/release.py next [옵션]`은 다음 단계를 돌린다(내보내는 단계는 여전히 `--yes`가 있어야 한다).

## 준비물

| 무엇 | 어디에 쓰나 |
|---|---|
| main 브랜치, 깨끗한 작업 트리 | `check`, `version` |
| `gh auth login` | `ci`, `download`, `github`, `verify` |
| `wrangler` (npm 전역 설치)와 그 OAuth 로그인 | `upload` — 스크립트는 로그인 상태를 묻지 않으므로 올리기 전에 `wrangler login`이 되어 있어야 한다 |
| `pip install cryptography` | 서명 확인 (로컬 서명을 고르면 서명에도) |
| main에 있는 `.github/workflows/release-manifest.yml`과 환경 `release`의 시크릿 `MIGHTY_UPDATE_SIGNING_KEY` | `manifest` — CI가 서명한다. 개인 키는 이 시크릿에만 있고 어느 PC에도 없다. `workflow_dispatch` 워크플로라 기본 브랜치(main)에 있어야 부를 수 있다. 설정은 아래 [서명 키와 GitHub 설정](#서명-키와-github-설정) |
| (대안) 업데이트 서명 키 파일 경로 | 키 파일이 있을 때만: `check --sign-key`나 `manifest --sign-key`로 주면 CI 대신 로컬에서 서명한다. 스크립트는 경로만 넘기고 내용은 `make-update-manifest.py`만 읽는다 |
| (폰 앱의 네이티브 부분을 바꿨다면) EAS `preview` 프로필로 만든 APK, 환경 변수 `GOOGLE_SERVICES_JSON` | `manifest --apk` |
| (폰 앱의 JavaScript만 바꿨다면) main에 있는 `.github/workflows/phone-update.yml`과 환경 `release`의 시크릿 `MIGHTY_PHONE_UPDATE_SIGNING_KEY`, `gh`·`wrangler` 로그인, `GOOGLE_SERVICES_JSON` | `phone` — CI가 번들을 빌드·서명하고 R2에 올린다. 아래 [폰 앱 번들 업데이트](#폰-앱-번들-업데이트) |

## 릴리스 PR (check 앞)

릴리스하지 않은 커밋은 먼저 PR(`release/<버전>` → `main`)을 거친다. 그래야 CI와 리뷰가 릴리스 커밋 전에 같은 트리를 본다. 순서는 시간을 줄이도록 정했다(MC-281, 0.7.5가 4시간 46분 걸린 까닭들):

1. **리뷰를 먼저, PR을 열기 전에.** `git switch -c release/<버전>`을 만들고 push하기 전에 `git diff origin/main...release/<버전>`을 리뷰한다(pstack `interrogate`, 없으면 omc `interrogate`, 없으면 읽기만 하는 리뷰 에이전트). 고칠 것을 그 브랜치에 커밋한다. PR의 CI가 도는 중에 리뷰 수정을 올리면 CI가 처음부터 다시 돈다(0.7.5에서 26분).
2. **PR을 열기 전에 로컬 검사를 한 번에.** 리뷰 수정을 커밋한 뒤 `python scripts/release.py preflight`를 돌린다(MC-319). 열린 PR에 고친 커밋을 올릴 때마다 PR CI가 처음부터 다시 돈다(한 번에 90분쯤). 0.7.6은 스타일 고정, cargo fmt, 맥 빌드, Tauri 실패로 네 번 다시 돌았다. 아래 검사를 모두 돌리고, 하나가 실패해도 나머지를 계속 돌린다. 끝에 실패한 검사와 그 검사가 따라 하는 CI 잡, 로그(`release/preflight/<번호>.log`)를 보여 주고 1로 끝난다. 고쳐 커밋하고 통과할 때까지 다시 돌린다. 통과하기 전에는 push하지 않고 PR을 열지 않는다. 통과하면 `git push -u origin release/<버전>`과 `gh pr create --base main`을 한다. 가장 오래 걸리는 cargo test(로컬에서 10분 넘게)는 `--skip-tests`로 뺄 수 있다. PR 전에는 빼지 않고 돌린다. `--skip-tests`는 Rust 테스트와 상관없는 수정 뒤에 빨리 다시 볼 때만 쓴다. 진행 중인 릴리스가 없어도 돈다.

   | 검사 | 명령 | 따라 하는 CI 잡 |
   |---|---|---|
   | 스타일 엔진 고정 | `bash scripts/check-style-freeze.sh` | `style-freeze.yml` |
   | 로케일 | `node scripts/check-locales.js --check --touched-since <scripts/locale-touched-baseline>` | `native-windows.yml` windows, `mobile-relay-scripts.yml` scripts |
   | 디자인 토큰 | `node scripts/check-design-tokens.js --check` | `native-macos.yml` macos-tests, `native-windows.yml` windows, `mobile-relay-scripts.yml` scripts |
   | 도움말 빌드 | `node scripts/help/build.mjs --check` | `mobile-relay-scripts.yml` scripts |
   | 스크립트 테스트 | `node --test scripts/tests/*.test.mjs`(네 개), `python -m unittest scripts/tests/test_release.py scripts/test_delegation_record.py`, `scripts/tests/`의 셸 검사 네 개 | `mobile-relay-scripts.yml` scripts |
   | 페이지 | `native/windows/web`에서 `npm run typecheck`, `npm test` | `native-tauri.yml` tauri, `native-windows.yml` windows |
   | Claude 모드 | `mods/mighty-bridge/tests`에서 `npm run check` | `native-macos.yml` macos-tests |
   | 폰 앱 | `mobile`의 `package.json`·`package-lock.json` 사본에서 CI의 npm(`npx npm@10.9.9 ci --dry-run`, Node 22에 든 npm)으로 lock 파일을 검사하고(MC-493: 이 맥의 npm 11이 받아 준 lock을 CI의 npm 10이 거절한 적이 있다), `mobile`에서 `npm run typecheck`, `npm test` — `mobile/`, `native/contracts/`, `native/tauri/crates/mighty-remote/src/push/`, `assets/icons/`가 바뀌었을 때만 | `mobile-relay-scripts.yml` mobile |
   | 릴레이·폰 업데이트 Worker | `relay`·`relay/cloudflare`·`phone-updates`의 빌드나 타입 검사와 테스트 — 그 폴더가 바뀌었을 때만 | `mobile-relay-scripts.yml` relay, relay-cloudflare, phone-updates |
   | 웹 클라이언트 | `node scripts/install-web.mjs web`(설치가 필요할 때), `web`에서 tsc·vite build·vitest, `node web/qa/bundle.mjs` — `web/`, `locales/`, `native/windows/web/src/`의 `i18n/`·`icons/`·`assets/`, `native/licenses/lucide-LICENSE`, `native/contracts/fixtures/web-0.9.json`, `mobile/src/api/`, `scripts/install-web.mjs`, `web.yml`이 바뀌었을 때만(MC-498) | `web.yml` web |
   | 계정 서버 | `node scripts/install-web.mjs auth`(설치가 필요할 때), `auth`에서 [Rust 빌드와 테스트](../auth/README.md), tsc와 `node --test test/*.test.ts`, `node auth/deploy/oracle/runtime-check.mjs`, `python -B -m unittest discover -s auth/deploy/oracle/tests` — `auth/`, `scripts/deploy-web.sh`, `scripts/install-web.mjs`, `web.yml`이 바뀌었을 때만 | `web.yml` auth |
   | 웹·컴퓨터 연결 (e2e) | 웹과 계정 서버를 빌드한 뒤 `node web/qa/loopback.mjs`, `node web/qa/journey.mjs`, `node web/qa/browser.mjs`(실제 Chromium과 WebKit, 없으면 내려받음. 화면별 사례 51개씩) — 위 두 줄의 경로나 `native/tauri/crates/`, `native/tauri/Cargo.*`가 바뀌었을 때만(MC-532) | 없음. 릴리스 전 이 컴퓨터에서만 |
   | Tauri 소스 가드 | `native-tauri.yml` guards 잡의 스크립트를 그대로 `pwsh`로 (pwsh가 없으면 건너뜀) | `native-tauri.yml` guards |
   | Rust | `cargo fmt --all --check`(Windows에서는 패키지마다), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace --no-fail-fast`(CI가 건너뛰는 세 개도 여기서는 돌린다, MC-539)와 nextest가 돌리지 않는 문서 테스트 `cargo test --workspace --doc`(MC-317), 테스트 뒤 고정 스타일 파일이 그대로인지 | `native-tauri.yml` tauri, `native-macos.yml` macos-rust, `native-windows.yml` rust |

   "바뀌었을 때"는 `origin/main`과의 merge-base에서 작업 트리까지(커밋하지 않은 것과 새 파일 포함)다. `origin/main`이 없으면 모두 돌린다. `node_modules`가 없거나 `package-lock.json`보다 오래된 폴더(`node_modules/.package-lock.json`의 시각으로 본다)는 먼저 `npm ci`를 한다(`web`·`auth`는 `node scripts/install-web.mjs`로). 병합으로 새 패키지가 들어왔는데 설치하지 않으면 CI에는 없는 실패가 난다. 맥에서는 Rust 검사를 CI의 맥 잡처럼 libghostty와 함께(`MIGHTY_MAC_NATIVE=1`, `scripts/fetch-ghosttykit.sh`) 돌린다. 받지 못하면 경고하고 그것 없이 돌린다.

   로컬에서 잡지 못하는 것: 앱 빌드(`npm run tauri build`, `build-tauri-macos.sh`, `build-tauri-windows.ps1`), 앱을 띄우는 스모크와 도움말 촬영, 설치 프로그램 시험, 성능 시나리오(`perf.yml`), npm·cargo audit. 맥에서는 Windows에서만 컴파일되는 코드(`cfg(windows)`)를 clippy와 테스트가 보지 못한다. 그 반대도 같다. 이것들은 PR CI가 본다.
3. **PR CI는 `pr-watch`로 본다.** `gh pr checks <n> --watch`는 모든 검사가 끝나야 돌아오므로 0.7.5의 Windows 실패를 30분 늦게 알았다. `python scripts/release.py pr-watch [<PR 번호>]`는 `gh pr checks <n> --json name,bucket,link,workflow,event`를 `--interval`초(기본 60)마다 읽어 끝난 검사를 한 줄씩 보여 주고, 검사 하나가 실패하는 순간 그 이름·링크와 `gh run view <id> --log-failed`를 보여 주고 1로 끝난다. 모두 통과하면(건너뛴 검사 포함) 0으로 끝난다. PR 번호를 빼면 `release/<릴리스 중인 버전>`, 그다음 지금 브랜치의 열린 PR을 본다. `gh`가 실패하면 다음 차례에 다시 읽고 다섯 번 잇달아 실패하면 멈춘다. 아직 검사가 하나도 없으면 기다린다. 취소된 검사는 경고 줄만 보여 주고 계속 본다. gh는 검사(워크플로·이름·이벤트)마다 가장 새 실행만 보여 주므로, 다른 검사가 다 끝났는데 취소된 것이 남으면 더 올 실행이 없는 것이라 실패로 보고 `gh run rerun <id> --failed`를 알려 준다. `--timeout-min`(기본 180분) 안에 끝나지 않아도 멈춘다. 릴리스 단계가 아니라 진행 중인 릴리스가 없어도 돈다.
4. **병합한 main을 따로 push하지 않는다.** PR이 통과하면 `git switch main && git merge --ff-only release/<버전>`만 하고 push하지 않는다. `check`가 이 push 안 된 병합을 받아들이고(아래), `push`가 병합 커밋과 릴리스 커밋을 한 번에 올린다. GitHub는 한 push의 워크플로를 push한 끝 커밋에서만 돌리므로 main CI는 릴리스 커밋에서 한 번만 돈다. 0.7.5에서는 병합을 먼저 push해 PR이 이미 시험한 트리를 main CI가 한 번 더 돌렸고, 자체 호스팅 맥 러너가 잡을 하나씩만 받아 릴리스 커밋의 macOS 잡이 그 뒤에서 32분쯤 기다렸다. PR은 그 push 뒤에 merged로 바뀐다.
5. **성능 예산을 읽는다(MC-304).** 릴리스 PR에서는 `perf.yml`이 OS마다 3회 돌고, 잡 `Perf budget`이 결과를 `perf/baseline-{macos,windows}.json`과 비교해 PR 덧글 하나로 남긴다. 경고만 하므로 PR 검사는 통과한다. 나빠진 지표가 있으면 병합 전에 그 덧글과 표 위의 러너 이미지 안내를 읽고, 이미지가 같고 원인이 이번 커밋에 있으면 MC 일감으로 남긴다. 맥에서만 난 경고는 `perf.yml`을 PR 브랜치에서 다시 돌려 또 나올 때만 남긴다(맥은 잡 사이 흔들림이 크다). 판정과 기준선 갱신은 [docs/performance.md](performance.md#성능-예산-mc-304)를 본다.

## 단계

```bash
# 1. 준비 확인 (main·깨끗함·origin/main·gh·wrangler·cryptography·서명 워크플로·버전). 노트 템플릿을 만든다.
python scripts/release.py check --version 0.4.48
#    → release/0.4.48-notes.md            GitHub 릴리스 본문 (한국어·English, 필요하면 简体中文·日本語)
#    → release/0.4.48/update-notes.md     앱의 업데이트 안내에 보일 짧은 한국어 목록
#    "(채워 주세요)"를 지우고 내용을 쓴다. {{…}} 자리는 그대로 둔다 — manifest·github 단계가
#    매번 release/0.4.48/release-notes.md로 채워 낸다(템플릿 파일은 바뀌지 않는다).

# 2. VERSION을 올리고 로컬에 릴리스 커밋 "(release) 0.4.48: <요약>"을 만든다. push는 하지 않는다.
python scripts/release.py version --summary "<한 줄 요약>" [--co-author "Claude Opus 5.5 <noreply@anthropic.com>"]

# 3. git push origin main (push 안 된 릴리스 PR 병합 커밋과 릴리스 커밋을 한 번에)
python scripts/release.py push --yes

# 4. 그 커밋의 native-macos·native-windows 실행(push 이벤트)이 끝날 때까지 1분마다 본다.
python scripts/release.py ci
#    실패하면 고친 커밋을 main에 올리고 그 커밋으로 다시:
python scripts/release.py ci --commit <고친 커밋 sha>

# 5. 아티팩트 세 개를 release/0.4.48/로 받고 Windows .sha256을 맞춰 본다.
python scripts/release.py download

# 6. CI(release-manifest.yml)에 서명을 맡겨 latest.json을 받고, 공개 키로 서명·버전·build·notes·url·sha256·크기를 확인한다.
python scripts/release.py manifest [--apk <APK 경로>]

# 7. scripts/download-page 템플릿으로 release/0.4.48/index.html을 만들고 공개 페이지와의 차이를 보여 준다.
python scripts/release.py page

# 8. R2에 올린다. 먼저 --dry-run으로 명령을 보고, 그다음 --yes.
python scripts/release.py upload --dry-run
python scripts/release.py upload --yes

# 9. GitHub 릴리스 v0.4.48 (Latest)
python scripts/release.py github --yes

# 10. 공개 latest.json·페이지·파일 크기·GitHub 첨부를 확인한다.
python scripts/release.py verify
```

## 단계별 세부

### check

`--version`으로 정한 버전을 `release/.current`에 적어 두므로, 이후 단계는 버전을 다시 주지 않아도 된다. 버전은 `x.y.z`이어야 하고 공개 `latest.json`의 버전보다 커야 한다. origin/main보다 뒤처져 있어도 멈춘다. push 안 된 로컬 커밋이 있으면 그것이 통과한 릴리스 PR을 빨리 감기로 병합한 것일 때만 넘어간다: `git fetch origin release/<버전>`이 되고, HEAD가 `origin/release/<버전>`과 같고, `origin/main`이 HEAD의 조상이고, 그 브랜치의 열린 PR(`gh pr list --head release/<버전> --state open`)의 끝이 HEAD이고, 그 PR의 검사(`gh pr checks`)가 모두 끝나 실패·취소 없이 통과(건너뜀 포함)했을 때다. 어느 PR의 검사 몇 개가 통과했는지 보여 주고, 아니면 릴리스 PR의 검사를 끝내거나 먼저 push하라고 알린다. 앞선 커밋이 없으면 PR을 묻지 않는다. wrangler는 설치만 보고 로그인은 확인하지 않는다(`wrangler whoami`를 부르지 않는다) — `upload` 전에 `wrangler login`이 되어 있어야 한다. 서명은 기본이 CI라 `gh workflow view release-manifest.yml`로 워크플로가 보이는지 확인하고, `--sign-key`를 주면 대신 그 파일이 있는지 본다. 확인하지 못한 항목이 있으면 끝나지 않은 것으로 남고, 고친 뒤 다시 돌리면 된다. 노트 파일이 이미 있으면 건드리지 않는다.

### version

`VERSION`만 바꾸는 커밋 하나를 만든다(이전 릴리스 커밋과 같다). 이미 `VERSION`이 그 버전이고 마지막 커밋이 `(release) <버전>:`이면 커밋을 새로 만들지 않는다.

### ci

빌드 번호(`Mac build`, `latest.json`의 `build`)는 빌드한 커밋의 `git rev-list --count`이다. CI(`fetch-depth: 0`)와 `scripts/build-tauri-macos.sh`가 같은 값을 `CFBundleVersion`에 넣는다. 릴리스 커밋 뒤에 CI만 고친 커밋으로 패키지를 만들 때는(`0.4.47`은 릴리스 커밋 `e2899123`(1346)이 아니라 그 뒤 `73879aeb`(1348)로 나갔다) `ci --commit <sha>`로 그 커밋을 고른다. 그 커밋은 릴리스 커밋 뒤에 있어야 하고 `VERSION`이 같아야 한다. 이후 build 번호, GitHub 태그 대상이 모두 이 커밋을 따른다.

CI는 커밋마다 다 돌지 않는다(`scripts/ci-changes.sh`, 2026-11-13). 도움말 스크린샷은 릴리스 커밋(`(release) …`)과 손으로 시작한 전체 실행에서만 찍고, 다른 플랫폼 파일만 바뀐 푸시는 그 플랫폼의 빌드를 건너뛴다(맥: `native/windows/web/` 밖의 `native/windows/`·`relay/`만, Windows: `relay/`만). 빌드할 커밋의 푸시 실행이 빌드를 건너뛰었으면 `ci`가 그 워크플로의 전체 실행(`workflow_dispatch`, `full=true`)을 main에서 시작해 그 결과를 쓴다. 이 실행은 main의 마지막 커밋을 빌드하므로, 고른 커밋이 main의 마지막 커밋이 아니면 멈추고 그렇게 하라고 알린다. 맥은 테스트(`macos-tests`)와 빌드(`macos`)가 따로 돌고, 앱을 띄우는 화면 시험·도움말 촬영은 빌드한 zip을 받아 GitHub 러너에서 도는 `macos-smoke`가 한다. 버전만 올린 릴리스 커밋(`tests=false`, MC-320)에서는 릴리스 PR이 같은 트리로 통과한 `macos-tests`와 화면 시험을 다시 돌리지 않고, `macos-smoke`는 도움말 촬영만 한다(빌드·공증은 그대로).

**자체 호스팅 맥 러너**(2026-11-18): main 푸시와 손으로 시작한 실행의 `macos-tests`·`macos`는 개발자 맥의 러너(이름·라벨 `mighty-mac`, `~/actions-runner`, 로그인 서비스 `actions.runner.athens96-MightyCode.mighty-mac`)에서 돈다. PR과 다른 브랜치는 GitHub의 `macos-latest`에서 돈다(공개 저장소라 남의 코드가 그 맥에서 돌지 않게). 그 맥에서는 앱을 띄우지 않는다(두 번째 앱이 한글 입력을 깨뜨린다): 화면 시험·도움말 촬영은 `macos-smoke`(GitHub), 공증은 `notarize-macos`(GitHub)다. CI 빌드는 언제나 ad-hoc 서명이라(`MIGHTY_CODESIGN_IDENTITY=-`) 그 맥의 서명 인증서와 키체인을 쓰지 않고, SwiftPM·Rust 캐시 복원은 GitHub 러너에서만 한다. 그 맥이 꺼져 있으면 main의 맥 잡은 러너를 기다린다: 손으로 시작하는 실행(`workflow_dispatch`)의 `hosted`를 켜면 GitHub 러너에서 돈다. 러너를 멈추려면 `~/actions-runner/svc.sh stop`, 없애려면 `svc.sh uninstall` 뒤 `config.sh remove --token <저장소 설정의 제거 토큰>`.

`ci`는 먼저 `git fetch origin main`을 하고, 고른 커밋이 origin/main에 없으면 바로 멈춘다("먼저 main에 push하세요") — 기능 브랜치 커밋을 태그하거나 오지 않을 CI를 180분 기다리지 않는다. `ci`가 다른 커밋이나 다른 실행을 고르면 `download` 이후 단계가 모두 다시 해야 하는 것으로 돌아간다.

**러너를 못 받은 잡**(MC-272): GitHub의 `macos-latest`(arm64)가 모자라면 잡이 15분쯤 기다리다 단계 하나 돌지 않고 취소된다(0.7.4의 `notarize-macos`가 두 번). 실행이 실패로 끝나면 `ci`가 `gh run view <id> --json jobs`로 잡을 보고, 성공·건너뜀이 아닌데 단계를 하나도 돌리지 않은 잡의 주석(`gh api repos/<저장소>/check-runs/<잡 id>/annotations`)을 읽는다. 주석에 "was not acquired by Runner"나 "Due to capacity constraints"(대소문자 무시)가 있으면 러너를 못 받은 잡이다. 실패한 잡이 모두 그렇다면 "GitHub 러너 부족 — … (코드 실패 아님)"과 잡 이름을 보여 주고 `gh run rerun <id> --failed`를 한 번 돌린 뒤 다시 기다린다(새 시도가 목록에 뜰 때까지 이전 시도는 끝난 것으로 보지 않는다). 다시 돌린 뒤에도 그러면 GitHub 용량 문제라고 알리고 멈춘다 — 나중에 다시 `release.py ci`. 진짜로 실패한 잡이 하나라도 있으면 지금처럼 "CI 실패"로 멈추고, 러너를 못 받은 잡은 따로 적는다. 주석을 읽지 못하면 진짜 실패로 본다.

### download

`gh run download`로 `MightyCode-native-macos`, `MightyCode-native-windows-x64`, `MightyCode-native-windows-arm64`를 받는다. 아티팩트마다 어느 실행에서 받았는지 `state.json`에 적어 두고, 파일이 있고 같은 실행에서 받은 것일 때만 다시 받지 않는다(`--redownload`로 강제로 다시 받기). 실행이 바뀌었으면(`ci --commit`) 새로 받는다. 300 MiB(`wrangler r2 object put` 한도)보다 큰 파일이 있으면 여기서 멈춘다 — 크기 게이트(480 MiB)는 통과해도 이 스크립트로는 올릴 수 없다. 서명된 `latest.json`은 `manifest` 단계가 따로 받는다.

### manifest

업데이트 서명 개인 키는 GitHub 환경 `release`의 시크릿 `MIGHTY_UPDATE_SIGNING_KEY`에만 있으므로, 기본으로 CI가 서명한다. 이것은 아무것도 내보내지 않으므로 `--yes`가 필요 없고, 부르는 명령을 먼저 보여 준다.

```bash
gh workflow run release-manifest.yml --ref main -f version=<버전> \
  -f macos_run=<ci의 macOS 실행 id> -f windows_run=<ci의 Windows 실행 id> \
  -f notes_b64=<update-notes.md의 UTF-8 base64> -f request=<버전>-<무작위 8자>
```

1. 실행 id는 `ci` 단계가 `state.json`의 `runs`에 적어 둔 값이다. 노트는 `release/<버전>/update-notes.md`(BOM은 뺀다)를 base64로 넘긴다 — 여러 줄, 따옴표, `$`가 `-f` 인자와 워크플로 셸을 그대로 지나가게 하려는 것이다. build 번호는 넘기지 않는다: 워크플로가 빌드 커밋에서 직접 센다.
2. 워크플로의 실행 이름이 `Release manifest <버전> [<request>]`라서, `gh run list --workflow release-manifest.yml --event workflow_dispatch --branch main`에서 main 실행 중 이번 `request` 값이 든 것만 고른다(전에 부른 실행이나 다른 사람이 부른 실행을 잡지 않는다). 같은 값의 실행이 둘 이상이면 멈춘다. 끝날 때까지 보고, 실행 id와 그 커밋을 `state.json`의 `manifestRun`·`manifestRunSha`에 적는다. 실패하면 `gh run view <id> --log-failed`를 알려 주고 멈춘다.
3. 워크플로(ubuntu, 잡은 `github.ref == refs/heads/main`일 때만, 환경 `release`)는 아무것도 받기 전에 두 실행의 출처를 `gh api repos/<저장소>/actions/runs/<id>`로 확인한다: 워크플로 파일이 `native-macos.yml`·`native-windows.yml`, 이벤트 `push`, 브랜치 `main`, 이 저장소(포크 아님), 완료·성공, 두 실행이 같은 커밋. 그 커밋이 디스패치한 main 커밋의 조상인지, 그 커밋의 `VERSION`이 입력 버전인지 보고, build 번호를 `git rev-list --count <커밋>`으로 센다(`ci` 단계와 같은 셈). 그다음 `run-id`로 아티팩트 세 개를 받아 Windows `.sha256`을 맞춰 보고, 해시를 고정한 `scripts/requirements-sign.txt`의 `cryptography`로(`MIGHTY_SIGNER=cryptography`) 서명한다. 시크릿은 `$RUNNER_TEMP`에 umask 077로 쓰고(비었으면 실패) `always()` 단계에서 지운다. 만든 봉투를 이 스크립트의 `verify_envelope`로 공개 키와 패키지에 대해 확인한 뒤 `latest.json`·`latest.unsigned.json`을 아티팩트 `MightyCode-release-manifest`로 남긴다. 액션은 모두 커밋 SHA로 고정했다.
4. 스크립트는 그 아티팩트를 `gh run download <id> -n MightyCode-release-manifest`로 `release/<버전>/`에 받아, 공개 키(`C02DD3qWG+A5gJdYwpaEnvpzYugo354CLtUtU+oXmZ4=`, 앱과 `.github/workflows/native-windows.yml`의 값)로 다시 확인한다. 버전·build(워크플로가 센 값이 `ci`가 적은 값과 같아야 한다)·notes·세 패키지의 url/sha256/크기가 **이 PC가 받은** 파일·노트와 같지 않으면 멈춘다. `upload`도 올리기 전에 같은 확인을 다시 한다.

`manifest`를 다시 돌리면 매번 새로 부른다 — `ci`를 다시 해 실행이 바뀌었으면 새 실행 id로 서명한다.

- `--sign-key <경로>`(또는 `check --sign-key`로 기억한 경로): 키 파일이 있을 때만 쓰는 대안. CI를 부르지 않고 `make-update-manifest.py`로 로컬에서 서명한다(Python `cryptography`). 확인은 같다. **새 키를 만들어 쓰지 않는다** — 설치된 앱은 지금 공개 키로만 확인하므로 업데이트가 멈춘다.

- `--apk <경로>`: 그 APK를 `release/<버전>/MightyCode-<버전>.apk`로 복사해 올리기·GitHub 첨부에 넣는다. APK 버전이 릴리스 버전과 다르면 `--apk-version`. 빼려면 `--no-apk`.
- `--apk`를 주면 지금 `mobile/`의 런타임 지문(`npx expo-updates fingerprint:generate --platform android`, `GOOGLE_SERVICES_JSON`이 있어야 한다)을 계산해 APK의 `assets/fingerprint`(expo-updates가 빌드 때 적고 번들을 청할 때 읽는 런타임)와 같은지 보고(다르면 이 트리에서 만든 APK가 아니고, 없으면 expo-updates가 든 APK가 아니므로 멈춘다), `release/<버전>/fingerprint.json`(`version`, `runtimeVersion`)에 적는다. 이 파일이 APK와 함께 올라가 `phone`의 기준이 된다.
- `--apk`가 없으면 폰 APK(`mightycode/android/MightyCode-android.apk`)는 그대로 두고, 노트의 Android 줄은 공개 페이지의 이전 APK 버전과 그 GitHub 릴리스 링크로 채운다. 노트에 폰 APK가 그대로라고 적어 둔다.
- 릴리스 노트 템플릿(`release/<버전>-notes.md`)은 고치지 않고, `{{DATE}}`·`{{MAC_BUILD}}`·`{{ANDROID}}`·SHA-256·크기 표를 지금 상태로 채운 본문을 `release/<버전>/release-notes.md`에 새로 쓴다. `github`가 같은 일을 다시 해서 그 파일을 쓰므로, 다시 받거나 다시 서명해도 본문의 값이 옛것으로 남지 않는다.
- 노트 파일은 BOM이 있어도 읽는다. `update-notes.md`가 비었거나 채워지지 않았으면 멈춘다.

`ci`(실행이 바뀐 경우), `download`, `manifest`, `page`를 다시 돌리면 그 뒤 단계는 다시 해야 하는 것으로 돌아간다(새 서명, 새 파일).

### page

페이지의 원본은 `scripts/download-page/index.html`(앱의 색상 토큰, 밝게·어둡게, 맥·윈도우·안드로이드·도움말 묶음)이다. `page`는 그 템플릿의 버전·APK 버전 자리를 채우고 `icon.png`를 페이지에 넣어 `release/<버전>/index.html`을 만든다. dmg가 있는 릴리스만 `<!-- dmg-begin -->` 블록(dmg 버튼, 공증 표시)을 남긴다. APK 버전은 새 APK가 없으면 공개 페이지에 적힌 것을 그대로 쓴다. 공개 페이지와의 차이(diff)를 보여 주므로 이상하면 올리지 않는다. 페이지를 고칠 때는 템플릿을 고친다. 공개 페이지에 손으로 넣은 것은 다음 릴리스에서 템플릿으로 덮이므로 남지 않는다(diff에 지워지는 줄로 보인다).

### upload

`wrangler r2 object put mightycode/<키> --file … --content-type … [--cache-control …] --remote`를 아래 순서로 부른다. 앞의 파일이 다 올라가기 전에는 그것을 가리키는 것이 공개되지 않는다. 폰 APK는 고정 키라 옛 APK를 덮어쓰므로, 업데이트(`latest.json`)가 공개된 뒤에 올린다. R2가 가끔 500을 주므로 한 객체에 세 번까지(5초, 10초 쉬고) 다시 시도하고, 세 번 다 실패하면 그 자리에서 멈춘다(뒤의 객체는 보내지 않는다). `upload --yes`를 다시 돌리면 처음부터 다시 올린다(같은 내용을 덮어쓴다).

아무것도 보내기 전에 확인한다:

- 올릴 모든 파일(패키지 다섯 개, APK)의 sha256이 `download`·`manifest` 때 적어 둔 값과 같은지, 300 MiB를 넘지 않는지. 패키지 기록이 없으면 멈춘다.
- `latest.json`이 공개 키로 서명되어 있고 파일과 맞는지.
- 공개 `latest.json`: 더 새 버전이면 멈춘다. 같은 버전인데 다른 패키지(sha256)를 가리키면 `--force-overwrite-live` 없이는 멈춘다. 읽지 못하면(네트워크) 버전 되돌림을 막을 수 없으므로 `--allow-unreadable-live` 없이는 멈춘다.

| 순서 | 키 | Content-Type | Cache-Control |
|---|---|---|---|
| 1 | `mightycode/<버전>/MightyCode-macos.zip` | `application/zip` | — |
| 2–3 | `mightycode/<버전>/MightyCode-windows-{x64,arm64}.zip` | `application/zip` | — |
| 4–5 | `mightycode/<버전>/MightyCode-windows-{x64,arm64}-setup.exe` | `application/vnd.microsoft.portable-executable` | — |
| 6 | `mightycode/latest.json` | `application/json` | `no-cache` |
| 7 | `mightycode/android/MightyCode-android.apk` (APK가 있을 때만) | `application/vnd.android.package-archive` | `no-cache` |
| 7′ | `mightycode/android/fingerprint.json` (APK와 함께, 그 런타임 지문) | `application/json` | `no-cache` |
| 8–9 | `mightycode/index.html`, `mightycode/` | `text/html; charset=utf-8` | `no-cache` |
| 10–12 | 옛 버킷 `mightyclaude`의 `mightyclaude/latest.json`(같은 파일), `mightyclaude/index.html`·`mightyclaude/`(새 주소로 보내는 페이지 `legacy-index.html`) | `application/json`, `text/html; charset=utf-8` | `no-cache` |

마지막 세 줄은 이름을 바꾸기 전의 앱(0.4.53 이하)이 업데이트와 내려받기 페이지를 찾는 옛 주소다(`docs/rename-identifiers.md`). 새 주소가 다 올라간 뒤에 쓰고, `verify`가 두 주소의 `latest.json`을 모두 확인한다. 페이지를 `mightycode/` 키에도 쓰는 까닭은 공개 버킷 주소가 `index.html`을 붙여 주지 않기 때문이다(`scripts/help/upload.sh`와 같다).

### github

노트를 지금 상태로 다시 채워(`release/<버전>/release-notes.md`) `gh release create v<버전> --draft --target <빌드 커밋> --title "Mighty Code <버전>" --notes-file release/<버전>/release-notes.md`에 패키지 다섯 개와(있으면) `MightyCode-<APK 버전>.apk`를 붙여 초안으로 만들고, 첨부가 다 붙은 뒤 `gh release edit v<버전> --draft=false --latest`로 공개한다. 그래서 파일 없는 릴리스가 공개되는 순간이 없다.

- 노트에 `(채워 주세요)`, `(fill in)`, `{{…}}`가 남아 있거나 첫 줄의 Android 버전이 APK 유무와 맞지 않으면 멈춘다. 첨부할 파일의 sha256이 기록과 다르면 멈춘다.
- 같은 태그의 릴리스가 이미 있으면 새로 만들지 않고, 빠진 첨부만 `gh release upload`로 붙이고, 초안이면 공개한다. 할 일이 있는데 `--yes`가 없으면 명령만 보여 주고 멈춘다.

### verify

공개 `latest.json`을 다시 받아 서명·버전·파일과의 일치를 확인하고, 각 패키지(와 APK) 주소의 `Content-Length`가 받은 파일 크기와 같은지, 새 APK를 냈으면 공개 `android/fingerprint.json`이 그 런타임 지문인지, 페이지가 새 버전인지, GitHub 릴리스가 초안이 아니고 첨부가 다 있는지 본다. 주소 하나를 읽지 못해도 나머지를 계속 보고, 실패한 항목을 모아 마지막에 알려 준다.

## 서명 키와 GitHub 설정

업데이트 서명 개인 키(공개 키 `C02DD3qWG+A5gJdYwpaEnvpzYugo354CLtUtU+oXmZ4=`의 짝, 0.4.48부터)는 GitHub 환경 `release`의 시크릿 `MIGHTY_UPDATE_SIGNING_KEY`와 소유자의 오프라인 백업에 있다. 0.4.47까지의 키는 잃었다([app-update.md](app-update.md#서명)). 설치된 앱은 이 공개 키로만 `latest.json`을 확인하므로, 키를 새로 만들면 기존 앱이 업데이트를 받지 못한다. 그래서 키를 지키는 설정이 릴리스의 일부다. 저장소 Settings에서 한 번:

1. **Environments → New environment `release`.**
   - Deployment branches and tags: **Selected branches and tags**, 규칙 `main` 하나만.
   - (선택) Required reviewers에 본인을 넣으면 실행마다 승인을 한 번 누른 뒤에야 시크릿이 풀린다.
2. **`release` 환경에 시크릿 `MIGHTY_UPDATE_SIGNING_KEY`를 둔다.** 저장소 시크릿의 값은 GitHub에서 읽어 낼 수 없으므로 옮기려면 원래 키 파일 내용(한 줄 base64 시드)이 필요하다. 값을 넣은 뒤 저장소 시크릿(Settings → Secrets and variables → Actions → Repository secrets)의 `MIGHTY_UPDATE_SIGNING_KEY`는 지운다. 그 사본이 없으면 저장소 시크릿을 그대로 두고, `release` 환경에는 빈 값이나 다른 값을 넣지 않는다(환경 시크릿이 없으면 잡은 저장소 시크릿을 쓴다). 이 상태에서는 이 워크플로 자체는 `main`·`release` 환경으로만 돌지만, 쓰기 권한이 있는 사람이 다른 브랜치에 올린 워크플로는 여전히 저장소 시크릿을 읽을 수 있다 — 환경 시크릿으로 옮겨야 막힌다.
3. **다른 워크플로가 시크릿을 쓰지 않게 둔다.** `native-macos.yml`의 옛 `sign-manifest` 잡은 지웠다(어느 브랜치 push든 시크릿을 받을 수 있었다). 이제 `secrets.MIGHTY_UPDATE_SIGNING_KEY`를 부르는 곳은 `release-manifest.yml`의 서명 단계 하나다.
4. (권장) Settings → Actions → General: 포크의 pull request 워크플로에 승인 요구, 기본 `GITHUB_TOKEN` 권한은 읽기 전용.
5. **키를 다시 손에 넣게 되면 오프라인 암호화 백업을 만든다** — 예: 암호로 잠근 `age`/`gpg` 파일을 USB 두 개에 따로, 암호는 비밀번호 관리자에. 백업 없이 시크릿이 지워지면(저장소 삭제·이전 등) 기존 앱은 수동 재설치 말고는 업데이트할 길이 없다.

## Mac 공증과 dmg

브라우저로 받은 Mac 앱이 Gatekeeper 경고 없이 열리려면 Developer ID로 서명하고, hardened runtime을 켜고, Apple 공증을 받아 표(ticket)를 붙여야 한다. main push에서 `native-macos.yml`의 `notarize-macos` 잡이 이 일을 하고 zip과 함께 dmg를 만든다. 저장소 변수 `MIGHTY_MAC_NOTARIZE`가 `1`이 아니면 잡은 돌지 않고 패키지는 지금까지처럼 ad-hoc zip 하나다.

- 빌드 잡은 시크릿 없이 앱을 만들어 `MightyCode-native-macos-unsigned`로 넘긴다. 공증 잡(환경 `release`, main만)이 그 앱을 `scripts/notarize-macos.sh`로 서명(`scripts/sign-macos.sh --hardened-runtime`, 바이너리마다 `native/tauri/Entitlements`의 권한)·공증·staple하고, 업데이트용 `MightyCode-macos.zip`과 첫 설치용 `MightyCode-macos.dmg`(서명·공증·staple)를 `MightyCode-native-macos`로 올린다. 이 실행이 끝나야 `release.py ci`가 성공으로 본다.
- 서명 키 업데이트(`latest.json`)는 zip만 가리킨다. dmg는 `download`가 있으면 받아 업로드(`latest.json` 앞)·GitHub 첨부·노트 표(`{{DMG_ROW}}`)·내려받기 페이지(처음이면 Mac zip 위에 버튼을 넣는다)에 함께 넣는다. 없으면 지금과 같다.
- 환경 `release`의 시크릿 다섯 개:

| 시크릿 | 값 |
|---|---|
| `MIGHTY_DEVELOPER_ID_P12` | Developer ID Application 인증서와 개인 키의 `.p12`, base64 한 줄 |
| `MIGHTY_DEVELOPER_ID_P12_PASSWORD` | 그 `.p12`의 비밀번호 |
| `MIGHTY_NOTARY_KEY_P8` | App Store Connect API 키(`AuthKey_….p8`) 내용 |
| `MIGHTY_NOTARY_KEY_ID` | 그 키 ID |
| `MIGHTY_NOTARY_ISSUER_ID` | Issuer ID |

- 켜기: 시크릿을 넣은 뒤 `gh variable set MIGHTY_MAC_NOTARIZE --body 1`. 끄려면 변수를 지운다.
- hardened runtime의 권한: 앱은 터미널이라서 Apple Events·마이크·카메라를 가진다(창에서 실행한 명령이 요청하면 macOS가 앱에 묻는데, 권한이 없으면 묻지 않고 거부한다). JIT 권한은 없다: 앱 안 브라우저가 없어(웹 페이지는 기본 브라우저에서 열림) 앱 프로세스에서 도는 브라우저 엔진이 없고, 화면의 WKWebView는 따로 된 프로세스에서 돈다. 헬퍼 앱·내장 Node도 없다. Developer ID가 아닌 인증서(`Mighty Claude Dev`, ad-hoc)는 Team ID가 없어 라이브러리 검증을 통과할 수 없으므로 `MIGHTY_HARDENED_RUNTIME=1`로 시험할 때만 `disable-library-validation`이 붙는다.
- Developer ID로 서명 주체가 바뀐 첫 버전으로 업데이트하면 키체인 "항상 허용"과 화면 기록·손쉬운 사용 권한을 한 번 다시 줘야 한다. 업데이트 노트에 적는다.

## 폰 앱 번들 업데이트

폰 앱(`mobile/`)은 `expo-updates`로 APK를 다시 깔지 않고 JavaScript 번들만 바꿀 수 있다. 번들은 우리 서버에서만 받는다: Cloudflare Worker `mighty-phone-updates`(`phone-updates/`, [phone-updates.md](phone-updates.md))가 R2에 둔 서명된 매니페스트를 돌려준다. EAS Update 무료 요금제는 업데이트에 서명하지 못해서 쓰지 않는다. 앱은 `mobile/certs/phone-update-certificate.pem`(RSA 2048)으로 매니페스트의 서명을 확인하고, 서명이 틀리면 받지 않는다. 개인 키는 GitHub 환경 `release`의 시크릿 `MIGHTY_PHONE_UPDATE_SIGNING_KEY`에만 있다. 데스크톱의 `latest.json`처럼 CI만 서명하고, 어느 PC에도 키가 없다.

번들은 **같은 런타임**의 APK에만 간다. 런타임은 `app.json`의 `runtimeVersion: {policy: "fingerprint"}`, 곧 네이티브 부분(모듈·플러그인·권한·Expo 버전·`android/`를 만드는 설정)의 지문이다. `mobile/fingerprint.config.js`가 릴리스마다 바뀌는 버전 필드(`version`, `versionCode`, `buildNumber`)와 저장소 밖의 `google-services.json` 경로, 그리고 Gradle이 돌 때마다 패키지 자신의 `build.gradle`이 고쳐 쓰는 `@react-native-masked-view/masked-view`의 `AndroidManifest.xml`(MC-435, 빌드도 컴파일 전에 똑같이 고쳐 쓰므로 APK에 닿지 않는다)을 지문에서 뺀다 — 그래서 Firebase 설정만 바꿨을 때는 지문이 같아도 새 APK를 직접 내야 한다.

```bash
# HEAD의 번들을 CI가 빌드·서명하게 하고, 받아서 확인한 뒤 올릴 순서를 보여 준다 (올리지 않는다).
GOOGLE_SERVICES_JSON=<경로> python scripts/release.py phone
# 같은 일을 하고 R2에 올린 뒤 Worker가 그 매니페스트를 주는지 확인한다.
GOOGLE_SERVICES_JSON=<경로> python scripts/release.py phone --yes
# 되돌리기: main의 예전 커밋을 다시 빌드해 낸다.
python scripts/release.py phone --commit <예전 main 커밋> --yes
# 멈추기: 지금 번들을 내린다 (Worker가 "업데이트 없음"으로 답한다).
python scripts/release.py phone --withdraw [--yes]
```

`phone`은 릴리스 단계가 아니라 진행 중인 릴리스가 없어도 돈다. 준비물은 `gh auth login`, `wrangler login`, `pip install cryptography`이다. 순서:

1. 공개 `android/fingerprint.json`(마지막으로 낸 APK의 런타임 지문)을 읽는다. 없으면 번들을 받을 APK가 아직 없으므로 멈춘다 — `expo-updates`가 든 APK를 `manifest --apk`로 먼저 낸다.
2. 보낼 커밋은 `--commit`이나 HEAD다. `git fetch origin main` 뒤 그 커밋이 `origin/main`에 없으면 멈춘다 — 먼저 push한다. CI는 main의 커밋만 빌드한다.
3. HEAD를 보낼 때는 지금 `mobile/`의 지문(`GOOGLE_SERVICES_JSON`이 있어야 한다)이 공개 지문과 다르면 멈춘다. 네이티브가 바뀐 것이므로 APK를 새로 만들어 `manifest --apk`로 낸다. `mobile/`이나 `VERSION`에 커밋하지 않은 변경이 있어도 멈춘다. 보낸 번들은 커밋으로 되짚을 수 있어야 한다. 예전 커밋(`--commit`)은 이 확인을 건너뛰고 CI가 그 커밋의 런타임을 본다.
4. `gh workflow run phone-update.yml --ref main -f commit=<sha> -f request=<토큰>`으로 CI를 부르고, 실행 이름의 `[<토큰>]`으로 이번 실행을 찾아 끝날 때까지 본다(`manifest`와 같은 방식). 워크플로는 잡 둘로 돈다. `build` 잡은 시크릿 없이 그 커밋을 꺼내 `npm ci`, 대신 쓸 `google-services.json`으로 지문을 계산해 공개 지문과 다르면 실패하고("native code changed: ship a new APK"), `npx expo config --type public --json`과 `npx expo export --platform android`를 만든다. `sign` 잡(환경 `release`, main만)은 npm을 돌리지 않은 새 러너에서 시크릿을 umask 077 파일로 쓰고 `scripts/make-phone-update.py`로 서명한 뒤 `always()` 단계에서 지운다. 결과를 앱의 인증서로 다시 확인하고 아티팩트 `MightyCode-phone-update`로 남긴다. 아무것도 내보내지 않는다.
5. 아티팩트를 `release/phone/<토큰>/`에 받아 `make-phone-update.py`의 같은 확인(`--verify`)을 저장소의 인증서로 다시 한다: 봉투 형식, 서명, 런타임이 공개 지문과 같은지, 모든 파일의 SHA-256이 매니페스트와 같은지, 빌드한 커밋이 고른 커밋인지.
6. 올릴 순서를 보여 준다. 파일을 모두 먼저(`public, max-age=31536000, immutable`), `update.json`을 맨 나중에(`no-cache`) 올린다. `--yes`가 없으면 여기서 멈춘다. `phone`만 돌려도 CI는 한 번 빌드하고, `phone --yes`는 다시 빌드해서 올린다.
7. `--yes`면 `wrangler r2 object put`으로 올리고(실패하면 세 번까지 다시), Worker에 폰과 같은 헤더로 물어 200, 같은 매니페스트, 같은 `expo-signature`가 오는지 본다.

R2에는 `mightycode/phone/android/<런타임>/update.json`(지금 번들의 봉투 하나, 이것만 바꾸면 한 번에 바뀐다)과 `mightycode/phone/android/<런타임>/<업데이트 id>/<sha256><.확장자>`(번들과 그림·글꼴, 바뀌지 않는다)가 생긴다. 폰은 앱을 열 때 번들을 받아 두고 「새 버전을 받아 두었습니다」 안내를 띄운다. 「다시 시작」을 누르거나 다음에 앱을 다시 열면 새 번들로 바뀐다. 폰에 보이는 버전(호스트 화면 아래)은 번들의 버전이다.

- **되돌리기**: `phone --commit <예전 main 커밋> --yes`. 앱은 지금 쓰는 번들보다 `createdAt`이 새 번들만 받으므로 예전 `update.json`을 다시 올려서는 되돌릴 수 없다. 예전 커밋을 새 `createdAt`으로 다시 빌드해 낸다. 그 커밋의 런타임이 공개 지문과 다르면 CI가 멈춘다.
- **멈추기**: `phone --withdraw --yes`는 공개 런타임의 `update.json`을 지운다(`wrangler r2 object delete`). Worker는 204("업데이트 없음")로 답하고, 폰은 이미 받은 번들을 그대로 쓴다. `--yes`가 없으면 명령만 보여 준다.

처음 한 번 하는 설정:

1. 키와 인증서: `npx expo-updates codesigning:generate`로 만들었다(끝남). 인증서는 `mobile/certs/phone-update-certificate.pem`으로 저장소에 있다. 개인 키는 저장소에 넣지 않는다 — 시크릿에 넣고 소유자가 오프라인으로 보관한다. 키를 새로 만들면 지금 깔린 APK는 새 번들을 받지 못한다.
2. GitHub 환경 `release`에 시크릿 `MIGHTY_PHONE_UPDATE_SIGNING_KEY`를 둔다(개인 키 PEM 내용 그대로, PKCS#8이나 PKCS#1). 이 시크릿을 부르는 곳은 `phone-update.yml`의 서명 단계 하나다. 워크플로는 `workflow_dispatch`라 main에 있어야 부를 수 있다.
3. Worker를 `phone-updates/`에서 배포한다([phone-updates.md](phone-updates.md)). 릴리스는 Worker를 배포하지 않는다.

로컬 APK 빌드(`eas build --local`)는 빌드 폴더에서 다시 계산한 지문이 이 PC의 지문과 다르면 멈춘다. `node_modules`를 손으로 고쳤거나 그 안에 빌드 찌꺼기가 있으면 생기므로(`mobile/android`에서 Gradle을 돌리면 고쳐지는 masked-view 매니페스트는 MC-435부터 지문에서 빠진다), `npx expo-updates fingerprint:generate --platform android --debug`를 두 곳에서 돌려 `sources`를 비교하고 그 파일을 되돌린다.

## 도움말 갱신

앱 버전과 화면도 바뀌므로 릴리스마다 `verify` 뒤에 [도움말](help/README.md)을 갱신한다. 홈페이지의 문서 링크도 앱과 같은 R2 도움말로 연결된다. `scripts/site/sync-help.sh`는 오프라인에서 쓸 로컬 사본을 만들 때만 쓴다.

1. 릴리스 앱을 빌드한 macOS 실행에서 `gh run download <실행 ID> -n MightyCode-macos-help-shots -D <빈 폴더>`로 화면을 받는다. 실행 ID는 `state.json`의 `data.runs.macos`에서 확인한다.
   `ci --commit`으로 CI를 고친 커밋을 골랐다면 푸시 실행은 화면 촬영을 건너뛸 수 있다. 화면이 없으면 `gh run list --workflow native-macos.yml --event workflow_dispatch --commit <data.buildCommit> --status success`에서 전체 실행(`full=true`)을 찾는다. `gh run view <실행 ID> --json headSha,conclusion`으로 커밋이 `data.buildCommit`과 같고 성공했는지 확인한 뒤 그 실행에서 화면만 받는다. 일치하는 전체 실행이나 화면이 없으면 도움말 게시를 멈춘다.
2. `node scripts/help/build.mjs --shots <폴더>`로 빌드한다. 네 언어의 `manifest.json`에 적힌 `appVersion`이 `VERSION`과 같아야 하고 모든 화면이 있어야 한다. 이전에 받은 화면이나 미리보기로 대신하지 않는다.
3. `scripts/help/upload.sh --dry-run`으로 올릴 파일을 확인하고 `scripts/help/upload.sh`로 올린다. 두 명령 모두 빌드 뒤 원문이나 출력 파일이 바뀌면 멈춘다. 공개 도움말 네 언어의 앱 버전과 화면이 맞는지 확인한다.

## 그 밖

- 테스트: `python -m unittest scripts/tests/test_release.py scripts/tests/test_make_phone_update.py` (네트워크·실제 키 없이 페이지 치환, 매니페스트 서명 확인, CI 서명 호출·실행 찾기·받기(가짜 gh와 일회용 키), 러너를 못 받은 잡 가려내기·한 번 다시 돌리기, `pr-watch`의 판정·첫 실패에서 멈추기·gh 오류 재시도, `check`가 통과한 릴리스 PR 끝의 push 안 된 병합만 받아들이기, `push`가 한 번에 올리기, 단계 순서, wrangler 명령, 폰 번들의 매니페스트·서명·확인·올리는 순서를 본다).

## Claude Code로 릴리스할 때

저장소의 `.claude/`에 릴리스를 돕는 역할이 있고, 이 저장소에서 연 Claude Code가 읽는다. 할 일과 순서는 이 문서 그대로다.

- 스킬 `release`(`.claude/skills/release/SKILL.md`): "릴리즈 해"처럼 릴리스를 부탁하면 위 단계를 밟는다. 먼저 [릴리스 PR](#릴리스-pr-check-앞)을 리뷰한 뒤 열고 `pr-watch`를 백그라운드로 돌려 첫 실패를 바로 `ci-failure`에게 넘기며, 병합한 main은 `push` 단계까지 올리지 않는다. 노트는 `release-notes`에게 백그라운드로 맡기고, `ci`와 (폰 앱의 네이티브가 바뀌었으면) EAS `preview` APK 빌드를 백그라운드 명령으로 나란히 돌린 뒤, 알림이 오면 `download`부터 `verify`와 `scripts/help/upload.sh`까지 잇는다. 폰 앱의 JavaScript만 바뀌었으면 APK 대신 `verify` 뒤에 `phone --yes`로 번들을 보낸다. `--yes` 단계는 사용자가 릴리스를 부탁했을 때만 돌린다.
- 에이전트 `release-notes`(Haiku): 마지막 릴리스 커밋(`(release) x.y.z:`) 뒤의 커밋으로 `release/<버전>-notes.md`(한국어·English·简体中文·日本語)와 `release/<버전>/update-notes.md`를 채운다. 다른 파일은 건드리지 않고 커밋·push·`release.py`를 하지 않는다.
- 에이전트 `ci-failure`(Haiku): 실패한 실행을 `gh run view --log-failed`로 읽고 실패한 잡, 테스트나 파일, 오류 글, 그럴듯한 원인을 알려 준다. 읽기만 한다.
- 두 에이전트에는 `color:`가 없다. Claude Code의 여덟 색이 모두 Mighty Code 흐름의 상태나 역할 색이라(파랑 실행, 청록 메인, 분홍 조언자, 노랑·주황 대기, 초록 완료, 빨강 오류, 보라 하위 에이전트) 기본 하위 에이전트 보라로 둔다.
