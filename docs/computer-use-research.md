# 컴퓨터 유즈 조사 (MC-161, 2026-12-01 · 다시 보기 MC-240, 2026-12-04)

다른 AI 앱에서 되는 컴퓨터 유즈, 스킬·MCP·CLI로 나온 컴퓨터 유즈, 그래서 우리가 고른 것이다. 지금 앱에 있는 것과 할 일 순서는 [computer-use.md](computer-use.md)에 있다.

조사 방법과 한계: 공식 문서와 저장소 README를 하위 에이전트가 읽어 요약했다. 별 수와 라이선스는 GitHub API로 2026-12-01에 읽었다(webapp-testing의 라이선스는 그 폴더의 LICENSE.txt, 별 수는 저장소 전체의 것이라 적지 않음). 저장소 이름은 그날 GitHub가 답한 이름이다. 긴 페이지는 뒤쪽이 잘려 요약본만 봤다. 어떤 앱이나 도구도 실제로 돌려 보지 않았다.

2026-12-04에 계획을 다시 보며 자료를 새로 읽었다(MC-240). 그때 읽은 것은 [2026-12-04에 다시 본 것](#2026-12-04에-다시-본-것)에 있고, 표의 해당 칸도 고쳤다. 이때도 도구를 돌려 보지는 않았고, 이 맥의 CLI 버전과 기능 플래그만 읽었다.

## 한눈에

- 다른 앱: 따로 된 프로필의 앱 안 브라우저, 로그인을 쓰는 Chrome, 데스크톱 화면의 세 층을 낸다.
- 구성 요소에서 브라우저용 agent-browser와 화면 조작용 cua-driver를 공식 스킬과 함께 설치할 수 있다.
- [0.8 범위 재확인](#08-범위-재확인-2026-12-13)에서 보류된 기능과 버전이 바뀐 일감을 구분했다.
- 가장 큰 위험: 프롬프트 주입, 도구를 돌아가는 DevTools 포트, 앱 전체에 붙는 macOS 권한, 우리 승인 밖에서 화면을 다루는 CLI 자체 기능.
- 정한 것과 남은 것: [사용자가 정할 것](#사용자가-정할-것). 할 일 순서는 [computer-use.md](computer-use.md#할-일)에 있다.

## 다른 AI 앱

| 앱 | 브라우저 | 데스크톱 화면 | 승인과 안전 | 우리 창에서 | 출처 |
|---|---|---|---|---|---|
| Claude Code CLI | Claude in Chrome(`--chrome`): Chrome·Edge, 사용자의 로그인을 공유. API 키와 Bedrock에서는 꺼짐 | macOS만, 연구 미리보기. claude.ai 로그인 필요 | 앱마다 세션 승인, 한 번에 한 세션, 브라우저는 보기만·터미널과 IDE는 누르기만, 다른 앱 숨김, Esc로 멈춤 | 컴퓨터 유즈는 안 됨(`-p` 미지원, Pro·Max·Ultra 요금제만), Chrome은 확인 필요(MC-163) | https://code.claude.com/docs/en/computer-use https://code.claude.com/docs/en/chrome |
| Claude 데스크톱 | 앱 안 브라우저(깨끗한 프로필)로 dev 서버를 띄우고 찍고 눌러 자동 확인 | macOS 14+·Windows. iOS 시뮬레이터는 전용 창으로 다루고 컴퓨터 유즈를 켜지 않아도 됨 | 바깥 사이트마다 승인, 거절 앱 목록. 앱 등급은 앱 종류로 고정. 문서는 Claude와 앱 사이에 샌드박스가 없다고 적음 | 데스크톱 앱 기능 | https://code.claude.com/docs/en/desktop https://support.claude.com/en/articles/14128542 |
| Codex·ChatGPT 데스크톱 | 앱 안 브라우저(따로 된 프로필), Chrome 확장(Chrome·Edge·Brave·Opera·Vivaldi) | macOS는 뒤에서, Windows는 앞쪽을 차지. macOS는 켜면 잠긴 화면에서도 | 앱과 사이트마다 승인. 터미널·자기 자신·관리자 인증은 못 다룸. 제출·구매·권한 변경·지우기 전에 물음 | 문서는 데스크톱 앱 기능으로만 적음. CLI 0.167.0에 `computer_use`·`browser_use` 플래그가 켜져 있고, 데스크톱 앱이 있으면 CLI에서 된다는 사용자 보고가 있음. 확인 필요(MC-163) | https://learn.chatgpt.com/docs/computer-use https://learn.chatgpt.com/docs/browser https://learn.chatgpt.com/docs/chrome-extension https://github.com/openai/codex/issues/20851 |
| Cursor(문서는 Grok Build로 옮겨짐) | 앱 안 브라우저, 동작마다 승인이 기본 | 클라우드 에이전트마다 격리 VM. 자체 호스트는 `--computer-use` | 영상·스크린샷·로그를 PR에 붙임, 화면 넘겨받기. 허용 목록은 최선의 노력 | 해당 없음 | https://cursor.com/blog/agent-computer-use https://docs.grok.com/build/agents-window/cloud-agent/capabilities |
| Antigravity | 앱 안 브라우저(계정별 프로필). CLI·IDE의 `/browser`는 Chrome DevTools MCP로 Chrome 144+에 붙음 | 문서에 없음 | 도메인마다 승인, 로그인·결제 페이지 막음, 올리기는 늘 확인, 녹화 남김 | `agy -p` 문서에 브라우저가 없고 받지 못한 승인은 조용히 거절됨. MCP 도구가 붙는지 확인 필요(MC-163) | https://antigravity.google/docs/browser https://antigravity.google/docs/cli/headless/ |
| VS Code | 내장 브라우저 도구 10개. 에이전트가 연 페이지는 비공개 세션이고, 내 탭은 공유를 눌러 넘기고 바로 거둠 | 실험 기능(macOS·Windows, Copilot 하네스) | 도구 호출마다 허용 또는 건너뛰기 | 해당 없음 | https://code.visualstudio.com/docs/agents/run/browser-tools https://code.visualstudio.com/docs/copilot/agents/agent-tools |
| Copilot Studio | 웹 | Windows 컴퓨터(전용 기계 권장) | 허용 목록은 행동만 막음, 이상한 지시는 사람이 메일로 확인 | 해당 없음 | https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use |
| Gemini API | 브라우저·모바일 | 데스크톱 | 동작마다 허용·확인 필요·차단을 답함. 내가 준비한 샌드박스에서 실행 | API라 앱이 직접 루프를 만들어야 함 | https://blog.google/innovation-and-ai/models-and-research/gemini-models/introducing-computer-use-gemini-3-5-flash/ https://aistudio.google.com/docs/computer-use |

앱이 직접 루프를 만드는 API도 있다. Anthropic `computer_toolset_20260801`은 요청마다 약 4,500토큰에 그림 한 장 1,000~1,800토큰이 든다(https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool). OpenAI는 `computer` 도구를 주고 GPT-6 Astra에는 코드 실행을 권한다(https://developers.openai.com/api/docs/guides/tools-computer-use). 셋 다 격리된 환경, 허용 목록, 결과가 큰 행동의 확인을 권한다.

### 배울 것

- 자동 확인(Claude 데스크톱): 바꾼 화면을 스스로 열어 눌러 본다. 턴 종료 검증과 루프에 이어진다. MC-164, MC-165.
- 증거 남기기(Cursor): 그림과 영상을 PR에 붙인다. MC-171.
- 넘기고 거두기(VS Code, Cursor): 사람과 에이전트가 같은 화면을 쓴다. MC-168.
- 앱 단계(Claude): 앱 종류마다 보기만·누르기만·모두. MC-166, MC-170.
- 보여 주고 가르치기(Codex Record & Replay, macOS, https://learn.chatgpt.com/codex/extend/record-and-replay): 한 번 해 보인 일을 스킬 초안으로. MC-174.

## 스킬·MCP·CLI: 브라우저

| 도구 | 모양 | 라이선스 | 별 | 특징 | 주의 | 우리 판단 |
|---|---|---|---|---|---|---|
| [Playwright CLI](https://github.com/microsoft/playwright-cli) | CLI·스킬 | Apache-2.0 | 15,574 | 코딩 에이전트에 권하는 쪽. 기본은 메모리 프로필 | 허용 목록은 보안 경계가 아니고 리디렉션에 걸리지 않음 | 버전 고정·메모리 프로필로 추천 목록(MC-172). 허용 목록은 경계로 치지 않음 |
| [Playwright MCP](https://github.com/microsoft/playwright-mcp) | MCP | Apache-2.0 | 40,364 | 접근성 스냅샷, CDP 주소와 확장으로 로그인된 브라우저에 붙기 | 스스로 보안 경계가 아니라고 적음. 코드 실행 도구가 있음 | CLI를 먼저 권함 |
| [Chrome DevTools MCP](https://github.com/ChromeDevTools/chrome-devtools-mcp) | MCP·CLI·스킬 | Apache-2.0 | 59,988 | 성능 추적·네트워크·콘솔 디버깅 | 사용 통계가 기본 켜짐, 허용 목록을 찾지 못함 | 버전 고정·격리 프로필·통계 끔으로 추천 목록(MC-172). 허용 목록이 없으니 로그인된 브라우저에 붙이지 않음 |
| [agent-browser](https://github.com/vercel-labs/agent-browser) | CLI·MCP·스킬 | Apache-2.0 | 54,837 | 요소 번호(ref), 도메인 허용 목록·행동 정책·확인·출력 경계 | 모두 직접 켜야 함. 허용 목록은 CDP·프로필과 함께 못 씀 | 버전 고정, 도메인 허용 목록·행동 확인을 켠 채 추천 목록(MC-172). 안전층(MC-166)의 본보기 |
| [browser-use](https://github.com/browser-use/browser-use) | CLI·라이브러리 | MIT | 122,437 | 모델이 Python으로 Chrome을 다룸 | 스스로 샌드박스가 아니라고 적음. 인증 없는 디버그 포트 | 넣지 않음 |
| [webapp-testing](https://github.com/anthropics/skills/tree/main/skills/webapp-testing) | 스킬 | Apache-2.0 | — | dev 서버를 띄우고 Playwright 스크립트를 짬 | 격리와 허용 목록 없음 | 넣지 않음. 격리가 있는 도구를 권함 |

## 스킬·MCP·CLI: 데스크톱

| 도구 | 모양 | 라이선스 | 별 | 특징 | 주의 | 우리 판단 |
|---|---|---|---|---|---|---|
| [cua-driver](https://github.com/trycua/cua) | MCP·CLI·스킬 | MIT | 33,463 | macOS 14+·Windows·Linux. 요소 토큰이 먼저이고 좌표는 그다음, 실제 커서를 움직이지 않고 뒤에서. 호스트 앱이 직접 띄우는 내장 방식과 적어 둔 앱만 다루는 방식이 있음 | 원격 측정이 기본 켜짐(Cua 문서, 환경 변수로 끔). macOS 비공개 API에 기댄다는 말은 Hermes 문서에만 있음. 선택 부품은 AGPL, 앱 일부는 FSL. 하루에도 여러 번 새 버전이 나옴 | 앱에 넣는 방향(MC-170). 넣을지의 확정은 MC-169 뒤 |
| [Peekaboo](https://github.com/openclaw/Peekaboo) | MCP·CLI | MIT | 5,559 | macOS 15+. 요소 번호, 뒤에서 입력, 앞쪽은 따로 허용 | 화면 기록·손쉬운 사용·입력 권한. 맥 전용 | 견줄 대상(MC-169) |
| [Windows-MCP](https://github.com/CursorTouch/Windows-MCP) | MCP | MIT | 12,357 | Windows 10/11. UI Automation 트리 | 실제 커서를 움직임, 원격 측정 기본 켜짐, 답이 없으면 조작을 시작함 | 버전 고정·원격 측정 끔, 경고와 함께 따로(MC-172) |
| [open-computer-use](https://github.com/iFurySt/open-computer-use) | MCP·CLI·스킬 | MIT | 3,124 | macOS·Windows·Linux, 요소 번호 | 잠긴 Mac을 잠깐 푸는 기능 | 넣지 않음 |
| [native-devtools-mcp](https://github.com/vectora-foundry/native-devtools-mcp) | MCP | MIT | 142 | macOS·Windows·Android, 접근성 동작과 OCR | 작은 프로젝트 | 넣지 않음 |
| [winappCli](https://github.com/microsoft/winappCli) | CLI | MIT | 1,404 | Microsoft의 UI Automation 명령(트리·누르기·찍기) | 공개 미리보기 | Windows 차례에 다시 봄 |

OpenClaw는 Peekaboo(대안 cua)를, Hermes Agent는 cua-driver를 얹어 쓴다(https://docs.openclaw.ai/plan/computer-use, https://hermes-agent.nousresearch.com/docs/user-guide/features/computer-use). 우리와 같은 종류의 앱이 무엇을 골랐는지는 [같은 종류의 앱이 고른 것](#같은-종류의-앱이-고른-것)에 있다.

## 스킬·MCP·CLI: 우리 앱과 휴대폰

| 도구 | 모양 | 라이선스 | 별 | 특징 | 주의 | 우리 판단 |
|---|---|---|---|---|---|---|
| [mcp-server-tauri](https://github.com/hypothesi/mcp-server-tauri) | MCP·CLI | MIT | 339 | 도는 Tauri 앱의 화면·DOM·IPC | 앱에 플러그인과 포트 9223이 필요 | 디버그 빌드에서만 비교(MC-171) |
| [WebdriverIO Tauri 서비스](https://tauri.app/develop/tests/webdriver/) | 라이브러리 | 읽지 않음 | — | 앱 안 WebDriver 서버로 macOS도 지원 | `tauri-driver`를 직접 쓰면 macOS는 안 됨 | 비교(MC-171) |
| [mobile-mcp](https://github.com/mobile-next/mobile-mcp) | MCP·스킬 | Apache-2.0 | 11,013 | iOS 시뮬레이터·Android 에뮬레이터·실제 기기 | 원격 측정 있음. HTTP 모드는 인증을 정하지 않으면 열려 있음 | 비교(MC-173) |
| [MobileBuildMCP](https://github.com/getsentry/MobileBuildMCP) | MCP·CLI·스킬 | MIT | 6,617 | 옛 XcodeBuildMCP. 빌드와 시뮬레이터 | 오류 원격 측정 | 비교(MC-173) |

### 고르는 기준

- 좌표보다 접근성 트리의 요소 번호로 다룬다. 우리 도구도 그렇게 한다.
- CLI와 스킬이 MCP보다 토큰이 적게 든다는 글이 여럿 있으나 시험이 서로 다르고 확인하지 않았다.
- 바깥 도구의 허용 목록은 대부분 스스로 보안 경계가 아니라고 적는다. 강제는 앱이 한다.

## 2026-12-04에 다시 본 것

계획을 다시 보며 읽은 것이다(MC-240). 공식 문서와 저장소, 이슈를 하위 에이전트가 읽어 요약했다. "이 맥에서 읽음"은 설치된 CLI의 출력이다.

| 무엇 | 내용 | 근거 |
|---|---|---|
| Claude Code 컴퓨터 유즈 | `-p`에서 안 된다는 문장이 그대로다. CLI는 macOS만, Pro·Max·Ultra 요금제만, Bedrock 같은 외부 제공자에서는 안 됨. `computer-use`라는 내장 MCP 서버를 `/mcp`에서 켠다 | https://code.claude.com/docs/en/computer-use |
| Claude in Chrome | `-p`에서 되는지는 문서에 없다. API 키나 `setup-token` 로그인에서는 `--chrome`을 줘도 꺼진다. 확장 1.0.36 이상 | https://code.claude.com/docs/en/chrome |
| Claude 데스크톱 | iOS 시뮬레이터 전용 창이 있고 컴퓨터 유즈를 켜지 않아도 쓴다. 앱 등급(브라우저는 보기만, 터미널·IDE는 누르기만, 그 밖은 모두)은 앱 종류로 고정이라 바꿀 수 없다 | https://code.claude.com/docs/en/desktop |
| Codex CLI 0.167.0 | `codex features list`에 `computer_use`, `browser_use`, `browser_use_external`, `browser_use_full_cdp_access`, `in_app_browser`가 모두 stable·true다. 플러그인은 설치돼 있지 않고 ChatGPT·Codex 데스크톱 앱도 없어, 우리 창에서 실제로 되는지는 모른다 | 이 맥에서 읽음(2026-12-04) |
| Codex CLI에서 컴퓨터 유즈 | 공식 문서는 데스크톱 앱 기능이라고만 적는다. 이슈 20851은 열려 있고(마지막 덧글 2026-11-26) 관리자의 답이 없다. 사용자들은 데스크톱 앱과 플러그인이 있으면 CLI에서 된다고 적었다. OpenClaw는 데스크톱 앱 번들의 플러그인을 `codex app-server`에 붙이는 방법을 문서로 냈다 | https://github.com/openai/codex/issues/20851 https://docs.openclaw.ai/plugins/codex-computer-use https://learn.chatgpt.com/docs/computer-use |
| Antigravity | 창 없는 실행(`agy -p`) 문서에 브라우저가 없다. 받지 못한 승인은 조용히 거절하고 종료 코드 0으로 이어 간다 | https://antigravity.google/docs/cli/headless/ |
| Gemini API | `computer_use` 도구의 환경은 브라우저·모바일·데스크톱이고, 동작마다 허용·확인 필요·차단을 `safety_decision`으로 답한다 | https://aistudio.google.com/docs/computer-use |
| cua-driver 버전 | 2026-12-03에 0.73.0. 한 달 전 글은 0.38.0이 가장 새것이라고 적었다 | https://github.com/trycua/cua/releases https://www.orchestriai.com/blog/cua-driver-background-computer-use-mcp |
| cua-driver 내장 방식 | 권한을 가진 앱이 드라이버를 직접 띄우면 드라이버가 그 앱의 권한을 물려받는다. 앱 밖의 도우미나 터미널이 대신 띄우면 안 된다. 승인은 드라이버가 묻지 않고 앱이 넣는 콜백(`DriverAuthorizationHost`)이 정한다 | https://github.com/trycua/cua |
| cua-driver 실행 방식 | standard(모든 앱에 입력, 기본), bounded(매니페스트에 적은 앱·폴더만, 기본 거절), unrestricted. 시작할 때 정한다. standard와 bounded는 macOS의 보안·동의 창에 입력하지 않는다 | https://cua.ai/docs/cua-driver/guides/permissions |
| cua-driver 권한 | 손쉬운 사용과 화면 기록. 내장 방식이 아니면 권한은 CuaDriver.app에 붙고 띄운 터미널에는 붙지 않는다 | https://cua.ai/docs/cua-driver/concepts/how-cua-driver-works |
| cua-driver 원격 측정 | 기본 켜짐. `cua-driver telemetry disable`이나 환경 변수(`CUA_DRIVER_RS_TELEMETRY_ENABLED=false`, `DO_NOT_TRACK=1`)로 끈다. 업데이트 확인은 따로 끈다 | https://cua.ai/docs/cua-driver/guides/operate |
| cua-driver 도구 | 68개. 스크립트 실행(`run_script`, 기본 켜짐)·녹화·앱 종료도 들어 있다. Chrome 페이지를 다루는 도구가 있고 Safari·Firefox·Tauri·WKWebView에서는 거절한다 | https://cua.ai/docs/cua-driver/reference/mcp-tools |
| cua-driver 한계 | Electron·웹 화면은 쓴 값이 안 들어가도 들어갔다고 답할 수 있어 `unverifiable`로 알린다. 다른 Space의 SwiftUI 창은 접근성 트리가 없다. 게임·캔버스 앱과 맥의 끌어 놓기는 앞쪽을 차지해야 한다 | https://cua.ai/docs/cua-driver/concepts/platform-support |
| Peekaboo | 4.9.10(2026-11-21), macOS 15+, MIT, 맥 전용. 뒤에서 누르기는 접근성으로 하고 앞쪽 동작은 따로 허용받는다. 원격 측정은 문서에 없다 | https://github.com/openclaw/Peekaboo |

OSWorld-Verified 점수는 출처마다 달랐다(가장 높은 일반 모델이 86% 안팎이라는 표가 있다). 수치는 근거로 쓰지 않는다.

## 같은 종류의 앱이 고른 것

여러 코딩 에이전트를 창으로 띄우는 앱 셋이 화면 손을 어떻게 냈는지다.

| 앱 | 드라이버 | 에이전트에게 닿는 길 | 기본과 승인 | 근거 |
|---|---|---|---|---|
| Ottam | cua-driver를 고정 버전으로 앱에 넣고 내장 방식으로 띄움. 접근성·입력·캡처 코드를 쓰지 않는다고 적음 | 자기 MCP 프록시의 따로 된 길로 Claude·Codex·OpenCode 대화에 냄 | 스위치는 꺼진 채 시작. 앱을 다루기 전에 묻는 일을 막는 조건으로 둠 | https://github.com/ottamdev/ottam/issues/78 |
| OpenClaw | 서명한 맥 앱에 cua-driver를 넣음. 맥 기본은 Peekaboo. Windows·Linux는 실험 | 내장 `computer` 도구 하나 | 맥에서는 기본 켜짐이고 동작마다 묻지 않음 | https://docs.openclaw.ai/nodes/computer-use |
| Paradev(옛 Superset) | 스킬만 넣고 드라이버(cua-driver, 맥은 Peekaboo도)는 사용자가 설치 | 스킬. 결과가 큰 행동 전에 묻도록 스킬에 적음 | 드라이버가 없으면 쓰이지 않음. 권한은 CuaDriver 앱에 붙음 | https://docs.paradev.com/computer |

Ottam이 cua-driver를 고른 이유는 뒤에서 하는 입력, 창을 정확히 가리키기, 요소 토큰, 내장 방식이고, 적어 둔 문제는 잦은 새 버전, 접근성 누르기의 `unverifiable`, 사용자가 앱을 바꾼 것을 드라이버가 되돌린 일(시험에서 세 번 가운데 한 번)이다.

우리가 따르는 것은 Ottam 쪽이다: 앱에 넣고, 꺼진 채 시작하고, 우리 도구 뒤에 둔다. OpenClaw의 "기본 켜짐, 묻지 않음"은 따르지 않는다.

MC-169에서 꼭 답할 것:

1. 내장 방식이면 화면 기록·손쉬운 사용 권한이 Mighty Code에 붙는다. 에이전트의 셸도 그 권한을 쓰는가(`screencapture` 등), 드라이버 소켓에 셸이 직접 붙을 수 있는가. 붙을 수 있으면 정책은 협조하는 에이전트를 위한 가드이고 경계는 샌드박스다.
2. bounded 방식의 매니페스트로 허용한 앱만 다뤄지는가. 허용 앱을 바꾸려면 드라이버를 다시 띄워야 하는가.
3. 승인 콜백을 우리 승인 카드(컴퓨터와 휴대폰)에 이을 수 있는가.
4. 원격 측정과 업데이트 확인이 꺼진 채로 도는가. AGPL 부품 없이 쓸 수 있는가.
5. 넣는 크기(Ottam은 약 23MB라고 적음)와 고지, 고정 버전을 올리는 주기. 처음 쓸 때 내려받는 방식도 견준다.

## 그래서 우리가 할 것

- 직접 만든다: dev 서버를 보고 누르는 브라우저(MC-164, MC-165). 있는 CDP 코드를 넓히므로 새 의존성과 OS 권한이 없다. 앱이 띄우는 브라우저는 포트 대신 pipe로 조종한다(MC-241).
- 앱이 강제한다: 허용 목록·앱 등급·승인·멈춤·기록과 무인 실행 규칙(MC-166), 그 위에 바깥 사이트(MC-167)와 넘겨받기(MC-168).
- 넣어서 쓴다: 화면 손은 직접 만들지 않고 cua-driver를 앱에 넣어 우리 도구와 정책 뒤에 둔다. 넣는 방식을 먼저 확인하고(MC-169) 도구로 낸다(MC-170).
- 추천만 한다: 이미 좋은 바깥 도구(MC-172).
- 확인에 쓴다: 떨어진 화면의 우리 앱(MC-171), 시뮬레이터의 휴대폰 앱(MC-173).
- 나중: 보여 주고 스킬 만들기(MC-174).

## 위험

| 위험 | 근거 | 대응 |
|---|---|---|
| 프롬프트 주입 | Anthropic 자체 시험(2025-11, 개선 뒤)의 성공률이 Opus 4.5 1.4%, Sonnet 4.5 1.9%이고 면역인 브라우저 에이전트는 없다고 적음(https://www.anthropic.com/research/prompt-injection-defenses). OpenAI는 완전히 풀리지 않을 것 같다고 적음(https://openai.com/index/hardening-atlas-against-prompt-injection/) | MC-166 |
| macOS 권한이 앱에 붙음 | 자식 프로세스의 권한은 보통 부모 앱에 붙는다(https://www.qt.io/blog/the-curious-case-of-the-responsible-process, https://bugzilla.mozilla.org/show_bug.cgi?id=1576733). 화면 기록을 앱에 주면 에이전트의 Bash도 얻을 수 있다. cua-driver도 앱이 직접 띄우면 그 앱의 권한을 물려받는다고 적는다(https://github.com/trycua/cua). 직접 확인하지 않음 | MC-169 |
| 비공개 API | 뒤에서 하는 입력은 macOS 업데이트에 깨질 수 있음(https://hermes-agent.nousresearch.com/docs/user-guide/features/computer-use) | MC-169 |
| 거짓 성공 보고 | API 문서가 동작의 실제 결과를 확인하라고 권함(https://developers.openai.com/api/docs/guides/tools-computer-use) | MC-165 |
| 공급망 | `@latest` 실행과 기본으로 켜진 원격 측정(https://github.com/ChromeDevTools/chrome-devtools-mcp) | MC-172 |
| DevTools 포트로 승인을 건너뜀 (0.7.2에서 닫음) | 전에는 우리 브라우저가 인증 없는 루프백 포트를 열었다. Chrome DevTools MCP 문서도 컴퓨터의 어떤 프로그램이든 붙어 브라우저를 조종할 수 있다고 경고함(https://github.com/ChromeDevTools/chrome-devtools-mcp/blob/main/docs/advanced-usage.md). 에이전트의 셸 명령도 그렇다 | `--remote-debugging-pipe`로 바꿈: MC-241(완료). 로그인 프로필은 샌드박스에서만: MC-167 |
| 스크린샷에 든 남의 화면과 비밀값 | 모든 창의 스크린샷이 한 폴더에 있고 그 경로를 에이전트에게 준다. 컴퓨터 유즈 문서는 민감한 자료를 두지 말라고 권함(https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool) | 폴더를 창마다 나누고 경로를 주지 않음: MC-164 |
| CLI에 든 기능이 우리 승인 밖에서 화면을 다룸 | Codex CLI 0.167.0에 `computer_use`·`browser_use` 플래그가 켜져 있고, 데스크톱 앱이 있으면 CLI에서 된다는 사용자 보고가 있음(https://github.com/openai/codex/issues/20851). 직접 확인하지 않음 | 확인: MC-163. 막을지 보일지: MC-166 |
| 무인 실행에서 화면의 글이 지시가 됨 | 화면 내용의 프롬프트 주입을 동작마다 살핀다고 적음(https://code.claude.com/docs/en/computer-use). 기본으로 켜 두고 동작마다 묻지 않는 앱도 있음(https://docs.openclaw.ai/nodes/computer-use) | 루프·봇·예약은 화면 손을 쓰지 못함: MC-166, MC-170 |
| 넣은 드라이버의 원격 측정·잦은 새 버전·AGPL 부품 | 원격 측정이 기본 켜짐(https://cua.ai/docs/cua-driver/guides/operate), 선택 부품이 AGPL(https://github.com/trycua/cua). 2026-11-01에 0.38.0이 가장 새것이었다는 글(https://www.orchestriai.com/blog/cua-driver-background-computer-use-mcp)이 있고 2026-12-03에는 0.73.0(https://github.com/trycua/cua/releases) | 끄고 고정하고 빼는 방법 확인: MC-169. 그렇게 넣기: MC-170 |
| 격리의 한계 | Windows Sandbox는 Home에 없고 한 번에 하나(https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/) | MC-171 |

## 일감 기록

MightyWork MC 프로젝트의 기록이다. 2026-12-13에 MC-162와 MC-165부터 MC-173까지 트래커의 제목·버전·단계·우선순위를 다시 확인했다. 나머지는 12월 1일과 4일 조사 당시 기록이다. 단계는 트래커 상태이며 실기 확인 여부는 아래에 따로 적었다.

| 일감 | 트래커 제목 | id | 우선순위 | 버전 | 단계 | 끝났다고 볼 조건 |
|---|---|---|---|---|---|---|
| MC-161 | 조사: 컴퓨터 유즈 — 다른 AI 앱, 스킬·MCP, 우리가 할 것 | `2e85a7c0912b4bfcaefb39d607a15593` | high | — | qa | 조사·위키·일감·저장소 문서 |
| MC-162 | 컴퓨터 유즈 (0.7.1: 공개 스킬을 구성 요소에 기본 설치): 묶음 일감 | `f5a2350b203242cabc83553a7948ef01` | high | v0.7.2 | done | 공개 스킬 설치와 안전 규칙, 창 연동 |
| MC-163 | 컴퓨터 유즈 1: CLI에 들어 있는 것이 우리 창에서 되는지 실기 확인 (Claude --chrome, Codex 컴퓨터 유즈·브라우저, agy의 MCP 도구) | `afed69182f494c15a1fbfcec85271691` | high | v0.7.x | backlog | 에이전트 × 기능 표에 결과와 버전, 우리 승인 밖의 길이 있는지 |
| MC-164 | 컴퓨터 유즈 2: 브라우저 점검의 스크린샷을 에이전트가 그림으로 보기 + 리디렉션·페이지 이동도 주소 규칙으로 막기 | `5ce642b627224fd4a5f5580c018c0a69` | high | v0.7.x | backlog | 답에 그림이 있고 범위 밖 리디렉션이 거절되고 다른 창의 스크린샷 경로가 답에 없음 |
| MC-165 | [보류] 컴퓨터 유즈 3: 브라우저 손 — 우리 dev 서버에서 열기·읽기·누르기·입력·찍기 도구 | `dd6d7ec2f4674c91b415d918e034ddf5` | high | v0.8.0 | backlog | 가짜 CDP와 실제 Chrome에서 할 일 추가 흐름 통과 |
| MC-166 | 컴퓨터 유즈 4: 안전 규칙 — 기본 설치 스킬의 안전 설정, 무인 실행에서 화면 손 거절, 권한 모드 | `9542e535ebdb40fd897c31d1f6755ffb` | high | v0.7.2 | done | 무인 실행·권한 모드 거절, 기본 안전 설정 |
| MC-167 | 컴퓨터 유즈 5: 바깥 사이트와 로그인 유지 브라우저 (허용 목록, 에이전트 전용 프로필) | `02a5eb9653bf4cd9be29118df22c768f` | medium | v0.8.0 | backlog | 허용하지 않은 이동·리디렉션·팝업이 모두 거절됨 |
| MC-168 | [보류] 컴퓨터 유즈 6: 에이전트 브라우저를 보고 넘겨받기 (프리뷰와 합치기, 휴대폰 보기) | `7c21712e0c2541419a556a92bb29b392` | medium | v0.8.0 | backlog | 맡기기 전에는 어떤 도구도 닿지 않음 |
| MC-169 | 컴퓨터 유즈 7: 공개 스킬을 가상 머신에서 써 보고 기본을 고르기 (화면 손: cua-driver·agent-desktop, 브라우저 손: agent-browser·playwright-cli) | `53233a63d8f241b78dd1ffd34f930c31` | high | v0.7.2 | done | 가상 머신에서 공개 스킬을 비교하고 기본값 선정 |
| MC-170 | 컴퓨터 유즈 8: 기본 설치한 스킬을 우리 창에서 쓰기 — 권한 안내, 창 머리 표시, 맥 다음 Windows | `8570b41b855f40b68281e0915f2797d2` | medium | v0.7.2 | done | 기본 설치 스킬의 권한 안내와 창 머리 활동 표시 |
| MC-171 | 컴퓨터 유즈 9: 떨어진 화면에서 우리 앱 확인 (가상 머신·CI에서 띄우고 찍어 증거로) | `b07c443ca7be47ce82ac0437f921917a` | high | v0.7.13 | in_progress | PR에 바뀐 화면의 앞뒤 그림이 붙음 |
| MC-172 | 컴퓨터 유즈 10: 구성 요소 → 도구에 컴퓨터 유즈 스킬과 CLI를 넣고 기본으로 설치 (cua-driver, agent-browser 등) | `8699aff480f64571bb37503972b84c11` | high | v0.7.2 | done | 고정 버전 CLI와 스킬을 구성 요소에서 설치 |
| MC-173 | 컴퓨터 유즈 11: 휴대폰 앱을 시뮬레이터에서 보고 누르며 확인 | `77ad02e0df2b4156b2c3f4eb2390e4dc` | low | v0.8.0 | backlog | 페어링 화면 그림과 시간·토큰을 위키에 기록 |
| MC-174 | 컴퓨터 유즈 12(나중): 한 번 보여 주면 스킬 초안 만들기 | `ffaf78c40fe145a69af36dfd8e0e23f5` | low | v0.9.0 | backlog | 기록한 일을 다른 입력으로 되풀이해 성공 |
| MC-240 | 조사: 컴퓨터 유즈 계획 다시 보기 (2026-12-04) — 최신 동향과 바꿀 것 | `d635a780a5554156b86aa1a84886d22f` | medium | — | qa | 다시 본 것과 정한 것이 위키·일감·저장소 문서에 있음 |
| MC-241 | 컴퓨터 유즈: 앱이 띄우는 브라우저를 인증 없는 DevTools 포트 대신 pipe로 조종 | `3a77fb83439344fd85fc8891113b4a30` | high | v0.7.x | backlog | 앱이 띄운 브라우저의 인자에 `--remote-debugging-port`가 없음 |

## 0.8 범위 재확인 (2026-12-13)

MightyWork MC 프로젝트에서 버전 필드가 v0.8.0인 일감은 여섯 개다. 위 조사 표의 네 건 외에 메신저 연결(MC-1, [사용 안내](messenger.md))과 봇 협업(MC-189, `native/tauri/src-tauri/src/bot/thread.rs`)이 있다.

- [MC-165](https://mightywork.duckdns.org/projects/d49b79c3ee714b91af381685bafcf4db/tasks/dd6d7ec2f4674c91b415d918e034ddf5)와 [MC-168](https://mightywork.duckdns.org/projects/d49b79c3ee714b91af381685bafcf4db/tasks/7c21712e0c2541419a556a92bb29b392)의 버전 필드는 0.8.0이지만 트래커 제목에 보류가 명시되어 있다. 에이전트에게 브라우저 제어권을 넘기거나 거두는 기능은 없다. MC-167은 [외부 사이트 창](live-preview.md#외부-사이트-열기-mc-167)으로 분리했다.
- [MC-242](https://mightywork.duckdns.org/projects/d49b79c3ee714b91af381685bafcf4db/tasks/4e3c24160d6144b8a8e10f5cecbf45e8)에서 자체 화면 드라이버를 보류하고 공개 스킬을 쓰기로 했다. MC-162·166·169·170·172의 버전 필드는 0.7.2다. 설치 목록은 `native/contracts/fixtures/computer-use-catalog.json`, 구성 요소 연결과 권한 확인은 `native/tauri/src-tauri/src/setup.rs`와 `platform.rs`의 `computer_use_permissions`, 무인 실행 거절은 `native/tauri/crates/mighty-run/src/computer_use.rs`의 `evaluate_match`에서 확인할 수 있다. [설치와 정책](computer-use.md#071-공개-스킬-기본-설치와-안전-정책-mc-169-mc-172-mc-166-mc-170)에 적었듯 플랫폼의 ScreenCapture·RemoteInput 구현과 격리 VM 실기 비교는 없다.
- [MC-171](https://mightywork.duckdns.org/projects/d49b79c3ee714b91af381685bafcf4db/tasks/b07c443ca7be47ce82ac0437f921917a)은 0.7.13에서 진행 중이다. main에서 합쳐진 [PR 화면 비교](visual-review.md)는 macOS와 Windows에서 변경 전후 화면을 촬영하고 비교 보고서를 제공한다.

## 위키 기록

| 페이지 | id | 상위 페이지 id | 상태 | 내용 |
|---|---|---|---|---|
| 컴퓨터 유즈 조사와 할 일 (2026-12) | `f820cff8041941269111e5978cab3a62` | `e19fcaee975c44dba757879882adf089` | review | 이 문서와 [computer-use.md](computer-use.md)에 적은 조사·현황·할 일·위험·출처, 2026-12-04에 다시 본 것과 정한 것 |

## 사용자가 정할 것

2026-12-04 초기 계획(MC-240) 중 1번의 버전과 3번의 내장 방식은 같은 날 저녁 MC-242에서 바뀌었다.

1. 첫 묶음은 MC-163 → MC-241 → MC-164이고 0.7.x에 넣는다. 손은 0.8.0에 둔다.
2. 사용자의 실제 Chrome에는 붙지 않는다.
3. 화면 손은 직접 만들지 않고 cua-driver를 앱에 넣는 방향이다. 넣을지의 확정은 MC-169의 답을 보고 한다.
4. 무인 실행(루프·봇·예약)은 화면 손을 쓰지 못한다.

남은 것

1. MC-163의 Codex 확인을 하려면 ChatGPT(Codex) 데스크톱 앱과 컴퓨터 유즈 플러그인이 있어야 한다. 이 맥에 설치할지는 MC-163을 시작할 때 묻는다. 설치하지 않으면 그 칸은 "확인 못 함"으로 남는다.
2. 우리 도구를 Claude·Codex 밖의 에이전트 창에도 붙일지. MC-163에서 `agy -p`에 MCP 도구가 붙는지 본 뒤 정한다.
3. 공개 스킬을 격리된 가상 머신에서 비교하고 선택한 기본값이 적합한지 확인한다.

## 확인하지 못한 것

- Claude in Chrome과 `-p`, 데스크톱 앱이 있는 컴퓨터의 Codex 컴퓨터 유즈와 app-server, `agy --print`의 MCP 도구: MC-163.
- ScreenCaptureKit로 창 하나를 찍을 때의 권한, macOS 27에서 드라이버가 도는지, 내장 방식에서 에이전트의 셸이 앱의 권한을 쓰는지: MC-169.
- cua-driver가 macOS 비공개 API에 기댄다는 말은 다른 회사(Hermes) 문서와 다른 글에만 있고 Cua 문서에는 없다. Lume의 라이선스와 VM 두 개 제한은 보지 못했다.
- Claude 컴퓨터 유즈의 Team·Enterprise 지원은 2026-12-01에 CLI 문서(순차 공개)와 데스크톱 문서(미지원)가 달랐다. 2026-12-04에 읽은 CLI 문서는 Pro·Max·Ultra만 적는다.
- 2026-12-04에도 어떤 도구도 돌리지 않았다. Codex 명령 문서의 끝부분, cua-driver의 문제 해결·SDK 문서, Peekaboo의 도구 전체 목록은 읽지 않았다. Cursor와 VS Code는 다시 보지 않았다.

## 0.7.1 공개 스킬 후보 비교 및 고정 핀 실측 검증 기록 (2026-12-05, MC-169·MC-172)

위 2026-12-04 결정(MC-240)은 내장 눈·손 로드맵 기록으로 그대로 두고, 0.7.1에서 추가한 공개 스킬 카탈로그(`native/contracts/fixtures/computer-use-catalog.json`)의 후보·버전·커밋 SHA·인스톨러 URL을 2026-12-05에 실제 업스트림(GitHub API, `git fetch --depth 1 --filter=blob:none`, npm 레지스트리, `cua.ai` HTTP 응답)으로 직접 대조·확인했다.

| 역할 | 후보 | 선택 | 고정 버전 (2026-12-05 확인) | 고정 커밋 SHA 및 스킬 경로 | 설치 방법 (검증 출처) | 라이선스 | macOS 권한 대상 |
|---|---|---|---|---|---|---|---|
| 화면 조작 (`screen`) | `cua-driver` (`trycua/cua`) | **기본 설치** | `0.73.1` (`cua-driver-rs-v0.73.1`) | `425ad526dd812ea49e3447dcb2b2136f379aa4d5` · `libs/cua-driver/rust/Skills/cua-driver` (`SKILL.md` 13,060 B 외 10개) | macOS `https://cua.ai/driver/install.sh` (`CUA_DRIVER_RS_VERSION`, `CUA_DRIVER_NO_CONNECT=1`, `CUA_DRIVER_NO_TEST=1`) / Windows `https://cua.ai/driver/install.ps1` (`-NoAutoStart -NoConnect -NoTest`, `%LOCALAPPDATA%\Programs\Cua\cua-driver\bin`) | MIT | `CuaDriver.app` (손쉬운 사용·화면 기록) |
| 화면 조작 (`screen`) | `agent-desktop` (`vercel-labs/agent-desktop`) | 선택 대안 (macOS 전용) | `1.4.0` (`agent-desktop@1.4.0`) | `ad94639aca14f56b36f1c13504354463aa9387c8` · `skills/agent-desktop` (`SKILL.md` 18,345 B) | `npm install -g agent-desktop@1.4.0` (`registry.npmjs.org` 확인) | Apache-2.0 | 호스트 앱 (손쉬운 사용·화면 기록) |
| 브라우저 조작 (`browser`) | `agent-browser` (`vercel-labs/agent-browser`) | **기본 설치** | `0.45.1` (`agent-browser@0.45.1`, 2026-12-15 MC-414) | `d0f06133e8e30f699c6ac7d435e4dd04c899beea` (태그 `v0.45.1`) · `skills/agent-browser` (`SKILL.md` 3,306 B) | `npm install -g agent-browser@0.45.1` (`registry.npmjs.org` 확인) | Apache-2.0 | 없음 |
| 브라우저 조작 (`browser`) | `playwright-cli` (`microsoft/playwright-cli`) | 선택 대안 | `0.1.26` (`@playwright/cli@0.1.26`, 2026-12-15 MC-414) | `9d4d8e9a9070b2cb3438e64477b2f2674f52bce0` (태그 `v0.1.26`) · `skills/playwright-cli` (`SKILL.md` 17,726 B + `references/`) | `npm install -g @playwright/cli@0.1.26` (`registry.npmjs.org` 확인) | Apache-2.0 | 없음 |

- **2026-12-05에 실제로 확인한 것**:
  - 네 저장소 모두 임시 폴더에서 `git init && git fetch --depth 1 --filter=blob:none <repo> <sha> && git checkout FETCH_HEAD -- <subpath>`를 직접 실행해 커밋 존재와 `SKILL.md` 파일 배치를 확인했다.
  - `registry.npmjs.org`에서 `agent-desktop@1.4.0`(비-스코프 패키지), `agent-browser@0.45.0`, `@playwright/cli@0.1.25`의 실존과 버전을 확인했다.
  - `https://cua.ai/driver/install.sh`와 `https://cua.ai/driver/install.ps1`의 HTTP 200 응답 및 실제 파라미터(`CUA_DRIVER_RS_VERSION`, `CUA_DRIVER_NO_CONNECT`, `CUA_DRIVER_NO_TEST`, PowerShell `-NoAutoStart`, `-NoConnect`, `-NoTest`, 설치 경로 `~/.local/bin` 및 `%LOCALAPPDATA%\Programs\Cua\cua-driver\bin`)를 스크립트 원문에서 확인했다.
  - 생성된 macOS 설치 스크립트의 문법(`bash -n`)과 카탈로그 제약(역할당 기본 설치 1개, `@latest` 금지, 허용 호스트·저장소 고정)을 자동 테스트로 고정했다.
- **아직 실행하지 않았고 격리 VM에서 확인할 것**:
  - 호스트 Mac에는 드라이버를 설치하지 않는 원칙에 따라 `cua-driver`·`agent-desktop`·Peekaboo의 실제 GUI 조작 5개 작업 비교와 macOS 27에서의 ScreenCaptureKit 권한 동작은 격리된 가상 머신 실기 시험으로 남겨 둔다.
- **보안 경계**: 앱의 명령 분류기·승인 채널·환경 변수(`CUA_DRIVER_RS_TELEMETRY_ENABLED=false`, `CUA_TELEMETRY=0`, `DO_NOT_TRACK=1`, `AGENT_BROWSER_ALLOWED_DOMAINS=localhost,127.0.0.1,[::1]` 등)·기본 거절 매니페스트(`0600`)·스킬 지침은 협조적 에이전트를 보호하는 가드이며, 호스트 셸 전체를 격리하는 보안 경계는 OS 샌드박스 또는 VM이다.

## iOS 시뮬레이터 도구 비교 예비 측정 (MC-173, 2026-12-12)

Mac에서 두 서버를 로컬 표준 입출력으로 각각 세 번 시작했다. HTTP 포트를 열지 않았고 실제 기기와 원격 기기를 호출하지 않았다. 아래 시간은 시작부터 첫 `tools/list` 응답까지다. 토큰 수는 응답의 tools 배열을 공백 없이 JSON으로 직렬화해 `o200k_base`로 센 값이다. 목록 조회와 페어링 화면까지의 실행 비용은 구분한다. 화면 실측은 다음 절에 있다.

| 고정 버전 | 시작 시간 3회(ms) | 도구 수 | 목록 토큰 수 |
|---|---|---|---|
| @mobilenext/mobile-mcp 1.0.21 | 460, 193, 150 | 35 | 7,594 |
| mobilebuildmcp 2.7.1 | 676, 533, 431 | 24 | 26,724 |

- 공통으로 `DO_NOT_TRACK=1`을 설정했다. mobile-mcp는 `MOBILEMCP_DISABLE_TELEMETRY=1`, MobileBuildMCP는 `MOBILEBUILDMCP_SENTRY_DISABLED=true`와 `SENTRY_DISABLED=true`를 설정했다.
- mobile-mcp 기본 목록에는 요소 조회, 탭과 화면 캡처, 원격 기기 할당도 포함됐다. MobileBuildMCP 기본 목록에는 시뮬레이터 빌드, 실행, 접근성 트리 조회와 화면 캡처가 있고 탭은 없었다.
- 현재는 둘 다 기본 추천에서 제외한다. 로컬 시뮬레이터로 범위를 제한할 수 있고 실제 페어링 화면에서 동작하는지 확인한 다음 결정한다. 화면 그림만으로는 연결에 성공했는지 알 수 없으므로 `simctl io screenshot`은 수동 확인 자료로만 사용한다.

## 페어링 화면 도달 실측 (MC-173, 2026-12-13)

iOS 27.2의 iPhone 17e 시뮬레이터에서 별도 오프라인 앱으로 측정했다. 모바일 앱의 `mobile/app/connect.tsx`와 `mobile/app/pair.tsx`를 React Native Web으로 렌더링했다. 연결 안내 버튼을 누른 뒤 ‘호스트 추가’와 QR 카메라 권한 안내가 함께 나타나야 촬영한다. 실제 앱의 네이티브 화면, 카메라 권한 요청, 로그인, 호스트 연결 성공은 검증 범위 밖이다.

<img src="pair-simulator.png" width="320" alt="호스트 추가와 카메라 권한 안내가 표시된 시뮬레이터 화면">

| 실행 도구 | 화면 확인 3회(ms) | 그림 저장까지 3회(ms) | 실행 요청·응답 토큰 3회 |
|---|---|---|---|
| mobile-mcp 1.0.21 | 1613, 1591, 1247 | 2154, 2150, 1655 | 64, 64, 64 |
| MobileBuildMCP 2.7.1 | 1483, 1492, 1362 | 2292, 1878, 2173 | 990, 990, 992 |

- 각 열은 같은 순서다. 부팅과 설치를 마친 상태에서 MCP 서버를 시작한 때부터 잰 누적 시간이다. 50ms 간격으로 화면 준비 신호를 확인했다. 토큰은 도구 호출 인자와 결과 JSON을 각각 `o200k_base`로 센 합계다. MobileBuildMCP는 대상 설정 호출을 포함한다. 목록 조회·이미지·모델 대화는 제외했다. 모델 과금량은 측정하지 않았다.
- 별도 접근성 조회에서 mobile-mcp는 요소 목록을 기다리다 시간 제한을 넘겼고 MobileBuildMCP는 요소 17개에서 누를 대상을 찾지 못했다. 따라서 위 비교에서 두 도구는 앱 실행만 담당했다. 버튼은 테스트 앱 내부에서 눌렀고 그림은 `simctl io screenshot`으로 저장했다. 이 결과만으로 두 도구를 기본 추천하거나 캡처를 연결 성공의 자동 판정 기준으로 추가하지 않는다.
- [재현 방법과 측정 코드](../scripts/pair-simulator/README.md) · [MightyWork 측정 초안](https://mightywork.duckdns.org/projects/d49b79c3ee714b91af381685bafcf4db/wiki/084a4d277d1345ff8ebf4ea073e627e4)

## 페어링 화면 회귀 검사 (MC-173, 2026-12-14)

`node scripts/pair-simulator/check.mjs`로 위 두 컴포넌트를 격리된 임시 iPhone에서 확인한다. 테스트 앱이 QR 화면에서 링크 입력 탭으로 이동해 입력란을 확인하고 다시 QR 화면으로 돌아온 뒤 준비 신호를 쓴다. 이 신호를 검사 결과로 쓰고 `simctl io screenshot`의 그림은 배치 검토 자료로 남긴다. 호스트 연결 성공과 실제 기기에서의 카메라 동작은 별도 확인이 필요하다.

iPhone 17e·iOS 27.2 임시 기기를 매번 새로 만들어 세 번 확인했다.

| 측정 구간 | 첫 번째 | 두 번째 | 세 번째 |
|---|---:|---:|---:|
| 앱 실행부터 준비 신호까지 | 3,839ms | 2,270ms | 3,177ms |
| 앱 실행부터 PNG 저장까지 | 5,534ms | 3,874ms | 5,272ms |
| 빌드와 부팅을 포함한 PNG 저장까지 | 43,646ms | 27,716ms | 46,375ms |

이 검사는 MCP와 모델을 호출하지 않는다. 위 표의 MCP별 호출 토큰과 시간을 비교할 때는 측정 구간을 구분한다. [준비와 재현 방법](../scripts/pair-simulator/README.md)
