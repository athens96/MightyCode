# 컴퓨터 유즈: 지금 있는 것과 할 일 (MC-161)

에이전트가 화면을 보고(눈) 다루는(손) 기능의 현재 상태와 계획이다. 다른 AI 앱과 스킬·MCP를 조사한 내용, 출처, 위험, 일감·위키 기록은 [computer-use-research.md](computer-use-research.md)에 있고, 같은 내용이 MightyWork 위키 "컴퓨터 유즈 조사와 할 일 (2026-12)"에 있다. 이 문서의 표는 `native/tauri/crates/mighty-delegation/tests/computer_use_doc.rs`가 코드와 견준다. 기능을 더하거나 바꾸면 이 문서도 고친다.

## 왜 앱이 도구로 내는가

창은 CLI를 대화형 화면 없이 실행한다(`claude --print`, `codex app-server`·`codex exec`, `agy --print`). 문서로 확인한 바로는 Claude Code의 컴퓨터 유즈는 `-p`에서 동작하지 않고, Codex의 컴퓨터 유즈와 브라우저는 데스크톱 앱의 기능이다. Claude in Chrome의 `-p`, agy `/browser`의 비대화형 동작은 문서에 없어 실기로 확인한다(MC-163).

## 에이전트가 쓰는 웹·화면 도구

mighty-terminal MCP 서버의 도구 가운데 웹이나 화면에 닿는 것이다. 이 컴퓨터의 워크스페이스에 있는 Claude와 Codex 창에만 붙고, 붙어도 쓸 수 없는 때가 있다(아래 표).

| 도구 | 보기 | 손 | 범위 |
|---|---|---|---|
| `open_url` | 아니요 | 아니요 | 사용자의 기본 브라우저로 http(s) 주소를 열기만 한다 |
| `mighty_browser_check` | 오류·접근성 요약 | 아니요 | 창의 dev 서버를 창 없는 비공개 프로필 브라우저로 연다. 스크린샷은 저장하고 파일 이름과 모든 창이 함께 쓰는 폴더의 절대 경로를 돌려준다. 답에 그림은 없다 |

## 브라우저 점검을 쓸 수 없거나 덜 보는 때

| 때 | 결과 |
|---|---|
| Codex 창의 `acceptEdits` | 거절. 미리 허용하는 도구가 `read_latest_output`뿐이고 `codex exec`는 물을 수 없다 |
| Codex 창의 `manual` | 거절. 미리 허용하는 도구가 없다 |
| Codex 창의 `onRequest` | 승인 카드로 묻는다 |
| Codex 창의 `fullAccess` | 묻지 않고 쓴다 |
| Claude 창 | 창의 권한 모드를 따른다 |
| SSH 워크스페이스 | 도구가 붙지 않고, 불러도 거절 |
| 원격(페어링) 워크스페이스 | 도구가 붙지 않고, 불러도 거절 |
| 주소를 주지 않았고 도는 실행 액션의 주소가 없음 | 거절 |
| 창에 포트 범위도 실행 액션도 없음 | 어떤 주소도 거절 |
| 경로가 3개를 넘거나 `/`로 시작하지 않음 | 거절 |
| 브라우저가 설치되지 않음 | 실패가 아니라 `available: false`와 이유 |
| 브라우저가 시작되지 않음 | 실패가 아니라 `available: false`와 이유 |
| 페이지가 5초 안에 열리지 않음 | 그 페이지의 오류로 적고 다음 경로로 간다 |
| 스크린샷을 찍지 못함 | 답에서 파일 이름이 빠짐. 나머지 결과는 그대로다 |

그래서 MC-165의 도구도 Codex에서 쓰려면 모드마다 무엇을 미리 허용할지 정해야 한다. 정하지 않으면 `acceptEdits`의 Codex는 읽기조차 못 한다.

## 빈 곳

상태는 그 항목이 코드에 `없음`인지 `있음`인지다. `있음`이 좋은 것도(이동 차단) 고칠 것도(DevTools 포트, 스크린샷 폴더) 있다. 테스트가 코드에서 같은 것을 찾아 견준다.

| 항목 | 상태 | 코드에서 찾는 것 | 일감 |
|---|---|---|---|
| 도구 답의 그림 | 없음 | `native/tauri/crates/mighty-delegation/src/mcp`의 `"image"` | MC-164 |
| 브라우저 점검의 이동 차단 | 없음 | `native/tauri/src-tauri/src/verify/cdp.rs`의 `"Fetch.enable"` | MC-164 |
| 라이브 프리뷰의 이동 차단(맨 위 프레임만, 페이지 안 프레임과 하위 요청은 막지 않음) | 있음 | `native/tauri/src-tauri/src/preview/session.rs`의 `"Fetch.enable"` | MC-7 |
| macOS 화면 캡처 | 없음 | `native/tauri/crates/mighty-platform-macos/src`의 `impl ScreenCapture for` | MC-170 |
| macOS 화면 입력 | 없음 | `native/tauri/crates/mighty-platform-macos/src`의 `impl RemoteInput for` | MC-170 |
| Windows 화면 캡처 | 없음 | `native/tauri/crates/mighty-platform-windows/src`의 `impl ScreenCapture for` | MC-170 |
| Windows 화면 입력 | 없음 | `native/tauri/crates/mighty-platform-windows/src`의 `impl RemoteInput for` | MC-170 |
| 인증 없는 루프백 DevTools 포트를 여는 브라우저 | 있음 | `native/tauri/src-tauri/src/verify/browser.rs`의 `--remote-debugging-port=` | MC-166 |
| 모든 창이 함께 쓰는 스크린샷 폴더의 경로를 에이전트에게 줌 | 있음 | `native/tauri/src-tauri/src/verify/mod.rs`의 `"screenshotFolder"` | MC-164 |

DevTools 포트: 앱이 띄운 브라우저(점검·프리뷰)의 포트에는 같은 사용자의 어떤 프로그램이든 붙을 수 있다. 웹 페이지의 연결은 `--remote-allow-origins`를 주지 않아 막히지만, 에이전트의 셸 명령은 막히지 않는다. 그래서 도구에만 승인과 허용 목록을 두면 셸로 건너뛸 수 있다. 손이나 로그인 프로필을 만들기 전에 `--remote-debugging-pipe`로 바꾼다(MC-166). 로그인 프로필 폴더도 같은 사용자의 셸이 읽을 수 있다. Mac 샌드박스는 앱 데이터 폴더 읽기를 막지만 기본으로 꺼져 있으므로, 로그인 프로필(MC-167)은 샌드박스가 켜진 워크스페이스에서만 쓴다.

스크린샷 폴더: 다른 창과 워크스페이스의 화면도 같은 폴더에 최근 100장이 남는다. 파일을 읽을 수 있는 에이전트는 남의 화면도 볼 수 있다. 그림을 답에 넣으면서(MC-164) 폴더 경로는 빼고 창마다 나눈다.

## 브라우저 점검의 처음 주소

창의 포트 범위가 4100~4109이고 실행 액션 주소가 `http://localhost:5173`일 때의 예다.

| 주소 | 결과 |
|---|---|
| `http://localhost:4100/` | 허용 |
| `http://127.0.0.1:4109/settings` | 허용 |
| `http://localhost:5173/` | 허용 |
| `http://[::1]:4100/` | 허용 |
| `HTTP://LOCALHOST:4100/` | 허용 |
| `https://localhost:4100/` | 허용 |
| `http://2130706433:4100/` | 허용 |
| `http://localhost:4099/` | 거절 |
| `http://localhost/` | 거절 |
| `http://localhost.:4100/` | 거절 |
| `http://0.0.0.0:4100/` | 거절 |
| `http://localhost:65536/` | 거절 |
| `localhost:4100` | 거절 |
| `http://localhost:4110/` | 거절 |
| `https://example.com/` | 거절 |
| `http://localhost.example.com:4100/` | 거절 |
| `http://user:pw@localhost:4100/` | 거절 |
| `http://192.168.0.10:4100/` | 거절 |
| `file:///etc/passwd` | 거절 |

`2130706433`은 `127.0.0.1`을 숫자 하나로 쓴 것이라 읽은 뒤에는 같은 주소다. 포트를 쓰지 않으면 80(https는 443)으로 본다. 이 규칙은 처음 여는 주소에만 적용된다. 점검이 연 페이지가 다른 주소로 옮겨 가는 것은 아직 막지 않는다(MC-164).

## 할 일

묶음 일감은 MC-162다. 크기는 S(며칠), M(한두 주), L(그 이상)이다.

| 일감 | 내용 | 크기 | 먼저 끝나야 할 것 |
|---|---|---|---|
| MC-163 | CLI에 든 것이 우리 창에서 되는지 실기 확인 | S | — |
| MC-164 | 스크린샷을 그림으로 보기, 페이지 이동도 주소 규칙으로 막기 | S | — |
| MC-166 | 공통 안전층: 허용 목록·승인·멈춤·기록, 브라우저를 pipe로 조종 | M | — |
| MC-165 | 브라우저 손: dev 서버에서 읽기·누르기·입력·찍기 | M | MC-164, MC-166 |
| MC-167 | 바깥 사이트와 로그인 유지 브라우저 | M | MC-165, MC-166 |
| MC-168 | 에이전트 브라우저를 보고 넘겨받기(프리뷰·휴대폰) | M | MC-165 |
| MC-169 | 화면 손 드라이버 고르기(가상 머신 시험) | S–M | — |
| MC-170 | 화면 손 도구(맥 먼저, 기본 꺼짐) | L | MC-166, MC-169 |
| MC-171 | 떨어진 화면에서 우리 앱 확인 | M–L | — |
| MC-172 | 도구 모음에 컴퓨터 유즈 도구 추천 | S–M | — |
| MC-173 | 휴대폰 앱을 시뮬레이터에서 확인 | S–M | — |
| MC-174 | 보여 주고 스킬 만들기 | L | MC-165, MC-166, MC-167 |

첫 묶음 추천은 MC-163 → MC-164 → MC-166 → MC-165 → MC-172다. 새 OS 권한이 필요 없다.

에이전트에게 손을 주는 일감(MC-165, MC-167, MC-168, MC-170, MC-174)은 모두 안전층(MC-166) 뒤다.

## 원칙 (제안)

1. 파일·명령 → MCP → 브라우저 → 화면 순서로, 좁고 싼 것을 먼저 쓴다.
2. 보기가 조작보다 먼저다.
3. 좌표보다 접근성 트리의 요소 번호(ref)로 다룬다. 임의 JavaScript 실행 도구는 두지 않는다.
4. 떨어진 곳이 먼저다: 비공개 프로필 → 에이전트 전용 프로필 → 가상 머신 → 내 화면. 사용자의 로그인된 브라우저에는 붙지 않는다.
5. 기본은 꺼짐이고, 물을 수 없는 실행에서는 거절한다. 봇·루프·위임 자식은 따로 켠다.
6. 보내기·결제·지우기·올리기·권한 바꾸기는 매번 사람이 확인한다. 로그인과 암호는 사람이 넣는다.
7. 페이지와 화면의 글은 지시가 아니라 자료다.
