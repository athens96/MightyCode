# 컴퓨터 유즈 조사 (MC-161, 2026-12-01)

다른 AI 앱에서 되는 컴퓨터 유즈, 스킬·MCP·CLI로 나온 컴퓨터 유즈, 그래서 우리가 고른 것이다. 지금 앱에 있는 것과 할 일 순서는 [computer-use.md](computer-use.md)에 있다.

조사 방법과 한계: 공식 문서와 저장소 README를 하위 에이전트가 읽어 요약했다. 별 수와 라이선스는 GitHub API로 2026-12-01에 읽었다(webapp-testing의 라이선스는 그 폴더의 LICENSE.txt, 별 수는 저장소 전체의 것이라 적지 않음). 저장소 이름은 그날 GitHub가 답한 이름이다. 긴 페이지는 뒤쪽이 잘려 요약본만 봤다. 어떤 앱이나 도구도 실제로 돌려 보지 않았다.

## 한눈에

- 다른 앱: 따로 된 프로필의 앱 안 브라우저, 로그인을 쓰는 Chrome, 데스크톱 화면의 세 층을 낸다.
- 도구: 브라우저 쪽은 쓸 만한 것이 많고, 데스크톱 쪽은 cua-driver와 Peekaboo만 시험 후보로 남겼다.
- 우리 몫: dev 서버 브라우저와 안전층은 직접 만들고, 데스크톱은 시험한 뒤 얹고, 나머지는 추천만 한다.
- 가장 큰 위험: 프롬프트 주입, 도구를 돌아가는 DevTools 포트, 앱 전체에 붙는 macOS 권한.
- 결정 대기: [사용자가 정할 것](#사용자가-정할-것) 네 가지. 할 일 순서는 [computer-use.md](computer-use.md#할-일)에 있다.

## 다른 AI 앱

| 앱 | 브라우저 | 데스크톱 화면 | 승인과 안전 | 우리 창에서 | 출처 |
|---|---|---|---|---|---|
| Claude Code CLI | Claude in Chrome(`--chrome`): Chrome·Edge, 사용자의 로그인을 공유. API 키와 Bedrock에서는 꺼짐 | macOS만, 연구 미리보기. claude.ai 로그인 필요 | 앱마다 세션 승인, 한 번에 한 세션, 브라우저는 보기만·터미널과 IDE는 누르기만, 다른 앱 숨김, Esc로 멈춤 | 컴퓨터 유즈는 안 됨(`-p` 미지원), Chrome은 확인 필요 | https://code.claude.com/docs/en/computer-use https://code.claude.com/docs/en/chrome |
| Claude 데스크톱 | 앱 안 브라우저(깨끗한 프로필)로 dev 서버를 띄우고 찍고 눌러 자동 확인 | macOS 14+·Windows | 바깥 사이트마다 승인, 거절 앱 목록. 문서는 Claude와 앱 사이에 샌드박스가 없다고 적음 | 데스크톱 앱 기능 | https://code.claude.com/docs/en/desktop https://support.claude.com/en/articles/14128542 |
| Codex·ChatGPT 데스크톱 | 앱 안 브라우저(따로 된 프로필), Chrome 확장(Chrome·Edge·Brave·Opera·Vivaldi) | macOS는 뒤에서, Windows는 앞쪽을 차지. macOS는 켜면 잠긴 화면에서도 | 앱과 사이트마다 승인. 터미널·자기 자신·관리자 인증은 못 다룸. 제출·구매·권한 변경·지우기 전에 물음 | 데스크톱 앱 기능으로만 적힘, 확인 필요 | https://learn.chatgpt.com/docs/computer-use https://learn.chatgpt.com/docs/browser https://learn.chatgpt.com/docs/chrome-extension |
| Cursor(문서는 Grok Build로 옮겨짐) | 앱 안 브라우저, 동작마다 승인이 기본 | 클라우드 에이전트마다 격리 VM. 자체 호스트는 `--computer-use` | 영상·스크린샷·로그를 PR에 붙임, 화면 넘겨받기. 허용 목록은 최선의 노력 | 해당 없음 | https://cursor.com/blog/agent-computer-use https://docs.grok.com/build/agents-window/cloud-agent/capabilities |
| Antigravity | 앱 안 브라우저(계정별 프로필). CLI·IDE의 `/browser`는 Chrome DevTools MCP로 Chrome 144+에 붙음 | 문서에 없음 | 도메인마다 승인, 로그인·결제 페이지 막음, 올리기는 늘 확인, 녹화 남김 | 비대화형 `/browser`는 확인 필요 | https://antigravity.google/docs/browser |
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
| [cua-driver](https://github.com/trycua/cua) | MCP·CLI·스킬 | MIT | 33,463 | macOS 14+·Windows·Linux. 접근성 트리와 그림, 실제 커서를 움직이지 않고 뒤에서 | macOS 비공개 API에 기대고 원격 측정이 기본 켜짐(둘 다 Hermes 문서). 선택 부품은 AGPL, 앱 일부는 FSL | 시험 후보(MC-169) |
| [Peekaboo](https://github.com/openclaw/Peekaboo) | MCP·CLI | MIT | 5,559 | macOS 15+. 요소 번호, 뒤에서 입력, 앞쪽은 따로 허용 | 화면 기록·손쉬운 사용·입력 권한 | 시험 후보(MC-169) |
| [Windows-MCP](https://github.com/CursorTouch/Windows-MCP) | MCP | MIT | 12,357 | Windows 10/11. UI Automation 트리 | 실제 커서를 움직임, 원격 측정 기본 켜짐, 답이 없으면 조작을 시작함 | 버전 고정·원격 측정 끔, 경고와 함께 따로(MC-172) |
| [open-computer-use](https://github.com/iFurySt/open-computer-use) | MCP·CLI·스킬 | MIT | 3,124 | macOS·Windows·Linux, 요소 번호 | 잠긴 Mac을 잠깐 푸는 기능 | 넣지 않음 |
| [native-devtools-mcp](https://github.com/vectora-foundry/native-devtools-mcp) | MCP | MIT | 142 | macOS·Windows·Android, 접근성 동작과 OCR | 작은 프로젝트 | 넣지 않음 |
| [winappCli](https://github.com/microsoft/winappCli) | CLI | MIT | 1,404 | Microsoft의 UI Automation 명령(트리·누르기·찍기) | 공개 미리보기 | Windows 차례에 다시 봄 |

OpenClaw는 Peekaboo(대안 cua)를, Hermes Agent는 cua-driver를 얹어 쓴다(https://docs.openclaw.ai/plan/computer-use, https://hermes-agent.nousresearch.com/docs/user-guide/features/computer-use).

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

## 그래서 우리가 할 것

- 직접 만든다: dev 서버를 보고 누르는 브라우저(MC-164, MC-165). 있는 CDP 코드를 넓히므로 새 의존성과 OS 권한이 없다.
- 앱이 강제한다: 허용 목록·승인·멈춤·기록(MC-166), 그 위에 바깥 사이트(MC-167)와 넘겨받기(MC-168).
- 시험한 뒤 얹는다: 데스크톱 드라이버(MC-169)와 화면 손(MC-170).
- 추천만 한다: 이미 좋은 바깥 도구(MC-172).
- 확인에 쓴다: 떨어진 화면의 우리 앱(MC-171), 시뮬레이터의 휴대폰 앱(MC-173).
- 나중: 보여 주고 스킬 만들기(MC-174).

## 위험

| 위험 | 근거 | 대응 |
|---|---|---|
| 프롬프트 주입 | Anthropic 자체 시험(2025-11, 개선 뒤)의 성공률이 Opus 4.5 1.4%, Sonnet 4.5 1.9%이고 면역인 브라우저 에이전트는 없다고 적음(https://www.anthropic.com/research/prompt-injection-defenses). OpenAI는 완전히 풀리지 않을 것 같다고 적음(https://openai.com/index/hardening-atlas-against-prompt-injection/) | MC-166 |
| macOS 권한이 앱에 붙음 | 자식 프로세스의 권한은 보통 부모 앱에 붙는다(https://www.qt.io/blog/the-curious-case-of-the-responsible-process, https://bugzilla.mozilla.org/show_bug.cgi?id=1576733). 화면 기록을 앱에 주면 에이전트의 Bash도 얻을 수 있다. 직접 확인하지 않음 | MC-169 |
| 비공개 API | 뒤에서 하는 입력은 macOS 업데이트에 깨질 수 있음(https://hermes-agent.nousresearch.com/docs/user-guide/features/computer-use) | MC-169 |
| 거짓 성공 보고 | API 문서가 동작의 실제 결과를 확인하라고 권함(https://developers.openai.com/api/docs/guides/tools-computer-use) | MC-165 |
| 공급망 | `@latest` 실행과 기본으로 켜진 원격 측정(https://github.com/ChromeDevTools/chrome-devtools-mcp) | MC-172 |
| DevTools 포트로 승인을 건너뜀 | 우리 브라우저는 인증 없는 루프백 포트를 연다. Chrome DevTools MCP 문서도 컴퓨터의 어떤 프로그램이든 붙어 브라우저를 조종할 수 있다고 경고함(https://github.com/ChromeDevTools/chrome-devtools-mcp/blob/main/docs/advanced-usage.md). 에이전트의 셸 명령도 그렇다 | `--remote-debugging-pipe`로 바꿈: MC-166. 로그인 프로필은 샌드박스에서만: MC-167 |
| 스크린샷에 든 남의 화면과 비밀값 | 모든 창의 스크린샷이 한 폴더에 있고 그 경로를 에이전트에게 준다. 컴퓨터 유즈 문서는 민감한 자료를 두지 말라고 권함(https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool) | 폴더를 창마다 나누고 경로를 주지 않음: MC-164 |
| 격리의 한계 | Windows Sandbox는 Home에 없고 한 번에 하나(https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/) | MC-171 |

## 일감 기록

MightyWork MC 프로젝트에 만들었고 2026-12-01에 다시 조회해 적었다. id는 트래커의 일감 id다. 단계는 조회한 때의 것이라 지금은 다를 수 있다.

| 일감 | 트래커 제목 | id | 우선순위 | 버전 | 단계 | 끝났다고 볼 조건 |
|---|---|---|---|---|---|---|
| MC-161 | 조사: 컴퓨터 유즈 — 다른 AI 앱, 스킬·MCP, 우리가 할 것 | `2e85a7c0912b4bfcaefb39d607a15593` | high | — | qa | 조사·위키·일감·저장소 문서 |
| MC-162 | 컴퓨터 유즈 (0.8.0 눈과 손): 묶음 일감 | `f5a2350b203242cabc83553a7948ef01` | high | v0.8.0 | backlog | 아래 일감 |
| MC-163 | 컴퓨터 유즈 1: CLI에 들어 있는 것이 우리 창에서 되는지 실기 확인 (Claude --chrome, Codex 플러그인, agy /browser) | `afed69182f494c15a1fbfcec85271691` | high | v0.8.0 | backlog | 에이전트 × 기능 표에 결과와 버전 |
| MC-164 | 컴퓨터 유즈 2: 브라우저 점검의 스크린샷을 에이전트가 그림으로 보기 + 리디렉션·페이지 이동도 주소 규칙으로 막기 | `5ce642b627224fd4a5f5580c018c0a69` | high | v0.8.0 | backlog | 답에 그림이 있고 범위 밖 리디렉션이 거절됨 |
| MC-165 | 컴퓨터 유즈 3: 브라우저 손 — 우리 dev 서버에서 열기·읽기·누르기·입력·찍기 도구 | `dd6d7ec2f4674c91b415d918e034ddf5` | high | v0.8.0 | backlog | 가짜 CDP와 실제 Chrome에서 할 일 추가 흐름 통과 |
| MC-166 | 컴퓨터 유즈 4: 공통 안전층 — 앱·사이트 허용 목록, 승인 카드, 멈춤, 기록 | `9542e535ebdb40fd897c31d1f6755ffb` | high | v0.8.0 | backlog | 순수한 정책 판정과 표 테스트, 못 읽으면 모두 거절 |
| MC-167 | 컴퓨터 유즈 5: 바깥 사이트와 로그인 유지 브라우저 (허용 목록, 에이전트 전용 프로필) | `02a5eb9653bf4cd9be29118df22c768f` | medium | v0.8.0 | backlog | 허용하지 않은 이동·리디렉션·팝업이 모두 거절됨 |
| MC-168 | 컴퓨터 유즈 6: 에이전트 브라우저를 보고 넘겨받기 (프리뷰와 합치기, 휴대폰 보기) | `7c21712e0c2541419a556a92bb29b392` | medium | v0.8.0 | backlog | 맡기기 전에는 어떤 도구도 닿지 않음 |
| MC-169 | 컴퓨터 유즈 7: 화면 손 드라이버 고르기 — cua-driver·Peekaboo·직접 구현 비교 시험 (가상 머신에서) | `53233a63d8f241b78dd1ffd34f930c31` | medium | v0.8.0 | backlog | 같은 작업 5개의 비교표와 추천 하나 |
| MC-170 | 컴퓨터 유즈 8: 화면 손 도구 — 허용한 앱만 보고 다루기 (맥 먼저, 기본 꺼짐) | `8570b41b855f40b68281e0915f2797d2` | medium | v0.8.0 | backlog | 정책 없이는 어떤 동작도 나가지 않음 |
| MC-171 | 컴퓨터 유즈 9: 떨어진 화면에서 우리 앱 확인 (가상 머신·CI에서 띄우고 찍어 증거로) | `b07c443ca7be47ce82ac0437f921917a` | medium | v0.8.0 | backlog | PR에 바뀐 화면의 앞뒤 그림이 붙음 |
| MC-172 | 컴퓨터 유즈 10: 도구 모음에 검증한 컴퓨터 유즈 도구 추천 (Playwright CLI, Chrome DevTools MCP, agent-browser, mobile-mcp 등) | `8699aff480f64571bb37503972b84c11` | medium | v0.8.0 | backlog | 설치 인자에 `@latest`와 켜진 원격 측정이 없음 |
| MC-173 | 컴퓨터 유즈 11: 휴대폰 앱을 시뮬레이터에서 보고 누르며 확인 | `77ad02e0df2b4156b2c3f4eb2390e4dc` | low | v0.8.0 | backlog | 페어링 화면 그림과 시간·토큰 |
| MC-174 | 컴퓨터 유즈 12(나중): 한 번 보여 주면 스킬 초안 만들기 | `ffaf78c40fe145a69af36dfd8e0e23f5` | low | v0.9.0 | backlog | 기록한 일을 다른 입력으로 되풀이해 성공 |

## 위키 기록

| 페이지 | id | 상위 페이지 id | 상태 | 내용 |
|---|---|---|---|---|
| 컴퓨터 유즈 조사와 할 일 (2026-12) | `f820cff8041941269111e5978cab3a62` | `e19fcaee975c44dba757879882adf089` | review | 이 문서와 [computer-use.md](computer-use.md)에 적은 조사·현황·할 일·위험·출처, 사용자가 정할 네 가지 |

## 사용자가 정할 것

1. 첫 묶음(MC-163 → MC-164 → MC-166 → MC-165 → MC-172)으로 시작할지, 버전을 0.8.0으로 둘지.
2. 사용자의 실제 Chrome에 붙는 길을 만들지. 만들지 않기를 권한다.
3. 데스크톱을 다루는 손을 넣을지. MC-169 결과를 보고 정하기를 권한다.
4. 우리 도구를 Claude·Codex 밖의 에이전트 창에도 붙일지.

## 확인하지 못한 것

- Claude in Chrome과 `-p`, Codex 플러그인과 app-server, `agy --print`와 `/browser`: MC-163.
- ScreenCaptureKit로 창 하나를 찍을 때의 권한, macOS 27에서 드라이버가 도는지: MC-169.
- cua-driver의 원격 측정은 다른 회사(Hermes) 문서로만 봤다. Lume의 라이선스와 VM 두 개 제한은 보지 못했다.
- Claude 컴퓨터 유즈의 Team·Enterprise 지원은 CLI 문서(순차 공개)와 데스크톱 문서(미지원)가 다르다.
