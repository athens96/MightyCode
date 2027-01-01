---
title: 승인·질문·로그인 복구
order: 5
section: approvals
---
에이전트가 일하다가 사용자의 판단이 필요하면 실행 창에 카드가 뜹니다. 카드에 답하면 작업이 이어집니다. 작업 현황과 Mighty Pet, 휴대폰에서도 같은 요청을 볼 수 있습니다.

{{ui:review.open}}의 **{{ui:review.inbox}}** 또는 작업 현황에서 창을 선택하세요. 창마다 맨 앞 요청의 대상과 영향을 확인하고 해당 카드에서 답합니다. 요청을 받은 시각을 표시합니다. 받은 시각을 알 수 없으면 이 목록에서 처음 확인한 시각을 표시합니다. **{{ui:review.hold}}**를 누르면 답을 보내지 않고 목록으로 돌아갑니다. 보류 표시는 이 화면을 닫을 때까지 남고 요청은 계속 대기합니다. 폴더 설정은 해당 창에서, 봇 실행은 알림에서 확인합니다.

## 권한 승인 {#permission}
에이전트가 권한 밖의 일(명령 실행, 파일 수정 등)을 하려 하면 승인 카드가 뜹니다.

![[permission-card]]

1. 카드에서 무엇을 하려는지 읽습니다. 명령이나 파일 경로가 상자에 보이고, 정확한 입력은 원본 JSON에서 봅니다.
2. {{ui:permission.allowOnce}} 또는 {{ui:permission.deny}}를 누릅니다.

승인은 이 요청 한 번에만 적용됩니다. 앞으로도 계속 허용하는 규칙은 만들지 않습니다.

> [!note]
> 승인 카드는 Claude 창({{ui:permission.label.claude.default}} 등)과 Codex의 {{ui:permission.label.onRequest}} 권한, {{ui:permission.label.fullAccess}}을 뺀 opencode 창의 모든 권한에서 뜹니다. Hermes 창에서는 파일 수정과 위험한 명령에 뜹니다. 다른 권한에서는 CLI 설정에 따라 허용되거나 막힙니다. Antigravity는 일하는 방식이 달라 [따로 묻습니다](#antigravity-permission).

## 폴더가 실행하려는 것 확인 {#folder-config}
Claude Code는 폴더에 든 훅(`.claude/settings.json`), MCP 서버(`.mcp.json`), 도우미 명령, 환경 변수를 묻지 않고 실행하거나 적용합니다. Codex, OpenCode, Antigravity도 폴더의 MCP 서버나 플러그인을 묻지 않고 실행할 수 있습니다. 남이 만든 저장소에 그런 설정이 있으면, 데스크톱에서 네 에이전트 중 하나에게 첫 요청을 보낼 때 입력창 위에 {{ui:repoConfig.title}} 카드가 뜨고 실행이 기다립니다. 그런 설정이 없는 폴더에서는 카드가 뜨지 않습니다. 카드에는 에이전트 이름이 보이고, SSH 워크스페이스이면 원격 컴퓨터 이름도 보입니다.

1. 파일마다 무엇이 실행되는지 읽습니다. 환경 변수와 헤더는 이름만 보이고 값은 가립니다. 글자를 숨기거나 방향을 바꾸는 문자는 `\u{202E}`처럼 번호로 보입니다.
2. 단추를 고릅니다.
   - {{ui:repoConfig.allow}}: 이 내용을 이 워크스페이스에서 허용하고 실행합니다. 다음부터 묻지 않습니다. 같은 워크스페이스의 worktree 창에도 적용됩니다. 허용은 에이전트마다, 컴퓨터마다 따로입니다.
   - {{ui:repoConfig.leaveOut}}: 폴더의 설정을 빼고 실행합니다. 그 창에서는 앱을 다시 열 때까지 같은 내용을 묻지 않습니다. 나중에 허용하려면 그 에이전트의 새 창에서 요청을 보내세요.
   - {{ui:repoConfig.doNotRun}}: Antigravity에서 {{ui:repoConfig.leaveOut}} 대신 나옵니다. 이번 요청만 실행하지 않고 끝냅니다. 다음 요청을 보내면 다시 묻습니다.

허용한 뒤에 내용이 바뀌면 {{ui:repoConfig.titleChanged}} 카드로 다시 묻습니다. 훅이나 플러그인이 부르는 스크립트 파일의 내용이 바뀐 것은 알아채지 못합니다. 스킬·명령·에이전트 파일의 머리말을 앱이 확실히 해석하지 못하면, 훅이 있을 수 있는 것으로 보고 묻습니다.

봇, 루프, 예약, 트리거, 하위 창, 휴대폰과 웹에서 보낸 요청은 기다리지 않습니다. 허용하지 않은 설정을 빼고 실행하고, 대화에 그 사실을 한 줄로 남깁니다. Antigravity는 빼고 실행할 수 없어 시작하지 않고, 이유를 대화와 봇의 보고에 남깁니다. 루프는 이유를 보여 주며 멈춥니다. 데스크톱의 그 워크스페이스에서 Antigravity 창으로 요청을 보내 카드에서 허용한 뒤 다시 실행하거나 루프를 계속하세요.

Claude에서 빼고 실행하면 저장소의 스킬, 명령, 에이전트와 `CLAUDE.local.md`, 상위 폴더의 `CLAUDE.md`도 쓰지 않습니다. 이 폴더의 `CLAUDE.md`와 거부·확인 권한 규칙, 내 전역 설정, 앱이 넣는 도구는 그대로 씁니다. Codex와 OpenCode에서는 폴더의 다른 설정도 함께 빠지고, `AGENTS.md`와 내 전역 설정은 그대로 씁니다.

### 에이전트마다 확인하는 것 {#folder-config-agents}
| 에이전트 | 확인하는 내용 | SSH 워크스페이스 |
| --- | --- | --- |
| Claude Code | 훅, MCP 서버, 도우미 명령, 환경 변수, 플러그인, 스킬·명령·에이전트 파일(`.claude/agents`)의 훅, 에이전트 파일에 직접 적은 MCP 서버 | 확인합니다 |
| Codex | `.codex` 폴더의 MCP 서버, 훅, 명령 규칙과 함께 적용되는 설정. 훅은 Codex에서 따로 검토(`/hooks`)해야 실행됩니다 | 확인합니다 |
| OpenCode | `opencode.json`과 `.opencode` 폴더의 MCP 서버, 플러그인, 모델 제공자, 도우미 명령. 상위 폴더의 것도 포함합니다 | 실행할 수 없습니다 |
| pi, Hermes | 앱이 묻지 않습니다. 직접 허용하기 전에는 스스로 폴더의 설정을 쓰지 않습니다 | 앱이 묻지 않습니다 |
| Antigravity | `.agents` 폴더(`.agent`, `_agents`, `_agent`도 같음)의 훅, MCP 서버, 플러그인과 스킬·에이전트에 든 같은 설정. 저장소 맨 위까지 상위 폴더의 것도 포함합니다 | 확인합니다 |

SSH 워크스페이스에서는 실행하기 직전에 원격 컴퓨터의 폴더를 읽습니다. 연결이 끊기거나 너무 오래 걸려 읽지 못하면, 전에 허용했더라도 폴더의 설정을 빼고 실행하고 대화에 그 사실을 남깁니다. Antigravity는 이때 시작하지 않습니다.

> [!warning]
> Antigravity는 폴더의 `.agents`에 든 훅, MCP 서버, 플러그인을 빼고 실행하는 방법을 제공하지 않습니다. 그래서 허용하기 전에는 앱이 Antigravity를 시작하지 않습니다. 믿을 수 없는 저장소에서는 허용하지 말고 다른 에이전트를 쓰세요.

> [!note]
> 이 기능이 생기기 전에 에이전트를 실행한 적이 있는 워크스페이스는, 새 버전을 처음 열 때 있던 내용을 허용한 것으로 봅니다. SSH 워크스페이스는 새 버전을 연 뒤 30일 안에 처음 실행할 때 있던 내용을 허용한 것으로 봅니다. Codex는 Codex 설정에서 이미 신뢰한 폴더만 그렇게 봅니다. Antigravity는 Antigravity를 확인하는 버전을 처음 열 때를 기준으로 합니다. 터미널에서 직접 실행한 에이전트에는 적용되지 않습니다.

## Antigravity의 권한 카드 {#antigravity-permission}
Antigravity는 일하는 도중에 앱에 물어볼 수 없습니다. 물어봐야 하는 작업(명령 실행, 파일 쓰기 등)을 만나면 그 작업만 건너뛰고 턴을 끝낸 뒤, 거절한 작업을 모두 모아 카드로 묻습니다. 권한이 {{ui:permission.label.default}}일 때도 뜹니다. 휴대폰에도 같은 카드가 뜹니다.

카드에는 거절된 작업이 하나도 빠짐없이 나옵니다. 작업마다 종류({{ui:antigravity.permission.kind.command}}, {{ui:antigravity.permission.kind.url}}, {{ui:antigravity.permission.kind.file}} 등), 명령·주소·경로, 허용에 쓸 규칙이 보입니다.

1. 무엇을 거절했는지 읽습니다.
2. 단추를 고릅니다.
   - {{ui:permission.allowOnce}}: 거절된 작업만 허용하는 규칙을 Antigravity에 잠깐 더해 같은 대화를 이어 갑니다. 이어지는 실행이 끝나면(끝나든, 실패하든, 중지하든, 앱을 닫든) 앱이 더한 규칙만 지웁니다.
   - {{ui:antigravity.permission.allowAlways}}: 같은 규칙을 Antigravity 설정(`~/.gemini/antigravity-cli/settings.json`의 `permissions.allow`)에 그대로 남깁니다. 다음에는 묻지 않고 실행합니다. Windows에서는 `%USERPROFILE%\.gemini\antigravity-cli\settings.json`입니다.
   - {{ui:antigravity.permission.deny}}: 카드를 닫고 아무것도 이어서 실행하지 않습니다.

허용하면 같은 대화에서 이어서 진행합니다. 창이 다른 일로 바쁘면 이어 가는 실행은 대기열에 들어갑니다.

규칙은 앞부분이 맞으면 허용합니다. 명령 규칙은 **그 글자로 시작하는 모든 명령**을 허용하고(`command(git status)`는 `git status --short`도 허용합니다), 폴더를 가리키는 파일 규칙은 그 안의 모든 파일을 허용합니다. {{ui:permission.allowOnce}}의 규칙도 Antigravity의 전체 설정에 들어가므로, 규칙이 있는 동안에는 이 컴퓨터의 **모든 Antigravity 실행**(다른 창과 워크스페이스, 터미널의 `agy`)에 적용됩니다. 항상 허용한 명령 규칙은 그 뒤에 붙는 어떤 인수든 허용하므로, 인수로 다른 일을 시킬 수 있는 명령(`find … -exec`, `curl … -o` 등)은 되도록 {{ui:permission.allowOnce}}을 고르세요.

명령을 잇거나(`;`, `&&`, `||`), 파이프(`|`)·리디렉션(`>`, `<`)·명령 치환(백틱, `$(`)·백그라운드(`&`)를 쓰거나, 데이터를 지우거나 권한을 올리는 명령(`rm`, `sudo`, `git push --force`, `git reset --hard`, `git clean`, `kill` 등)은 {{ui:permission.allowOnce}}만 할 수 있습니다. 카드의 {{ui:antigravity.permission.allowAlways}}이 꺼지고 그 이유가 나옵니다. 휴대폰에서는 그 단추가 보이지 않습니다.

영문자·숫자·띄어쓰기와 `._/:=@+,-` 밖의 문자(따옴표, `$`, `~`, `%`, `\` 등)가 든 명령도 {{ui:permission.allowOnce}}만 할 수 있습니다. 항상 허용한 규칙은 같은 글자로 시작하는 모든 명령을 허용하기 때문입니다. 보이지 않거나 글자 방향을 바꾸는 문자, 보통 띄어쓰기가 아닌 공백이 든 명령에는 규칙을 만들지 않습니다. 파일 규칙은 이 컴퓨터 자체 디스크의 평범한 경로(Windows에서는 고정 드라이브의 `C:\…` 같은 드라이브 경로)에만 만들고, `\\server\share` 같은 네트워크 경로에는 만들지 않으며 앱이 그 경로를 찾아보지도 않습니다. 주소 규칙은 호스트가 평범할 때(`@`, `\`, `%`, 공백, ASCII가 아닌 글자가 없을 때)만 만들고, 카드는 브라우저가 읽는 대로 호스트를 보여 줍니다.

`*`나 괄호가 든 명령, 디스크 전체(`/`)나 홈(`~`)을 가리키는 규칙은 만들지 않습니다. Antigravity 자신의 설정 폴더(`~/.gemini`)나 앱 데이터 폴더 안, 또는 그 위의 폴더(홈 폴더 등)에 쓰거나 읽는 파일 규칙도 만들지 않습니다. 거기에 규칙을 두면 Antigravity가 자기 권한을 고칠 수 있기 때문입니다. `.gemini`를 언급하는 명령, 그리고 셸·인터프리터만 실행하거나 코드를 바로 넘기는 명령(`bash`, `python3 -c …`, `node -e …`, `cmd /c …`)과 다른 명령을 실행하는 래퍼(`npx`, `xargs`, `timeout`, `env` 등)도 {{ui:permission.allowOnce}}만 할 수 있습니다. `command(bash)`는 `bash -c`로 시작하는 무엇이든 허용하기 때문입니다. 카드에는 그 이유가 따로 보입니다. 그런 작업은 규칙으로 허용할 수 없는 작업으로 보입니다.

Claude와 다른 점이 있습니다. Claude는 실행 전에 멈추고 답을 기다리지만, Antigravity는 그 턴을 끝낸 뒤에 묻고 허용하면 이어서 진행합니다. 그래서 카드가 보일 때는 나머지 작업이 이미 끝나 있을 수 있습니다.

> [!note]
> 규칙으로 허용할 수 없는 작업이 있으면 카드에 그 작업이 보이고, 권한 모드를 바꾸라는 안내가 나옵니다. 그 작업만 있는 카드에는 {{ui:antigravity.permission.deny}}만 있습니다. Antigravity 설정 파일을 읽을 수 없거나 JSON이 아니면 앱은 파일을 고치지 않고 카드에 이유를 보여 줍니다. 앱은 `permissions.allow`의 규칙만 더하고 지우며 다른 설정은 그대로 둡니다. 잠깐 더한 규칙을 지우지 못하면 잠시 뒤 다시 지우고, 앱을 다시 열 때도 지웁니다.

[원격 워크스페이스](remote.md)의 Antigravity 창은 그 창을 실행하는 컴퓨터의 설정을 고칩니다. 카드 하나의 허용은 한 번만 쓸 수 있고, {{ui:antigravity.permission.allowAlways}}은 그 컴퓨터에서 {{ui:settings.remote.allowFullAccess}}이 켜져 있을 때만 받습니다.

## 질문에 답하기 {#questions}
Claude, pi, opencode, Hermes가 선택지를 주고 물으면 {{ui:phone.questionnaire.title}} 카드가 뜹니다. 보기 없이 답을 써 달라는 질문에는 입력 칸만 나옵니다.

![[question-card]]

일부 Codex 후속 질문에서는 번호를 눌러 순서에 관계없이 답할 수 있습니다. 일부만 전송하면 선택한 답변만 전달되고 카드가 닫힙니다. 필수 양식은 전부 답해야 합니다. ★는 추천 표시이며 자동 선택되지 않습니다.


1. 질문을 읽고 답을 고릅니다. 여러 개를 고를 수 있는 질문도 있습니다.
2. 알맞은 답이 없으면 {{ui:phone.questionnaire.custom}}에 직접 씁니다.
3. 질문이 여럿이면 {{ui:phone.questionnaire.next}} 단추로 넘어갑니다.
4. 모두 답한 뒤 {{ui:phone.questionnaire.submit}}를 누릅니다. 고르기만 해서는 보내지지 않습니다.

## 터미널이 입력을 기다릴 때 {#terminal-prompt}

에이전트가 터미널에서 실행한 명령(또는 답의 셸 블록에서 {{ui:run.shellBlock.run}}을 누른 명령)이 입력을 기다리면, 그 에이전트 창의 입력창 위에 **{{ui:terminalPrompt.title}}** 카드가 뜹니다. 터미널 창으로 가지 않고 카드에서 답하면, 그 답이 터미널에 그대로 입력됩니다. 휴대폰의 같은 창에도 같은 카드가 뜹니다.

- **예/아니오 질문**(`(Y/n)` 같은 것): {{ui:terminalPrompt.yes}} 또는 {{ui:terminalPrompt.no}}를 누릅니다. Enter만 눌렀을 때의 답에는 ({{ui:terminalPrompt.default}})이 붙습니다.
- **비밀번호**: 가려지는 칸에 입력하고 {{ui:terminalPrompt.send}}를 누릅니다. 입력한 내용은 화면과 대화 기록 어디에도 남지 않습니다.
- **글 입력**: 칸에 입력하고 {{ui:terminalPrompt.send}}를 누르거나, 기본값을 받아들이려면 {{ui:terminalPrompt.enterOnly}}를 누릅니다.
- **목록에서 고르기**: {{ui:terminalPrompt.up}}·{{ui:terminalPrompt.down}}로 옮기고 {{ui:terminalPrompt.select}}을 누릅니다.

카드는 명령의 출력이 잠시 멈춘 뒤에 뜨고, 답하거나 명령이 다시 출력하거나 끝나면 사라집니다. 에이전트가 대신 답하는 일은 없습니다. 터미널 창에서 직접 입력해도 됩니다({{ui:terminalPrompt.showTerminal}}).

## 로그인이 끊겼을 때 {#login-recovery}
CLI 로그인이 만료되어 요청이 실패하면 입력창 위에 로그인 복구 카드가 뜹니다.
1. {{ui:loginRecovery.loginButton}}을 누릅니다.
2. 브라우저가 열리면 로그인을 승인합니다. 브라우저에 코드가 보이면 카드에 붙여 넣고 {{ui:loginRecovery.codeSubmit}}을 누릅니다.
3. 로그인이 끝나면 실패한 요청을 저절로 다시 보냅니다.

이미 다른 곳에서 로그인했다면 {{ui:loginRecovery.resendButton}}를 누르세요. 브라우저 로그인이 어려우면 {{ui:loginRecovery.terminalButton}}을 씁니다.

{{platform:mac}} Antigravity, pi, opencode, Hermes는 터미널에서 로그인합니다. 실패한 창 옆에 로그인 터미널이 열리고, Antigravity(agy)는 열리는 브라우저에서 Google 계정으로 로그인합니다. pi는 터미널에서 `/login`을 입력해 구독을 고르거나 API 키를 입력합니다. opencode는 `opencode auth login`이 실행되어 제공자를 고른 뒤 로그인하거나 API 키를 입력합니다. Hermes는 `hermes model`이 실행되어 모델 제공자를 고르고 로그인한 뒤 기본 모델을 고릅니다. 로그인이 확인되면 실패한 요청을 저절로 다시 보냅니다. 이 터미널은 로그인 뒤에도 열려 있습니다.

{{platform:windows}} Windows에서도 Antigravity, pi, opencode, Hermes는 터미널에서 로그인합니다. 로그인 터미널이 따로 창으로(Windows Terminal이 있으면 새 탭으로) 실패한 창의 폴더에서 열리고, 터미널에서 하는 일은 Mac과 같습니다. Antigravity(agy)는 열리는 브라우저에서 Google 계정으로 로그인합니다. pi는 `/login`을 입력해 구독을 고르거나 API 키를 입력합니다. opencode는 `opencode auth login`이, Hermes는 `hermes model`이 실행됩니다. 로그인이 확인되면 실패한 요청을 저절로 다시 보냅니다. 앱은 이 터미널을 닫지 않습니다.

> [!tip]
> {{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.autoLoginToggle}}을 켜 두면 로그인이 끊긴 순간 바로 다시 로그인을 시작합니다.

## 백그라운드 작업 {#background}
Claude는 오래 걸리는 명령이나 하위 에이전트를 백그라운드에서 돌리기도 합니다. 이때는 Claude의 답이 끝나도 일이 남아 있습니다.
- 백그라운드 작업은 다이어그램 위 진행 상황 패널의 {{ui:graph.progress.background}} 묶음에 보입니다(요청을 시작할 때부터). 묶음 제목 옆의 "1/3"은 아직 도는 작업 수와 이번 요청이 띄운 전체 작업 수입니다. 행마다 상태 표시, 종류(명령 또는 하위 에이전트), 명령이나 프롬프트의 첫 줄, 걸린 시간이 나오고, 행에 마우스를 올리면 전체 내용이 보입니다.
- 작업이 끝나면 Claude에게 알림이 가고, Claude가 그 결과를 받아 이어서 답합니다. 끝난 작업은 끝난 표시로 바뀌어 다음 요청을 보낼 때까지 묶음에 남습니다.
- 도는 동안 백그라운드 작업은 마이티 보기의 요청 안에 그려지지 않고 진행 상황 패널에만 있습니다. 휴대폰은 마이티 보기 위에 {{ui:plan.background.title}} 줄을 접어 두고 끝난 수와 도는 수를 "끝남 1개 · 작업 중 2개"처럼 보이며, 펼치면 도는 작업의 행이 보입니다.
- 작업이 끝나 알림이 가면 요청에는 아무것도 붙지 않고, Claude의 답 하나마다 새 다이어그램이 생깁니다. 제목은 끝난 일의 이름을 따서 "{{ui:graph.background.noticeRun}} · 코드 검토 에이전트"처럼 붙고, 여러 개가 함께 끝나면 "… 외 N개"로 줄여 보입니다. 끝난 작업의 {{ui:graph.block.task}} 블록(명령, 끝난 상태, 요약)과 Claude의 답이 그 안에 보입니다. 이 다이어그램은 요청이 아니라서 요청 번호를 세지 않습니다. 흐름에서는 맨 아래 새 카드로, {{ui:graph.view.timeline}}에서는 새 행으로 붙습니다. 이름이 없는 알림은 Claude가 답하지 않는 한 다이어그램을 만들지 않습니다. 모든 알림에 답할 때까지 원래 요청의 결과 카드는 {{ui:graph.block.awaitingNotice}} 블록으로 남습니다([결과 카드](agent-pane.md)).
- 백그라운드로 시작한 하위 에이전트도 같습니다. 끝나면 마이티 보기의 블록이 {{ui:graph.state.completed}}, {{ui:graph.state.error}}, {{ui:graph.state.stopped}} 상태로 바뀌고(앱이 다시 시작되어 끝까지 못 본 경우도 {{ui:graph.state.stopped}}), 에이전트가 낸 최종 보고가 블록의 결과가 됩니다. 에이전트가 도는 중에 보낸 메시지는 블록의 기록에 더해지고 블록을 끝내지 않으며, 그 메시지에 Claude가 한 답은 따로 {{ui:graph.background.messageRun}} 다이어그램에 보입니다. 같은 에이전트가 잇달아 보낸 메시지와 그 답은 같은 다이어그램에 이어 붙습니다. 끝난 알림에 Claude가 한 답은 {{ui:graph.background.noticeRun}} 다이어그램에 보입니다.
- 이때 보낸 요청은 기본으로 대기열에 들어가 백그라운드 작업이 끝난 뒤 시작합니다. 지금 시작하려면 중지 단추를 누릅니다. 대기열은 그대로 남고 첫 요청이 이어서 시작합니다. [마이티 오케스트레이션](delegation.md#worktree)이 켜진 git 저장소의 창에서는 {{kbd:⌘Enter}}(Windows는 {{kbd:Ctrl+Enter}})로 새 worktree에서 바로 실행할 수 있고, 입력창 아래 {{ui:composer.busySend.title}}에서 에이전트를 골라 두면 {{kbd:Enter}}도 그 에이전트의 새 worktree에서 바로 실행합니다([실행 중 보내기](agent-pane.md#queue)).
- 진행 상황 패널을 접으면 백그라운드 묶음도 함께 접힙니다.

![[background-work]]

## 샌드박스 {#sandbox}
워크스페이스마다 에이전트를 샌드박스에서 실행할 수 있습니다. Mac은 macOS 샌드박스를, Windows는 [실험적인 Windows 샌드박스](#sandbox-windows)를 씁니다. 기본은 꺼져 있습니다. 사이드바에서 워크스페이스를 오른쪽 클릭해 {{ui:sandbox.menu.settings}} 항목을 고르고, {{ui:sandbox.settings.enabled}} 항목을 켠 뒤 {{ui:sandbox.settings.save}} 단추를 누릅니다. 다음 실행부터 적용되고, 창 머리에 {{ui:sandbox.badge}} 표시가 붙습니다. 표시를 누르면 설정이 열립니다.

### 막는 것 {#sandbox-blocked}
- **쓰기**: 워크스페이스(또는 창의 worktree) 폴더, 에이전트 자신의 설정 폴더, 임시 폴더, 패키지 캐시에만 쓸 수 있습니다.
- **git**: 커밋, 브랜치, 병합, 리베이스는 됩니다. `.git/config`, `.git/hooks`, `.git/info`는 고칠 수 없습니다.
- **지침 파일**: {{ui:sandbox.settings.instructions}} 항목이 켜져 있으면(기본) `.mighty.yaml`, `AGENTS.md`, `CLAUDE.md`와 에이전트의 프로젝트 설정을 고칠 수 없습니다. {{ui:sandbox.settings.readOnly}} 칸에 경로를 더 넣을 수 있습니다.
- **읽기**: `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh`, 브라우저 쿠키, 앱의 데이터 폴더, 다른 에이전트의 로그인 파일은 읽을 수 없습니다. 에이전트는 자기 로그인만 읽습니다.
- **접속**: {{ui:sandbox.settings.network}} 항목이 켜져 있으면(기본) 에이전트는 앱의 프록시를 거쳐서만 밖으로 나갑니다. 에이전트의 API 주소와 {{ui:sandbox.settings.hosts}} 칸에 넣은 곳만 바로 통과합니다.

### Windows (실험적) {#sandbox-windows}
{{platform:windows}} 관리자 권한 없이 동작합니다. 에이전트 CLI는 낮은 무결성(Low integrity)에 쓰기가 제한된 토큰으로, 다른 창과 클립보드를 건드릴 수 없는 작업 개체 안에서 실행됩니다. 설정 상자에 {{ui:sandbox.settings.experimental}} 표시와 {{ui:sandbox.settings.guarantees}} 목록이 보입니다.

**켜기 전 승인**: {{ui:sandbox.settings.enabled}} 항목을 켜고 {{ui:sandbox.settings.save}} 단추를 누르면 바꿀 폴더 권한 목록이 먼저 나옵니다. 워크스페이스 폴더에는 낮은 무결성 레이블과 쓰기 항목, `.git/config`·`.git/hooks`·`.git/info`와 지침 파일에는 쓰기 거부 항목, `~/.ssh`·`~/.aws` 같은 비밀 폴더에는 읽기 금지 레이블이 붙고, 에이전트 폴더(`~/.claude`, `~/.codex` 등)는 그 에이전트만 쓸 수 있게 됩니다. {{ui:sandbox.windows.approve}} 단추를 눌러야 바뀝니다. 바꾼 것은 모두 기록되고, 샌드박스를 끄고 저장하면 그 워크스페이스의 변경을 되돌립니다(다른 워크스페이스가 함께 쓰는 비밀 폴더 레이블은 마지막 워크스페이스를 끌 때). 앱을 지우기 전에는 {{ui:sandbox.windows.undoAll}} 단추를 누르세요.

**막지 못하는 것**:
- 접속 허용 목록은 권고 수준입니다. 프록시 설정을 따르는 프로그램만 목록과 카드를 거치고, 프록시를 무시하고 직접 접속하는 프로그램은 막지 못합니다.
- 켤 때 없던 지침 파일(새로 만든 `AGENTS.md` 등)은 고칠 수 있습니다.
- 다른 에이전트의 로그인 파일은 읽을 수 있습니다(쓰기는 막습니다). 브라우저 프로필은 닫지 않습니다.
- 낮은 무결성 레이블이 붙은 폴더는 이 컴퓨터의 다른 낮은 무결성 프로그램도 쓸 수 있습니다.
- 네트워크 폴더(`\\server\share`)와 NTFS가 아닌 드라이브의 워크스페이스는 샌드박스를 켤 수 없습니다.

**에이전트**: Claude, Codex, Antigravity, OpenCode, pi가 샌드박스에서 실행됩니다. Hermes는 프로그램과 설정이 한 폴더에 있어 실행을 거절합니다(샌드박스 없이 실행하지 않습니다). 패키지 캐시와 임시 파일은 `%USERPROFILE%\AppData\LocalLow\MightyCode\sandbox` 아래 워크스페이스 전용 폴더를 씁니다.

### 접속 허용하기 {#sandbox-allow}
목록에 없는 곳에 접속하려 하면 입력창 위에 **{{ui:sandbox.network.cardTitle}}** 카드가 뜹니다.
- {{ui:sandbox.network.allowOnce}}: 이 실행이 끝날 때까지 허용합니다.
- {{ui:sandbox.network.allowAlways}}: 워크스페이스의 허용 목록에 넣고 허용합니다.
- {{ui:sandbox.network.deny}}: 막습니다. 5분 동안 답이 없어도 막습니다.

막힌 동작은 진행 상황에 한 줄로 남고, 휴대폰의 같은 창과 설정의 {{ui:sandbox.settings.blocked}} 목록에도 이유와 함께 보입니다. 휴대폰에서도 카드에 답할 수 있습니다({{ui:sandbox.network.allowAlways}} 단추는 Mac에서만).

### 심사 에이전트 {#sandbox-reviewer}
{{ui:sandbox.settings.reviewer}} 항목을 켜면, 승인 카드나 접속 카드가 뜰 때 읽기 전용 에이전트(기본은 Claude의 haiku)가 먼저 봅니다.
- 안전한 동작(파일 읽기, 워크스페이스 안 파일 수정, 빌드·테스트 명령, 패키지 저장소 접속)만 스스로 허용합니다.
- 워크스페이스 밖에 쓰기나 위험한 명령은 허용하지 못합니다. 거부하거나 사용자에게 넘깁니다.
- 20초 안에 답이 없거나 오류가 나면 허용하지 않고 사용자에게 묻습니다.
- 판단할 때마다 창에 한 줄이 남습니다. 그동안에도 카드는 떠 있어 먼저 답할 수 있고, 사용자의 답이 우선합니다.
- 허가는 사용자의 말뿐입니다. 심사 에이전트의 글은 허가로 치지 않습니다. 심사 실행에도 비용이 들고 사용량에 잡힙니다.

### 자격 증명 보관함 {#sandbox-vault}
API 토큰 같은 비밀 값을 에이전트에게 보여 주지 않고 쓰게 합니다. 샌드박스 설정의 {{ui:vault.title}}에서 {{ui:vault.new}} 단추를 눌러 이름(`github`), 보낼 호스트(`api.github.com`), 헤더(`Authorization: Bearer {secret}`, 선택), 비밀 값을 넣습니다. 비밀 값은 OS 키체인(Mac 키체인, Windows DPAPI)에만 저장되고 설정 파일과 화면에는 다시 나오지 않습니다. 보관함은 앱 전체에 하나이고, 네트워크 제한을 켠 모든 샌드박스 워크스페이스의 실행에 적용됩니다.
- 실행에는 `MIGHTY_VAULT_<이름>`(자리 표시 값 `mighty-vault-placeholder-<이름>`)과 `MIGHTY_VAULT_<이름>_URL`(프록시의 중계 주소)만 들어갑니다. 진짜 값은 실행의 환경, 대화, 로그 어디에도 없습니다.
- **중계 주소(HTTPS)**: `$MIGHTY_VAULT_GITHUB_URL/user`로 보낸 요청은 프록시가 TLS로 `https://api.github.com/user`에 보내면서 헤더를 넣고 헤더 값의 자리 표시 값을 바꿉니다. 중계 주소에는 실행마다 새로 만드는 무작위 키가 들어 있어 이 컴퓨터의 다른 프로그램은 쓸 수 없습니다. 주소를 직접 적지 말고 환경 변수를 쓰세요. HTTPS API는 도구의 기본 주소를 이 주소로 바꿔 쓰세요. 중계는 첫 번째 일반 호스트(와일드카드가 아닌 것)로 보냅니다.
- **평문 HTTP**: 프록시를 거치는 `http://` 요청에는 호스트를 포트까지 적었을 때(`intranet.local:80`)만 넣습니다. 평문이라 네트워크에서 보일 수 있습니다.
- **HTTPS 터널(CONNECT)**: 암호화돼 있어 프록시가 넣을 수 없습니다. 앱은 TLS를 가로채지 않으므로 이렇게 보낸 자리 표시 값은 그대로 갑니다.
- 등록하지 않은 호스트로 가는 자리 표시 값은 바꾸지 않고, 앱 로그에 비밀 값 없는 경고를 남깁니다. 비밀 값을 넣은 요청의 응답에 비밀 값이 있으면 같은 길이의 `*`로 가려 돌려줍니다(압축하지 않은 응답을 요청합니다). 요청 본문과 주소(쿼리 문자열)의 자리 표시 값은 바꾸지 않습니다. 주소는 서버가 기록하고 되돌려 줄 수 있기 때문입니다. 키를 주소로 받는 API는 지원하지 않고, 헤더로 받는 API만 지원합니다.

### 한계 {#sandbox-limits}
- 셸 창의 명령, SSH 워크스페이스(에이전트가 원격 머신에서 실행), 원격 워크스페이스에는 적용되지 않습니다.
- {{platform:windows}} Windows 샌드박스는 Mac보다 약합니다. [Windows](#sandbox-windows)를 보세요.
- 샌드박스에서 도는 실행은 앱을 닫으면 함께 끝납니다. 백그라운드에서 계속 실행되지 않습니다.
- macOS의 `sandbox-exec`는 Apple이 권장하지 않게 된 도구입니다. 없으면 샌드박스를 켠 워크스페이스의 실행을 거절합니다. 실행하려면 샌드박스를 끄세요.
- 키체인에 로그인을 두는 에이전트(Claude, Codex, Antigravity)는 로그인 키체인을 읽을 수 있습니다. 다른 앱의 항목은 macOS가 따로 묻습니다.
- 자격 증명 보관함은 네트워크 제한을 켠 실행에만 적용됩니다. 끄면 프록시가 없어 자리 표시 값도 들어가지 않습니다.
