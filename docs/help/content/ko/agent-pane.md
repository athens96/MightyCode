---
title: 에이전트 창
order: 3
section: agent-pane
---
에이전트 창은 Claude, Codex, Antigravity, pi, opencode, Hermes 중 하나와 대화하는 실행 창입니다. 아래쪽 입력창에 요청을 쓰고, 위쪽에서 진행과 결과를 봅니다.

![[agent-basic]]

## 요청 보내기 {#send}
1. 입력창에 할 일을 적습니다.
2. {{kbd:Enter}}를 누르거나 보내기 단추를 누릅니다. 줄을 바꾸려면 {{kbd:⇧Enter}}를 누릅니다.
3. 실행 중에는 보내기 단추 자리에 중지 단추가 생깁니다. 멈추려면 그 단추를 누릅니다.

한글처럼 글자를 조합하는 중에 누른 {{kbd:Enter}}는 보내지 않고 조합만 끝냅니다.

입력창 첫 줄에서 {{kbd:↑}}를 누르면 이 창에서 보냈던 바로 전 요청이 입력창에 들어옵니다. 계속 누르면 더 이전 요청으로 갑니다. 마지막 줄에서 {{kbd:↓}}를 누르면 다음(더 최근) 요청으로 가고, 가장 최근 요청 다음에는 쓰고 있던 글이 그대로 돌아옵니다. 불러온 글을 고치면 그 글이 쓰고 있던 글이 됩니다.

보낸 요청에는 시각 옆에 보낸 곳이 함께 보입니다. {{ui:transcript.source.desktop}}, {{ui:transcript.source.phone}}, {{ui:transcript.source.web}}, {{ui:transcript.source.computer}}, {{ui:transcript.source.cli}}, {{ui:transcript.source.messenger}}, {{ui:transcript.source.bot}}, {{ui:transcript.source.automation}}, {{ui:transcript.source.loop}}, {{ui:transcript.source.agent}} 가운데 하나이고, 알 수 있으면 기기 이름이 붙습니다(예: "휴대폰 · Galaxy"). 마이티 흐름의 요청 블록, 휴대폰, 웹에서도 같습니다. 이 정보는 대화 기록과 함께 저장되어 앱을 다시 열어도 남습니다. 0.8.11 이전에 보낸 요청에는 보낸 곳이 없습니다.

![[composer]]

### 요청에 화면 배치나 계획 추가하기 {#workbench}
입력칸 아래 도구 줄에 두 단추가 있습니다. 요청을 먼저 적으면 누를 수 있습니다. 창이 좁으면 아이콘만 보입니다.

- {{ui:composer.studio.title}}에서 요청 항목을 카드나 목록으로 비교합니다. {{ui:composer.studio.widget}}을 선택하면 세 가지 배치와 밝기를 바꿔 볼 수 있습니다. 예시 수치는 초안에 들어가지 않습니다. 설정된 스킬이나 MCP 이름을 고르면 연결된 경우에만 사용해 달라는 요청이 추가됩니다. 설정을 열면 작업실은 닫힙니다.
- {{ui:composer.sequence.title}}에서 작업 범위와 중간 단계를 고칩니다. 화살표로 순서를 바꾸거나 단계를 추가할 수 있습니다. 처음 확인과 마지막 검사는 고정됩니다. {{ui:composer.sequence.review}}에서 순서와 범위를 확인합니다.

{{ui:composer.studio.apply}}을 누르면 이 창의 원문 뒤에 선택한 내용이 붙습니다. 취소하면 원문만 남습니다. 내용을 확인한 뒤 직접 보내세요.

같은 창에서 초안을 그대로 두고 다시 열면 마지막 배치나 계획을 수정하거나 뺄 수 있습니다. 직접 고친 초안은 새 요청으로 취급합니다.

### 실행 중에 이어서 요청하기 {#queue}
작업이 도는 동안에도 다음 요청을 쓸 수 있습니다. 입력창에 글이 있으면 중지 단추 옆에 보내기 단추와 같은 둥근 단추가 생깁니다.
- {{kbd:Enter}} 또는 {{ui:queue.add}} 단추: 다음 요청으로 대기열에 넣습니다. 지금 작업이 끝나면 순서대로 실행합니다. 한 창에 16개까지 넣을 수 있습니다. 아래 {{ui:composer.busySend.title}}에서 에이전트를 골라 두었다면 대신 그 에이전트로 새 worktree에서 바로 실행합니다.
- {{ui:composer.busySend.title}}: 실행 중에만 보이는 선택으로, 글을 쓰면 보내기 단추와 한 덩어리로 붙어 [대상 ▾ | ↑] 모양이 됩니다(글이 없을 때는 따로 작은 캡슐로 보입니다). 대상이 {{ui:composer.busySend.queue}}일 때만 그 왼쪽에 {{ui:queue.worktree}} 단추가 따로 보이고, 워크트리를 골랐으면 보내기 단추가 같은 일을 하므로 숨깁니다. {{ui:composer.busySend.queue}}이면 목록 아이콘, 에이전트를 골랐으면 그 에이전트의 아이콘이 보이고, 마우스를 올리면 지금 고른 값이 보입니다. {{ui:composer.busySend.queue}}(기본)와, 이 창이 자식으로 시작할 수 있는 에이전트마다 '워크트리 · Codex' 같은 항목이 있습니다(Claude, Codex, Antigravity). CLI가 설치·로그인되어 있지 않거나 맞는 모드가 없는 항목은 흐리게 표시되고 까닭이 보입니다. 고른 값에 따라 {{kbd:Enter}}와 둥근 단추가 요청을 대기열에 넣거나, 이 창 옆에 그 에이전트의 자식 창을 열어 새 worktree에서 바로 실행합니다. 입력창의 안내 문구와 단추의 이름도 그에 맞게 바뀝니다. 고른 값은 앱을 끌 때까지 창마다 기억합니다. 글 없이 첨부 파일만 있는 요청은 대기열로 갑니다.
- {{kbd:⌘Enter}}(Windows는 {{kbd:Ctrl+Enter}}) 또는 {{ui:queue.worktree}} 단추: {{ui:composer.busySend.title}}와 상관없이 늘 이 창의 에이전트를 씁니다. 마이티 오케스트레이션이 켜진 Claude 창이나 자식이 파일을 바꿀 수 있는 모드의 Codex·Antigravity 창이 커밋이 있는 브랜치의 git 저장소에 있으면, 이 창 옆에 자기 git worktree를 가진 새 자식 창을 열어 바로 실행합니다. 돌고 있는 작업은 그대로 이어지고, 자식이 끝나면 사이드바의 카드에서 결과를 병합합니다([새 worktree에서 실행하기](delegation.md#worktree)).
- 자식 창, 그런 저장소 밖의 창, 마이티 오케스트레이션을 끈 창에서는 {{kbd:⌘Enter}}도 {{kbd:Enter}}처럼 대기열에 넣습니다. 이 창의 에이전트가 지금 모드에서 자식을 만들 수 없어도 다른 에이전트가 만들 수 있으면, {{kbd:⌘Enter}}는 대기열에 넣지만 {{ui:composer.busySend.title}}와 아래 {{ui:queue.runNow}}의 에이전트 선택으로 그 에이전트의 자식 창에서 실행할 수 있습니다. 자식을 만들거나 시작하지 못했을 때도 글은 대기열로 갑니다([새 worktree에서 실행하기](delegation.md#worktree)). 보낸 글이 실행 중인 작업에 끼어드는 일은 이제 없습니다. 예전 기록의 마이티 보기에는 그렇게 보낸 글이 주황색 {{ui:graph.block.steer}} 블록으로 남아 있습니다. 실행 중인 Claude 부모에게 바로 전달된 위임 알림은 같은 색의 {{ui:graph.block.delegationNotice}} 블록으로 보입니다([알림과 보류](delegation.md#notices)).
- 대기열의 각 요청에는 ✕ 옆에 {{ui:queue.runNow}} 단추가 있습니다. 새 worktree를 만들 수 있는 곳(위 {{kbd:⌘Enter}}의 조건이나, 다른 에이전트로는 자식을 만들 수 있는 창)이면 그 요청을 새 자식 창에서 지금 실행하고, 돌고 있는 작업은 그대로 이어집니다. 단추 앞의 에이전트 선택(기본은 이 창의 에이전트)에서 다른 에이전트를 고르면 그 에이전트의 자식 창에서 실행합니다. 단추의 도움말이 어느 쪽으로 실행될지 알려 줍니다. 글 없이 첨부 파일만 있는 요청은 worktree로 가지 않습니다.
- worktree를 만들 수 없는 곳에서는 이 창에서 처리합니다. 오류로 멈춘 창처럼 쉬고 있으면 그 요청을 지금 시작하고, Claude의 답은 끝났고 백그라운드 작업만 남은 창이면 그 요청이 실행 중인 Claude에 들어가 마이티 보기에 {{ui:graph.block.steer}} 블록으로 보입니다. 첨부가 있는 요청은 작업이 끝날 때까지 기다립니다. 그 밖에는 단추가 흐리게 표시되고 도움말이 까닭을 알려 줍니다. 지금 작업이 먼저 끝나야 하거나, 이 창에 보류된 항목이 먼저 가야 하거나, CLI 업데이트 중인 경우입니다. 그 요청은 차례를 기다립니다. Antigravity 카드의 후속 요청은 늘 자기 창에서만 실행합니다.
- 대기열의 요청은 연필 단추({{ui:queue.edit}})로 그 자리에서 글을 고칩니다. {{kbd:Enter}}로 저장하고 {{kbd:Esc}}로 취소합니다({{kbd:Shift+Enter}}는 줄 바꿈). 첨부 파일과 모드는 그대로이고, 글을 모두 지우면 저장되지 않습니다. 허용한 카드에서 이어지는 요청은 고칠 수 없습니다.
- ↑·↓ 단추({{ui:queue.moveUp}}·{{ui:queue.moveDown}})로, 또는 행을 선택한 채 {{kbd:↑}}·{{kbd:↓}} 키로 순서를 바꿉니다. 맨 위 요청이 다음에 실행되고, 대기열은 바뀐 순서대로 실행합니다. 보류된 행은 늘 맨 위에 있고 고치거나 옮길 수 없습니다.

작업을 중지하면 대기 중인 요청도 취소됩니다. 단, 백그라운드 작업만 기다리는 창에서 중지하면 대기열은 그대로 두고 첫 요청을 바로 시작합니다. 앱을 다시 열면 대기열은 비워집니다.

## 입력창 도구 {#composer}
입력창 아래 줄에는 왼쪽부터 첨부, 모델, 사고 강도, 권한, 추가 실행 설정(…)이 있습니다. 창이 좁으면 일부가 메뉴 하나로 접힙니다. 실행 중에는 바꿀 수 없고, 바꾼 값은 다음 요청부터 적용됩니다.

{{ui:compare.menu}}: 쉬고 있는 창은 보내기 단추의 오른쪽 클릭 메뉴, 실행 중인 창은 {{ui:composer.busySend.title}} 메뉴에 있습니다. 입력창의 요청을 여러 에이전트에 같은 기준 커밋에서 동시에 맡기고 결과를 나란히 비교합니다([비교 실행](delegation.md#compare)).

### 모델 {#model}
모델 칩을 누르면 {{ui:composer.label.runner}}(Claude, Codex, Antigravity, pi, opencode, Hermes)와 {{ui:composer.label.model}} 항목을 고를 수 있습니다. 목록이 맞지 않으면 {{ui:composer.model.refresh}}을 누르세요. 에이전트를 바꾸면 대화가 새로 시작됩니다.

### 사고 강도 {#effort}
{{ui:composer.effort.label}}는 모델이 얼마나 깊이 생각할지 정합니다. Auto, Low, Medium, High, XHigh, Max 중에서 고릅니다. 모델이 지원하는 단계만 보입니다. Codex 모델이 알리면 {{ui:composer.effort.ultra}}도 있습니다. 가장 깊이 생각하면서 일의 일부를 Codex 자신의 하위 에이전트에게 맡길 수 있어 사용량이 더 들 수 있습니다. {{ui:composer.effort.persistent}}을 지원하는 Codex 모델은 한 작업을 오래 이어가며 결과를 검증하고 개선합니다. 사용량이 늘 수 있습니다. Antigravity에는 없고, pi는 Off, Minimal, Low, Medium, High, XHigh이고, opencode는 모델이 제공하는 변형인 Low, Medium, High, Max이고, Hermes는 Low, Medium, High, XHigh, Max입니다.

### 작업 권한 {#permission}
권한은 에이전트가 묻지 않고 할 수 있는 일의 범위입니다.

| 에이전트 | 고를 수 있는 권한 |
|---|---|
| Claude | {{ui:permission.label.claude.plan}} · {{ui:permission.label.claude.default}} · {{ui:permission.label.claude.acceptEdits}} · {{ui:permission.label.claude.auto}} · {{ui:permission.label.claude.fullAccess}} |
| Codex | {{ui:permission.label.defaultCodex}} · {{ui:permission.label.onRequest}} · {{ui:permission.label.acceptEditsCodex}} · {{ui:permission.label.fullAccess}} |
| Antigravity | {{ui:permission.label.default}} · {{ui:permission.label.plan}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |
| pi | {{ui:permission.label.defaultCodex}} · {{ui:permission.label.fullAccess}} |
| opencode | {{ui:permission.label.default}} · {{ui:permission.label.plan}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |
| Hermes | {{ui:permission.label.default}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |

- Claude의 {{ui:permission.label.claude.default}}, Codex의 {{ui:permission.label.onRequest}}, {{ui:permission.label.fullAccess}}을 뺀 opencode의 모든 권한, Hermes의 파일 수정과 위험한 명령은 추가 권한이 필요할 때 창 안에서 승인을 묻습니다. [승인과 질문](approvals.md#permission)을 보세요.
- {{ui:permission.label.claude.auto}}는 설치된 Claude CLI가 지원할 때만 보입니다. Codex의 {{ui:permission.label.onRequest}}은 이를 지원하지 않는 예전 Codex에서는 보이지 않습니다.
- {{ui:permission.label.claude.fullAccess}}와 {{ui:permission.label.fullAccess}} 권한은 프로젝트 밖의 파일과 명령에도 접근합니다. 꼭 필요할 때만 쓰세요.

### Antigravity {#antigravity}
Google 에이전트는 Antigravity CLI(`agy`)로 실행됩니다. Antigravity는 Claude와 GPT-OSS 모델도 실행할 수 있습니다.

- 설치: Mac에서는 `curl -fsSL https://antigravity.google/cli/install.sh | bash`를 실행하면 `~/.local/bin`에 `agy`가 설치됩니다. Windows에서는 PowerShell에서 `irm https://antigravity.google/cli/install.ps1 | iex`를 실행하면 `%LOCALAPPDATA%\agy\bin`에 `agy.exe`가 설치됩니다. 업데이트는 앱이 `agy update`로 합니다.
- 로그인: 터미널 창에서 `agy`를 한 번 실행하고 브라우저에서 Google 계정으로 로그인합니다. {{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.buttonLogin}}을 누르면 앱이 대신 실행합니다. Antigravity에는 로그아웃 명령이 없으므로, 계정을 바꿀 때는 `agy` 안에서 `/logout`을 씁니다.
- 권한: Antigravity는 앱 안에서 물어볼 수 없습니다. {{ui:permission.label.default}}은 agy에 저장된 Agent Mode를 따릅니다(agy의 `/config`에서 바꾸지 않았다면 검토). 작업 폴더의 파일은 읽을 수 있지만, 물어봐야 하는 파일 수정과 셸 명령은 거절하고 그 턴을 끝낸 뒤, 거절한 작업을 모은 권한 카드로 묻습니다. {{ui:permission.allowOnce}}이나 {{ui:antigravity.permission.allowAlways}}을 누르면 같은 대화에서 이어서 진행합니다([Antigravity의 권한 카드](approvals.md#antigravity-permission)). {{ui:permission.label.plan}}은 agy 자체 폴더에 계획을 쓰고 프로젝트는 고치지 않은 채 멈춥니다. 실행하려면 다음 요청을 다른 모드로 보내세요. 카드에 없는 작업을 미리 허용하려면 `~/.gemini/antigravity-cli/settings.json`의 `permissions.allow`에 허용 규칙(예: `command(git status)`, 그 글자로 시작하는 모든 명령을 허용하니 되도록 좁게)을 직접 추가하거나, {{ui:permission.label.acceptEdits}}(파일 수정) 또는 {{ui:permission.label.fullAccess}}(모두 허용)를 고르세요.
- Antigravity 모델은 이름에 생각 깊이가 들어 있어 {{ui:composer.effort.label}}를 따로 고르지 않습니다.
- {{ui:graph.view.mighty}} 보기는 Claude, Codex와 같습니다. Antigravity가 띄운 하위 에이전트는 요청 아래에 따로 블록이 되고, 그 내용(받은 지시, 메시지, 도구 호출, 돌려보낸 답)은 `~/.gemini/antigravity-cli`(Windows에서는 `%USERPROFILE%\.gemini\antigravity-cli`)에 남는 하위 에이전트 자신의 기록에서 읽습니다. 읽은 파일은 이름만 보이고 내용은 옮기지 않습니다. 대화의 이전 요청도 같은 기록에서 불러오고, {{ui:resume.choice.resume}}에는 이 폴더의 Antigravity 대화가 나옵니다.
- 전에 Gemini CLI로 실행하던 창은 기록은 그대로지만 다음 요청부터 새 대화로 시작하고, Gemini CLI 모델을 골라 두었다면 기본값으로 바뀝니다.

### pi {#pi}
pi(`pi`)는 여러 모델 제공자를 쓰는 오픈소스 코딩 에이전트 CLI입니다.

- 설치: {{ui:setup.title}} 화면에서 설치합니다(Homebrew와 Node.js가 없으면 먼저 설치합니다). 직접 설치하려면 `npm install -g @mariozechner/pi-coding-agent`를 실행합니다. 업데이트는 앱이 `pi update self`로 합니다.
- 로그인: {{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.buttonLogin}} 단추를 누르면 `pi`를 실행하는 터미널 창이 열립니다. 거기서 `/login`을 입력하고 구독(Claude Pro/Max, ChatGPT, GitHub Copilot)이나 API 키를 고릅니다. 환경 변수의 API 키(`ANTHROPIC_API_KEY` 등)나 `~/.pi/agent/auth.json`에 저장된 자격 증명도 로그인으로 봅니다. 로그아웃은 pi 안에서 `/logout`을 입력합니다.
- 모델: 로그인하면 `pi --list-models`의 목록이 `제공자/모델` 이름으로 나오고, 첫 항목은 pi 자체 설정을 따릅니다. 생각 기능이 없는 모델에는 {{ui:composer.effort.label}} 항목이 보이지 않습니다. 단계는 Off, Minimal, Low, Medium, High, XHigh입니다.
- 권한: pi에는 승인 창이 없어 모드가 두 가지입니다. {{ui:permission.label.defaultCodex}} 모드는 읽기 도구(read, grep, find, ls)만 켭니다. {{ui:permission.label.fullAccess}} 모드는 모든 도구를 묻지 않고 쓰며 프로젝트 밖도 건드릴 수 있습니다.
- 요청마다 창의 작업 폴더에서 `pi --mode rpc`를 실행하고 창의 세션을 이어 갑니다. 세션은 `~/.pi/agent/sessions`에 저장되고, {{ui:resume.choice.resume}} 항목에도 이 폴더의 pi 세션이 나옵니다.
- 질문: pi에는 질문 도구가 없어, 앱이 실행마다 `ask_user` 도구를 확장으로 더합니다(`~/.pi` 설정은 바꾸지 않습니다). pi가 이 도구로 물으면 [질문 카드](approvals.md#questions)가 뜨고, 답하면 같은 요청이 이어집니다. 다른 확장이 여는 고르기·확인·입력 창도 같은 카드로 뜹니다.
- 아직 안 되는 것: pi 창은 [마이티 오케스트레이션](delegation.md)에 참여하지 않고, [원격 작업 공간](remote.md)에서 열 수 없으며, 승인 카드도 없습니다.

### opencode {#opencode}
opencode(`opencode`)는 여러 모델 제공자를 쓰는 오픈소스 코딩 에이전트 CLI입니다. 자체 서비스인 opencode Zen의 무료 모델은 로그인 없이도 씁니다.

- 설치: {{ui:setup.title}} 화면에서 설치합니다(Homebrew와 Node.js가 없으면 먼저 설치합니다). 직접 설치하려면 `npm install -g @opencode/cli`를 실행합니다. 앱은 OpenCode 2를 씁니다. Mac에 OpenCode 1이 있으면 오래된 것으로 보이고, 구성 요소 화면에서 설치하면 npm의 `opencode-ai`를 먼저 지웁니다. 업데이트는 앱이 `opencode upgrade`로 합니다.
- 로그인: {{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.buttonLogin}} 단추를 누르면 `opencode auth login`을 실행하는 터미널 창이 열립니다. 거기서 제공자를 고르고 그 제공자의 구독으로 로그인하거나 API 키를 입력합니다. opencode가 저장한 로그인(`opencode auth list`)이나 환경 변수의 API 키(`ANTHROPIC_API_KEY` 등)도 로그인으로 보고, 둘 다 없으면 opencode Zen의 무료 모델만 나옵니다. 로그아웃은 터미널에서 `opencode auth logout`을 실행합니다.
- 모델: `opencode models`의 목록이 `제공자/모델` 이름으로 나오고, 첫 항목은 opencode 자체 설정을 따릅니다.
- 권한: 고른 모드가 그 요청에만 쓰는 opencode 자체 규칙이 되고, 규칙이 묻도록 남긴 일은 Claude처럼 창에 승인 카드로 옵니다. {{ui:permission.label.default}}은 파일 수정, 명령, 웹, 프로젝트 밖 접근 전에 묻고, {{ui:permission.label.acceptEdits}}은 파일 수정을 묻지 않으며, {{ui:permission.label.plan}}은 파일을 고치지 않는 opencode의 plan 에이전트로 실행하고, {{ui:permission.label.fullAccess}}은 묻지 않습니다.
- 요청마다 창의 작업 폴더에서 `opencode acp`(OpenCode 2, Agent Client Protocol)를 실행하고 창의 세션을 이어 갑니다. 세션은 opencode의 `opencode.db`에 저장되고, {{ui:resume.choice.resume}} 항목에도 이 폴더의 opencode 세션이 나옵니다. 사용량에는 세션 비용, 쓰고 있는 컨텍스트, 요청의 토큰이 보입니다.
- 질문: opencode가 `question` 도구로 물으면 [질문 카드](approvals.md#questions)가 뜨고, 답하면 같은 요청이 이어집니다. 카드에서 {{ui:phone.questionnaire.cancel}}를 누르면 opencode가 그 요청을 끝냅니다.
- 아직 안 되는 것: opencode 창은 [마이티 오케스트레이션](delegation.md)에 참여하지 않고 [원격 작업 공간](remote.md)에서 열 수 없습니다.

### Hermes {#hermes}
Hermes(`hermes`)는 Nous Research의 오픈소스 에이전트 CLI(Hermes Agent)입니다. Nous Portal, OpenRouter, Anthropic, OpenAI 등 여러 모델 제공자를 씁니다.

- 설치: {{ui:setup.title}} 화면에서 설치합니다(Git이 없으면 먼저 설치합니다). 공식 설치 스크립트가 자체 Python 환경과 함께 `~/.hermes`에 설치하고 브라우저 도구도 내려받아 몇 분 걸립니다. 직접 설치하려면 Mac에서는 `curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`를, Windows에서는 PowerShell에서 `irm https://hermes-agent.nousresearch.com/install.ps1 | iex`를 실행합니다. 업데이트는 앱이 `hermes update`로 합니다.
- 로그인: {{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.buttonLogin}} 단추를 누르면 `hermes model`을 실행하는 터미널 창이 열립니다. 거기서 모델 제공자를 고르고 로그인하거나 API 키를 입력한 뒤 기본 모델을 고릅니다. 앱은 Hermes가 자격 증명을 찾은 제공자의 이름만 읽습니다. 자격 증명을 지우려면 터미널에서 `hermes auth`를 씁니다.
- 모델: 첫 항목은 Hermes 자체 설정(`hermes model`로 정한 기본 모델)을 따릅니다. Hermes는 세션을 열어야 모델 목록을 알려 주므로, 첫 요청을 보낸 뒤부터 `제공자:모델` 목록이 나옵니다.
- 권한: {{ui:permission.label.default}}은 파일을 고칠 때마다 창의 승인 카드로 묻고, {{ui:permission.label.acceptEdits}}은 작업 폴더 안의 수정을 묻지 않으며, {{ui:permission.label.fullAccess}}은 Hermes의 `--yolo`로 위험한 명령도 묻지 않습니다. 위험한 명령(`rm -rf` 등)은 Hermes의 승인 설정(`approvals.mode`)에 따라 카드로 묻고, 그 밖의 명령과 읽기는 묻지 않습니다. 계획 전용 모드는 없습니다. {{ui:permission.label.fullAccess}}은 세션을 시작할 때 정해지므로, 이미 시작한 세션에는 새 대화부터 적용됩니다.
- 요청마다 창의 작업 폴더에서 `hermes acp`(Agent Client Protocol)를 실행하고 창의 세션을 이어 갑니다. 실제 작업은 Hermes의 게이트웨이(백그라운드 프로세스)가 하며, 필요할 때 저절로 시작되고 쓰지 않으면 끝납니다. 세션은 `~/.hermes/state.db`에 저장되고, {{ui:resume.choice.resume}} 항목에도 이 폴더의 Hermes 세션이 나옵니다. 사용량에는 세션의 누적 토큰과 쓰고 있는 컨텍스트가 보이고, 비용은 Hermes가 알려 주지 않습니다.
- 질문: Hermes가 clarify 도구로 물으면 [질문 카드](approvals.md#questions)가 뜨고, 답하면 같은 요청이 이어집니다. Hermes는 편집기 연결(ACP)에서 이 도구를 기본으로 꺼 두므로, 앱이 첫 Hermes 요청 전에 Hermes 설정의 `platform_toolsets.acp` 한 항목을 `hermes config set`으로 켜고 기록에 알립니다. 직접 정해 둔 목록이 있으면 건드리지 않습니다. 새 대화부터 적용되고, 되돌리려면 터미널에서 `hermes config unset platform_toolsets.acp`를 실행합니다. Hermes는 답을 일정 시간(기본 90초)만 기다립니다. 그 뒤에는 카드가 닫히고 Hermes가 답 없이 이어 갑니다.
- 아직 안 되는 것: Hermes 창은 [마이티 오케스트레이션](delegation.md)에 참여하지 않고 [원격 작업 공간](remote.md)에서 열 수 없습니다.

### 추가 실행 설정 {#run-settings}
… 단추를 누르면 {{ui:settings.run.title}}이 열립니다.
- Claude: {{ui:settings.run.maxTurnsLabel}}와 {{ui:settings.run.maxBudgetLabel}}. 비워 두면 한도를 두지 않습니다.
- Codex: {{ui:settings.run.webSearchLabel}} 설정과 {{ui:settings.run.shellNetworkToggle}}. 입력창의 Fast 칩은 지원하는 모델과 계정에서 더 빠르게 답하지만 사용량을 더 씁니다.

값을 바꾼 뒤 {{ui:settings.run.applyButton}}을 누릅니다.

![[composer-settings]]

### 파일과 이미지 첨부 {#attachments}
클립 단추를 누르거나, 파일을 입력창에 끌어 놓거나, {{kbd:⌘V}}로 이미지를 붙여 넣습니다.
- 최대 8개, 파일당 5 MiB, 합계 8 MiB까지 첨부합니다. 이미지(PNG·JPEG·GIF·WebP), PDF, 텍스트 파일은 그 형식으로, 그 밖의 파일은 바이너리 파일로 전달됩니다.
- 보내기 전에 미리 보고 하나씩 뺄 수 있습니다. 첨부만 보내도 됩니다.
- 터미널 창에는 첨부할 수 없습니다.

### 보낼 대상 {#ask-target}
휴대폰 앱에서 oh-my-claudecode가 설치된 Claude 창을 열면 입력창에 {{ui:composer.ask.menuLabel}} 스위치가 나타납니다. 설치된 다른 CLI(Codex, Antigravity 등)가 목록에 오르고, 하나를 고르면 이후 요청이 oh-my-claudecode의 `ask`를 거쳐 그 CLI로 갑니다. 답은 Claude의 답글 안에 돌아옵니다. {{ui:composer.ask.claude}}를 고르면 원래대로 Claude에게 보냅니다. Mac과 Windows 앱의 입력창에는 이 스위치가 없고, 거기서 보낸 요청은 늘 그 창의 에이전트에게 갑니다. 다른 에이전트에게 맡기려면 [{{ui:composer.busySend.title}}](#queue)나 대기열 행의 에이전트 선택을 씁니다.
- 다른 CLI에게 묻는 동안에는 첨부를 보낼 수 없습니다.
- oh-my-claudecode는 고른 CLI를 승인 확인과 샌드박스를 끈 채로 실행합니다. 그래서 그 CLI는 묻지 않고 이 폴더의 파일을 바꾸고 명령을 실행할 수 있습니다. Mighty Code의 권한 모드와 승인 카드는 그 CLI를 실행하는 Claude의 단계에만 적용됩니다. 그 CLI를 고르고 있는 동안 입력창에 이 경고가 한 줄로 표시됩니다.
- Windows에서 예전 버전의 oh-my-claudecode는 Antigravity에게 묻기를 거절합니다. 그런 답이 돌아오면 oh-my-claudecode를 업데이트하거나 Gemini CLI를 고르세요.
- `/`로 시작하는 글은 그대로 Claude에게 갑니다.

### 슬래시 명령 {#slash}
입력창에 `/`를 치면 명령 목록이 나옵니다. {{kbd:↑}}{{kbd:↓}}로 고르고 {{kbd:Enter}}나 {{kbd:Tab}}으로 넣고, {{kbd:Esc}}로 닫습니다.

| 명령 (Claude 기준) | 하는 일 |
|---|---|
| `/model` | {{ui:slash.builtin.model}} |
| `/permissions` | {{ui:slash.builtin.permission}} |
| `/clear` | {{ui:slash.builtin.newConversation}} |
| `/cost`, `/usage` | {{ui:slash.builtin.usage}} |
| `/plugin` | {{ui:slash.builtin.plugin}} |
| `/config` | {{ui:slash.builtin.settings}} |
| `/rename` | {{ui:slash.builtin.rename}} |
| `/help` | {{ui:slash.builtin.help}} |
| `/advisor` | {{ui:slash.builtin.advisor}} |
| `/committee` | {{ui:slash.builtin.committee}} |

Codex와 Antigravity는 이름이 조금 다릅니다(예: Codex `/new`, `/approvals`, `/status`, Antigravity `/usage`, `/config`). 목록에 없는 `/이름`은 CLI의 스킬·사용자 명령·플러그인 명령으로 그대로 전달됩니다. Antigravity의 스킬도 이렇게 실행되며, 목록에는 agy에 들어 있는 스킬, `~/.gemini/antigravity-cli/skills`의 내 스킬, 폴더의 `.agents/skills`가 나옵니다. pi는 `/new`, `/session`, `/settings`, opencode와 Hermes는 `/new`, `/usage`, `/settings`를 씁니다. `/help`는 어느 에이전트에서나 앱이 이 창에서 쓸 수 있는 명령을 직접 보여 줍니다. `/skills` 같은 Antigravity 자체의 조회 명령은 터미널에서 `agy -p "/skills"`처럼 따로 실행할 때만 답하므로, 앱에서는 agy의 오류로 끝납니다.

### 다른 에이전트 의견 {#advisor}
`/advisor`는 이 창의 마지막 계획(있으면), 마지막 결과, 마지막 요청이 바꾼 파일의 요약을 다른 에이전트에게 보내 의견을 받습니다. `/advisor codex 이 계획 괜찮을까?`처럼 에이전트와 질문을 붙일 수 있고, 에이전트를 빼면 이 창과 다른 에이전트 중 설치하고 로그인한 첫 번째(Claude, Codex, Antigravity, pi 순)에게 묻습니다. `/committee`는 두 에이전트에게 같은 질문을 보내 의견 두 개를 나란히 보여 주며, 공통점이나 차이를 요약하지는 않습니다.

- 의견을 주는 에이전트는 한 번만, 읽기 전용으로 실행됩니다(Claude는 계획 모드와 읽기 도구만, Codex는 읽기 전용 샌드박스, Antigravity는 계획 모드와 샌드박스, pi는 읽기 도구만). 파일을 바꾸거나 명령을 실행하지 않고, 세션도 남기지 않습니다. opencode와 Hermes는 한 번 실행에서 승인을 스스로 넘기므로 고를 수 없습니다.
- 보내는 내용은 크기를 줄이고 비밀값으로 보이는 줄을 지웁니다. 답은 창 아래에 의견 카드로 붙고(에이전트, 모델, 아는 경우 비용), {{ui:advisor.card.insert}}로 입력창에 넣어 이 창의 에이전트에게 반영을 요청할 수 있습니다. 비용은 사용량 장부에 이 창의 워크스페이스로 들어갑니다.

### 알림 함 {#notices}
창 아래 상태 표시줄의 종 단추를 누르면 창 오른쪽에 {{ui:notice.title}} 함이 열립니다. 종에는 안 읽은 알림 수가 붙습니다. 위쪽 탭은 세 개입니다.

- **{{ui:notice.tab.general}}**: 워크스페이스에서 에이전트가 작업을 끝낼 때마다(완료든 실패든) 하나씩 남습니다. 창 이름과 워크스페이스, 끝난 시각과 걸린 시간, 상태, 에이전트가 마지막에 한 말의 첫 문장, 받은 요청이 카드에 보입니다. 직접 멈춘 실행과 봇의 예약·트리거 실행은 남지 않습니다(봇의 실행은 {{ui:notice.tab.bots}}에 리포트로 남음). 완료·실패로 거르고, 날짜별로 최신이 위에 옵니다.
- **{{ui:notice.tab.bots}}**: 봇이 남긴 리포트입니다. 아래 봇 절의 리포트 설명과 같습니다.
- **{{ui:notice.tab.events}}**: [트리거](settings.md#schedules)에 들어온 이벤트가 최근 200개까지 남습니다. 카드에 이벤트 종류(`github.pr.opened` 같은 type), 무엇에 관한 것인지(`PR#412` 같은 subject), 어디서 왔는지(source), 시각과 제목이 보이고, 실행한 트리거가 있으면 초록 점, 모두 건너뛰었으면 노란 점이 붙습니다. 카드를 펼치면 그 이벤트를 들은 트리거마다 ✓ 실행 또는 ✗ 이유(맞지 않은 조건과 실제 값, 봇이 자는 중, 예산 초과)가 보이고, 조건에 쓸 수 있는 필드도 볼 수 있습니다. {{ui:automation.events.replay}}은 그 이벤트로 그 트리거를 다시 실행합니다. 조건을 다시 보고, 승인과 권한은 평소대로이며, 트리거가 지워졌으면 실행하지 않습니다. 맨 위 {{ui:automation.events.clear}}로 목록을 비웁니다. MCP 폴링 트리거가 서버를 읽지 못하면(설정 없음, 로그인 필요, 도구 없음) 그 이유도 이유가 바뀔 때 한 번 남고, 이런 기록에는 {{ui:automation.events.replay}} 단추가 없습니다. 트리거의 [정책](settings.md#schedules)이 승인을 요구하면 맨 위 {{ui:automation.approvals.title}} 줄에 카드(이벤트, 규칙, 실행할 일)가 뜨고 {{ui:automation.approvals.run}}이나 {{ui:automation.approvals.skip}}로 정합니다. 기다리는 승인 수는 탭과 종에 붙고, 앱을 다시 켜도 남으며, 7일이 지나면 만료로 남습니다.
- **이동**: 카드를 두 번 누르거나 {{ui:notice.go}}을 누르면 그 창을 열고 다이어그램을 그 요청 블록에 맞춥니다. 창이 닫혔으면 알려 줍니다. 봇 리포트 카드도 같습니다.
- 알림 함을 열면 보이는 탭의 알림은 바로 읽음으로 바뀝니다. 탭을 바꾸거나 열어 둔 동안 새로 들어온 알림도 같습니다. 이번에 처음 본 알림에는 함을 닫을 때까지 점이 남아 무엇이 새것인지 보입니다. 맨 위 단추로 읽은 알림을 지웁니다.

### 봇 {#bots}

봇 행에 파일·사진·웹 링크를 놓으면 해당 봇으로 즉시 보냅니다. 받는 봇과 내용을 확인하고 보내려면 앱에서 Ctrl+Shift+B(Mac은 ⌘⇧B)를 누르세요. 메모나 클립보드 내용을 붙여넣고 파일을 첨부한 뒤 Enter로 보냅니다. 빠른 입력창에서 {{ui:bot.quick.global}}를 켜면 다른 앱에서도 같은 단축키로 작은 창을 열 수 있습니다. Mac에서는 워크스페이스 메뉴에서도 열 수 있습니다. 초안이 있거나 실행 중인 봇에는 바로 보내지 않습니다.

봇 기억에서 비밀값을 가린 참고 자료를 펼쳐 읽거나 삭제할 수 있습니다. 같은 이름으로 다시 등록하면 교체됩니다. PC 앱이 실행 중이고 자동화가 켜져 있으면 지정한 시각에 일반 보고를 모읍니다. PC와 휴대폰의 봇 알림에서 요약 카드를 확인하세요. 사람의 응답이 필요한 보고와 실패는 즉시 알립니다.

봇 기억에서 메모를 고정하거나 삭제할 수 있습니다. TXT·MD 참고 파일은 4개까지 등록할 수 있으며 각각 64KB 이하입니다. 비밀값을 가린 앞 1,000자가 새 대화에 포함됩니다. 봇 리포트를 펼치면 연결된 실행 기록이 남아 있을 때 답변·작업 과정·변경 파일이 표시됩니다. 오늘 보고 모아보기에서 하루 요약 알림 시각을 설정할 수 있습니다. 컴퓨터 앱이 실행 중일 때 읽지 않은 일반 보고 수를 알리며, 시각을 지우면 꺼집니다.

봇 기능은 아직 {{ui:badge.beta}}입니다. 봇 탭, 봇 추가 마법사, 알림 함의 봇 알림 탭에 베타 표시가 붙고, 동작과 화면이 바뀔 수 있습니다. 이 컴퓨터의 에이전트 창은 모두 봇입니다. 창을 만들면 앱 언어에서 많이 쓰는 귀여운 이름(`@콩이`, `@보리` 같은)이 자동으로 붙고, 다른 에이전트·예약·`mighty` 명령이 그 이름으로 요청을 보낼 수 있습니다. 이름과 지침은 창 머리의 ··· 메뉴나 사이드바 오른쪽 클릭의 {{ui:bot.menu.edit}}에서 바꿉니다. 사이드바 창 제목 옆에는 `@이름`이 붙고, 이를 누르면 {{ui:bot.sidebar.title}} 탭으로 바뀌고 그 봇을 표시합니다. 봇도 보통 창이라서 승인·질문 카드, 대기열, 휴대폰, 원격 미러가 그대로 동작합니다.

- **사이드바 탭**: 사이드바 위쪽에 {{ui:sidebar.workspacesHeader}}와 {{ui:bot.sidebar.title}} 두 탭이 있습니다. {{kbd:⌘1}}·{{kbd:⌘2}}(Windows는 {{kbd:Ctrl+1}}·{{kbd:Ctrl+2}})로 바꿉니다. 앱을 켜면 늘 {{ui:sidebar.workspacesHeader}} 탭에서 시작합니다. 나를 기다리는 봇이 있으면 {{ui:bot.sidebar.title}} 탭에 노란 숫자가 붙고, 일하는 봇이 있으면 탭의 봇 아이콘이 실행 중인 창과 같은 회전 표시로 바뀝니다. 검색은 두 탭을 함께 찾고, 다른 탭에 결과가 있으면 목록 맨 위에 알려 줍니다.
- **봇 탭**: 이 컴퓨터의 모든 봇(에이전트 창)이 {{ui:bot.sidebar.allPanesTitle}} 목록에 나옵니다. 지침이나 예약·트리거가 있는 워크스페이스 봇은 그 워크스페이스의 {{ui:sidebar.workspacesHeader}} 탭 목록에는 나오지 않고 이 탭에만 나옵니다(위임한 창이 딸린 봇은 그 창들 위에 그대로 남음). 봇은 위에 {{ui:bot.sidebar.otherBots}}, 아래에 {{ui:bot.sidebar.workspaceBots}}으로 나뉘어 묶이고, 루프가 만든 봇은 따로 {{ui:bot.sidebar.loopBots}} 묶음에 모입니다(루프를 완료하면 창, worktree와 함께 사라집니다). 묶음 안에서는 {{ui:bot.sidebar.state.needsYou}}, {{ui:bot.sidebar.state.working}}, {{ui:bot.sidebar.state.idle}}, {{ui:bot.sidebar.state.asleep}} 순서로 놓입니다(··· 메뉴에서 상태별 묶음으로 바꿀 수 있음). 묶음마다 따로 접히고, 행 이름 앞의 작은 아이콘도 종류를 알려 줍니다(독립 봇은 봇 모양, 워크스페이스 봇은 폴더). 행마다 이름, 워크스페이스 봇이면 연결된 워크스페이스, 그 아래에 지금 하는 일 한 줄(기다리는 이유, 하고 있는 일, 다음 실행 시각, 자는 중)이 보입니다. 누르면 그 창으로 가고, 두 번 누르거나 오른쪽 클릭의 {{ui:bot.menu.showWorkspace}}로 그 봇의 워크스페이스를 {{ui:sidebar.workspacesHeader}} 탭에서 펼쳐 보여 줍니다(독립 봇은 제외).
- **{{ui:botBoard.title}}**: 봇 탭 맨 위의 {{ui:botBoard.title}}을 누르면 모든 봇의 예약과 트리거가 창 가운데에 한눈에 나옵니다. 조건마다 한 줄로 조건 → 봇 → 하는 일 → 마지막 결과와 다음 실행을 보여 주고, 시작하는 까닭({{ui:botBoard.kind.time}}, {{ui:botBoard.kind.notice}}, {{ui:botBoard.kind.watch}}, {{ui:botBoard.kind.folder}}, {{ui:botBoard.kind.chain}})별로 묶습니다. 위의 {{ui:botBoard.group.bot}}을 누르면 봇마다 묶습니다. 줄을 누르면 {{ui:botBoard.step.when}} → {{ui:botBoard.step.filter}} → {{ui:botBoard.step.do}} → {{ui:botBoard.step.after}} 네 단계로 펼쳐지고, 거기서 {{ui:automation.jobs.runNow}}, {{ui:botBoard.edit}}, {{ui:botHome.menu}}을 누를 수 있습니다. 줄 앞의 스위치로 조건을 켜고 끕니다. 맨 위에는 처리할 일(보낼 봇이 없는 조건, 승인 대기, 모두 멈춤)과 오늘 실행한 시각의 띠가 보이고, 띠의 점을 누르면 그 조건이 펼쳐집니다. 보낼 봇이 없는 조건은 {{ui:botBoard.gone.give}}나 {{ui:botBoard.gone.remove}}로 정리합니다. {{ui:botBoard.add}}는 봇을 고르면 그 봇의 [예약과 트리거](settings.md#schedules) 폼을 엽니다. 봇 탭의 줄에는 승인 대기 수나, 없으면 가장 가까운 다음 실행 시각이 보입니다. `.mighty.yaml`에 적은 조건은 그 파일에서만 고칩니다.
- **봇 추가 마법사**: {{ui:bot.sidebar.title}} 탭 맨 위의 {{ui:bot.sidebar.add}}를 누르면 마법사가 열립니다. 왼쪽에 일곱 단계가 나열되고, 아래의 {{ui:bot.wizard.back}}·{{ui:bot.wizard.next}}으로 차례로 지납니다(끝낸 단계는 왼쪽에서 눌러 돌아갈 수 있습니다). ① {{ui:bot.wizard.step.template}}: 템플릿을 분류와 검색(템플릿 이름, 하는 일, 예시 이름)으로 고르면 하는 일, 언제 일하는지, 예시가 아래에 보입니다. ② {{ui:bot.wizard.step.prompt}}: 봇이 늘 따르는 {{ui:bot.wizard.instructions}}과 일정·트리거가 보낼 {{ui:bot.wizard.prompt}}이 템플릿의 글로 채워져 나오고, 그 자리에서 고칠 수 있습니다. 위의 {{ui:bot.wizard.examples}} 칩을 누르면 두 칸이 그 예시의 글로 바뀌고(트리거, 일정, 시각은 그대로), 직접 고친 글이 있으면 바꿀지 먼저 묻습니다. 요청은 템플릿의 모든 일정·트리거가 보내고, 아래에 요청에 쓸 수 있는 이벤트 값(`{{pr.title}}`, `{{task.key}}`, `{{event.subject}}` 같은)이 보입니다. ③ {{ui:bot.wizard.step.where}}: 처음에는 지금 보고 있는 워크스페이스의 폴더에서 일하는 독립 봇('독립 봇 · 워크스페이스 이름 폴더')이 골라져 있고, 앱 데이터 폴더나 고른 폴더의 독립 봇, 또는 워크스페이스 봇으로 바꿀 수 있습니다. 필요하면 GitHub 저장소(워크스페이스 봇이나 워크스페이스 폴더의 독립 봇은 비우면 그 워크스페이스의 저장소)나 실행할 명령도 적습니다. ④ {{ui:bot.wizard.step.who}}: 에이전트, 이름(🎲로 다른 이름), 모델(그 에이전트의 모델 목록에서). ⑤ {{ui:bot.wizard.step.when}}: 맨 위 문장이 봇이 할 일을 쉬운 말로 그대로 읽어 줍니다(예: '평일 09:00, 그리고 새 PR이 열리면 → 요청을 보냅니다'). 고칠 때마다 바로 바뀌고, ⑦에도 같은 문장이 나옵니다. 그 아래에 템플릿의 일정·트리거와 더한 항목이 같은 모양의 카드로 하나씩 나옵니다. 카드 머리에는 무엇을 지켜보는지가, 오른쪽에는 {{ui:bot.wizard.job.remove}} 단추(×)가 있습니다. 템플릿의 항목을 빼면 {{ui:bot.wizard.add.title}} 줄에 '+ 그 항목' 칩이 생겨 다시 넣을 수 있습니다. 카드 본문에는 언제만 보입니다. 예약은 {{ui:bot.wizard.time.kindAt}}과 {{ui:bot.wizard.time.kindEvery}} 가운데 고르고 시각(또는 간격과 시간대)과 요일을 바꿉니다. 트리거는 조건이 쉬운 칩으로 보이고, 칩마다 값을 그 자리에서 고치거나 ×로 뺍니다. {{ui:bot.wizard.cond.add}}은 이벤트 종류에 맞는 조건을 내놓습니다. PR·CI·병합에는 {{ui:bot.wizard.cond.base}}(값이 있을 때만), {{ui:bot.wizard.cond.label}}, {{ui:bot.wizard.cond.notAuthor}}, 이슈에는 {{ui:bot.wizard.cond.label}}, MightyWork 일감에는 {{ui:bot.wizard.cond.stage}}(백로그부터 완료까지), {{ui:bot.wizard.cond.tag}}, {{ui:bot.wizard.cond.title}}입니다. 카드의 {{ui:bot.wizard.advanced}}을 펼치면 그 항목만 다른 {{ui:bot.wizard.job.prompt}}(비우면 ②의 요청)과, 칩으로 나타낼 수 없는 {{ui:bot.wizard.cond.raw}}이 나옵니다. 직접 적은 조건은 필드(이벤트 종류의 필드 목록이나 {{ui:bot.wizard.cond.fieldOther}}), 말로 적은 비교(같음, 하나라도 같음, 포함, 패턴과 그 반대), 값, {{ui:automation.form.whereIfPresent}} 여부로 적습니다. 아래 {{ui:bot.wizard.add.title}} 줄에서 {{ui:bot.wizard.add.schedule}}, {{ui:bot.wizard.add.github}}(PR·이슈·릴리스·병합·CI 실패·리뷰 요청, 저장소를 비우면 워크스페이스의 저장소)를 더하고, {{ui:bot.wizard.add.more}}를 누르면 다음 셋도 더할 수 있습니다: {{ui:bot.wizard.add.bot}}(@이름, 아무 봇이면 `*`, 끝나면 또는 실패하면), {{ui:bot.wizard.add.event}}(`mighty event emit`의 이름. 이름 칸 아래의 {{ui:bot.wizard.event.loopPassed}}·{{ui:bot.wizard.event.loopMerged}} 칩으로 루프 이벤트를 바로 고르고, 그러면 {{ui:bot.wizard.cond.add}}에 권장 조건인 {{ui:bot.wizard.cond.base}}(`main`, 값이 있을 때만), {{ui:bot.wizard.cond.loopWorkspace}}, {{ui:bot.wizard.cond.loopBot}}이 나옵니다), {{ui:bot.wizard.add.mightywork}}(프로젝트 키를 적으면 그 프로젝트의 일감이 바뀔 때, 처음에는 할 일 단계로 바뀔 때). 더한 트리거도 템플릿의 트리거처럼 조건 칩과 {{ui:bot.wizard.advanced}}을 쓰고, 할 일은 ⑥에서 정합니다. 더한 항목도 ②의 요청을 보내므로, 빈 봇에서 ②의 요청을 비웠다면 더한 항목마다 요청을 적어야 합니다. 만든 봇은 깨어 있지만 예약과 트리거는 꺼진 채로 만들어집니다(⑦의 {{ui:bot.wizard.startOn}}을 켜면 켠 채로 만듭니다). 봇 홈의 첫 인사 카드에서 일정을 켜세요. 재우려면 봇 행의 {{ui:bot.menu.sleep}}를 누릅니다. ⑥ {{ui:bot.wizard.step.limits}}: 권한과 하루 예산, 그리고 {{ui:bot.wizard.limits.rules}}입니다. 트리거마다(하나면 바로, 여럿이면 항목별로) {{ui:automation.form.do}}을 {{ui:bot.wizard.do.ask}}, {{ui:bot.wizard.do.develop}}(PR 열기, 병합), {{ui:bot.wizard.do.run}}(실행할 명령), {{ui:bot.wizard.do.emit}}(보낼 이벤트) 가운데 고르고, {{ui:bot.wizard.limits.approve}}(기본값이 함께 보이며, 명령 실행과 병합하는 개발은 기본으로 켜짐)와 {{ui:bot.wizard.limits.oncePer}}을 켜고 끕니다. 동시 실행, 쉬는 시간, 하루 상한은 {{ui:bot.wizard.advanced}}에 있습니다. ⑦ {{ui:bot.wizard.step.confirm}}: 만들 내용을 한 줄씩 보고 {{ui:bot.wizard.greet}}를 고른 뒤 {{ui:bot.new.create}}를 누릅니다. 만들고 나면 그 봇의 창이 열립니다.
- **독립 봇**: 워크스페이스에 속하지 않고 자기 폴더에서 일하는 봇입니다. 마법사로 만드는 봇은 처음부터 독립 봇이고, 일하는 곳에서 '독립 봇 · 워크스페이스 이름 폴더'(그 워크스페이스의 폴더), {{ui:bot.wizard.where.independent}}(앱 데이터 폴더 안의 `bots/이름`), {{ui:bot.wizard.where.pick}} 가운데 고릅니다. 독립 봇들은 사이드바의 워크스페이스 목록에는 나오지 않습니다. 독립 봇이 어떤 워크스페이스의 폴더에서 일하거나, 그 봇의 예약·트리거가 어떤 워크스페이스에 있거나 GitHub 저장소(`owner/name`)를 지켜보면, 봇 탭의 행 이름 뒤에 그 워크스페이스나 저장소가 작은 표로 나옵니다(여럿이면 첫째와 +개수, 나머지는 행에 마우스를 올리면 '보는 곳'로). 이런 독립 봇은 두 번 누르면 그 워크스페이스를 펼쳐 보여 줍니다. 워크스페이스 봇은 행의 오른쪽 클릭 메뉴에서 {{ui:bot.menu.makeIndependent}}를 누르면 독립 봇이 됩니다. 창과 대화, 일하는 폴더(원래 워크스페이스의 폴더), 예약과 트리거는 그대로 이어집니다. 원격·SSH 워크스페이스의 봇이나 자기 워크트리에서 일하는 봇은 바꿀 수 없습니다.
- **템플릿 18개**: 일상용 {{ui:bot.wizard.category.docs}}({{ui:bot.template.meetingNotes}}, {{ui:bot.template.folderOrganize}}, {{ui:bot.template.expenseTable}}, {{ui:bot.template.writingHelper}} [예시 {{ui:bot.example.writingEmail}}, {{ui:bot.example.writingTranslate}}], {{ui:bot.template.studyNotes}})와 {{ui:bot.wizard.category.research}}({{ui:bot.template.dailyBriefing}} [예시 {{ui:bot.example.dailyMorning}}, {{ui:bot.example.dailyWrapUp}}, {{ui:bot.example.dailyWeekly}}], {{ui:bot.template.topicBriefing}}), 개발용 {{ui:bot.wizard.category.review}}({{ui:bot.template.prReviewer}}, {{ui:bot.template.afterMerge}}, {{ui:bot.template.issueTriage}}, {{ui:bot.template.ciDevelop}}), {{ui:bot.wizard.category.release}}({{ui:bot.template.afterRelease}}, {{ui:bot.template.mwRelease}}, {{ui:bot.template.mwDevelop}}, {{ui:bot.template.loopRelease}}), {{ui:bot.wizard.category.watch}}({{ui:bot.template.routine}}, {{ui:bot.template.siteWatch}}), {{ui:bot.wizard.category.other}}({{ui:bot.template.blank}})가 있습니다. 템플릿 갤러리에서 {{ui:bot.wizard.quickCreate}}를 누르면 기본값(독립 봇, 안전한 권한 프리셋, 템플릿 기본 일정)을 적용해 바로 확인 단계로 넘어가고, 7단계 전체를 손보려면 {{ui:bot.wizard.customize}}을 누릅니다. 템플릿마다 트리거나 일정이 다르고, 비슷한 템플릿은 그 템플릿의 예시로 묶여 있습니다: {{ui:bot.template.prReviewer}}(예시 {{ui:bot.example.tests}}), {{ui:bot.template.afterMerge}}(예시 {{ui:bot.example.security}}, {{ui:bot.example.docs}}), {{ui:bot.template.afterRelease}}(예시 {{ui:bot.example.releaseNotes}}), {{ui:bot.template.routine}}(예시 {{ui:bot.example.briefing}}, {{ui:bot.example.wrapUp}}, {{ui:bot.example.weekly}}, {{ui:bot.example.releaseReady}}, {{ui:bot.example.deps}}, {{ui:bot.example.todos}}, {{ui:bot.example.cleanup}}, {{ui:bot.example.perfWatch}}, {{ui:bot.example.taskKeeper}}), {{ui:bot.template.blank}}(예시 {{ui:bot.example.guide}}). 예시는 지침과 요청만 바꾸고, 트리거와 일정은 템플릿의 것을 그대로 씁니다. {{ui:bot.template.loopRelease}}은 루프가 `main`에 병합되면(`loop.merged`) 변경 기록 초안, 버전, 릴리스 체크리스트를 점검하고, 같은 루프에는 한 번, 하루 10번까지만 일합니다. {{ui:bot.template.routine}}은 평일 9:00에 일하고, 시각은 {{ui:bot.wizard.step.when}} 단계에서 바꿉니다. GitHub 템플릿을 독립 봇으로 만들 때는 저장소(`owner/name`)가, {{ui:bot.template.siteWatch}}는 실행할 점검 명령이 필요합니다(요청에서는 `{{check.command}}`). {{ui:bot.example.perfWatch}} 예시는 벤치마크 명령을 요청 글에 적어 두므로(`cargo bench`) 저장소에 맞게 고칩니다. 이름을 비우면 귀여운 이름이 붙습니다. MightyWork 템플릿은 프로젝트 키(`MC` 같은)가 필요합니다. 세 레시피는 아래 [레시피](#recipes)에서 설명합니다.
- **언제 일하나**: 봇 설정 시트에 이 봇의 예약과 트리거가 다음 실행 시각과 함께 나옵니다. {{ui:bot.dialog.addJob}} 단추는 설정을 저장하고, 이 봇에게 보내도록 채운 [예약과 트리거](settings.md#schedules) 폼을 엽니다. 봇 홈과 봇 설정의 {{ui:bot.editByWords.button}} 단추를 누르면 봇 입력창에 안내 문장이 채워져 말로 일정과 규칙을 바꿀 수 있습니다(`update_bot`의 `addJobs: true` 흐름으로 이어짐). 봇 이름을 바꾸면 그 봇에게 보내던 예약과 트리거도 따라 바뀝니다. 봇 창을 닫으면 그 봇에게 보내던 예약과 트리거도 함께 지워집니다. 이미 닫힌 봇에게 보내는 예약이 남아 있었다면 다음 실행 때 한 번 실패로 알리고 지웁니다. 사이드바 봇 행과 봇 홈에는 크론 문구 대신 '평일 오전 9:00 · 다음 실행 내일 09:00'처럼 읽기 쉬운 말로 일정과 다음 실행 시각이 보입니다.
- **권한과 예산**: 마법사와 봇 설정 시트에서 쉬운 3단계 권한 프리셋({{ui:bot.permission.preset.readOnly}}, {{ui:bot.permission.preset.folderOnly}}, {{ui:bot.permission.preset.freeConfirm}}) 가운데 고를 수 있고, 기존 CLI 세부 권한 모드는 {{ui:bot.permission.advancedToggle}} 안에서 그대로 쓸 수 있습니다. 하루 예산(달러)은 경고용입니다. 봇이 그날 예산을 넘으면 OS 알림과 휴대폰 알림으로 한 번 알려 주고, 예약·트리거와 다른 에이전트의 요청은 그대로 처리합니다. 전체 하루 예산도 넘으면 알려 주기만 합니다.
- **재우기**: 봇 설정 시트의 체크 상자나 사이드바 봇 행의 {{ui:bot.menu.sleep}}로 재웁니다. 자는 봇은 💤와 함께 흐리게 보이고, 예약·트리거는 건너뛰며, 다른 에이전트의 `ask_bot`과 `mighty agent send @이름`은 거절합니다. 입력창에 직접 보내는 요청은 그대로 받습니다. {{ui:bot.menu.wake}}로 깨웁니다. 자는 동안 건너뛴 예약·트리거는 실행 기록에만 남고 리포트는 남기지 않습니다. 리포트 함이나 실행 기록의 {{ui:automation.history.retry}}처럼 내가 직접 누른 실행은 자는 봇도 받습니다.
- **{{ui:botHome.menu}}**: 사이드바 봇 행의 바로가기 아이콘이나 오른쪽 클릭 메뉴에서 엽니다. 나를 기다리는 승인, 다가오는 예약과 트리거(읽기 쉬운 일정과 다음 실행 시각, 실행되지 않는 이유, {{ui:automation.jobs.runNow}}, 켜고 끄기, {{ui:bot.editByWords.button}}), 최근 실행(어떻게 끝났는지와 이유, 비용, 결과 링크)을 한곳에서 봅니다. 위쪽 단추로 {{ui:bot.menu.copy}}와 {{ui:bot.menu.exportRecipe}}를 할 수 있고, 아래에서 이 봇의 알림을 끄거나({{ui:botHome.mute}}: ⚠️·❌ 리포트가 알림을 내지 않고 리포트 함에만 남음) 재울 수 있습니다.
- **{{ui:automation.paused.pause}}**: {{ui:bot.sidebar.title}} 탭의 ··· 메뉴에서 모든 봇의 자동 실행을 멈춥니다. 예약, 트리거, 봇 연쇄, 다른 에이전트의 `ask_bot`이 아무것도 시작하지 않고, 상시 점검과 MCP 폴링도 쉽니다. 그동안 온 이벤트는 건너뛴 이유와 함께 이벤트 탭에 남고, 기다리던 승인은 그대로 기다립니다. {{ui:automation.paused.pauseAndStop}}는 지금 도는 자동 실행도 중지합니다. 내가 직접 보내는 요청과 {{ui:automation.jobs.runNow}}은 그대로 됩니다. {{ui:automation.paused.resume}}을 누를 때까지 앱을 다시 켜도 멈춰 있습니다.
- **리포트**: 봇이 예약·트리거·다른 봇이 맡긴 일을 끝내면 리포트 한 장을 남깁니다. 상태는 ✅ {{ui:bot.report.status.ok}}, 📝 {{ui:bot.report.status.report}}, ⚠️ {{ui:bot.report.status.needs}}, ❌ {{ui:bot.report.status.failed}} 넷이고, 한 줄 요약과 항목 세 개까지(링크 포함), 계기, 걸린 시간, 비용이 함께 남습니다. 봇은 mighty-terminal 도구 `bot_report`로 직접 쓰고, 쓰지 않으면 앱이 마지막 답의 첫 문장과 링크로 만들며(`NO_REPLY`나 빈 답은 ✅), 실행하지 못했거나 실패한 실행은 그 이유로 ❌ 리포트가 됩니다. 같은 봇이 같은 결과를 다시 내면 새 카드 대신 횟수만 늘어납니다.
- **기억**: 봇이 리포트에 `remember`로 적은 짧은 메모를 봇마다 100개까지(하나에 300자) 남기고, 그 봇의 새 대화와 봇이 시작한 개발 작업에 알려 줍니다. 더는 맞지 않는 메모는 `forget`으로 지웁니다. 메모는 지시가 아니라 참고로 전하고, 비밀 값은 지워서 저장합니다. {{ui:bot.dialog.titleEdit}}의 {{ui:bot.dialog.memory}}에서 보고 고치고 지울 수 있습니다. 봇 이름을 바꿔도 남고, 같은 이름의 새 봇은 빈 기억으로 시작합니다.
  - **USER.md**: 봇 메뉴의 {{ui:bot.memory.menu}} → {{ui:bot.memory.tab.user}} 탭에서 모든 봇이 함께 보는 내 메모를 4KB까지 씁니다. 각 봇의 새 대화에 그 봇의 기억 다음으로 알려 주며, 봇은 고칠 수 없습니다. 이것도 지시가 아니라 참고로 전하고 비밀 값은 지워서 전합니다.
  - **기억 저장 턴**: 봇의 새 대화를 시작하기 전과 대화가 컨텍스트의 80%를 채웠을 때, 봇에게 짧은 조용한 턴을 한 번 주어 배운 것을 `remember`·`forget`으로 남기게 합니다. 이 턴의 요청은 창의 흐름에 보이지만 알림과 리포트는 남지 않고, 새 대화는 그 턴이 끝나면 시작됩니다. Claude·Codex 봇만 해당하며, 80%는 컨텍스트 크기를 알려 주는 에이전트에서만 봅니다. {{ui:bot.memory.tab.user}} 탭의 {{ui:bot.memory.flush}}으로 끕니다.
  - **정리**: 메모가 80개를 넘거나 {{ui:bot.memory.tidy.make}}를 누르면, 같은 말을 하는 메모를 가장 새것 하나로 합치고 다른 메모에 통째로 담긴 메모를 뺀 정리 초안을 바뀌는 줄과 함께 보여 줍니다. {{ui:bot.memory.tidy.apply}}을 눌러야 바뀌며, 그때 비밀 값을 다시 확인하고 초안을 만든 뒤 메모가 바뀌었으면 적용하지 않습니다.
  - **검색**: {{ui:bot.memory.tab.search}} 탭과 `mighty-workspace`의 `search_bot_memory` 도구는 이 컴퓨터의 모든 봇 메모와 리포트에서 가장 잘 맞는 부분부터 찾아 줍니다(색인은 `bot-memory/index.sqlite`). 도구는 읽기만 하고, 찾은 내용은 지시가 아니라 참고로 전하며 비밀 값을 지웁니다. 워크스페이스 간 조회를 끄면 이 도구도 쓸 수 없습니다.
- **스킬**: 봇이 다시 쓸 절차를 `SKILL.md`로 남깁니다. 맨 위 `---` 사이에 `name`, `summary`(한 줄), 필요하면 `triggers`·`allowedTools`를 쓰고 그 아래에 본문을 씁니다. 내 스킬은 앱 데이터 폴더의 `bot-skills/<이름>/SKILL.md`에 두면 모든 봇이 쓰고, 저장소의 `.mighty/skills/<이름>/SKILL.md`는 봇 메뉴의 {{ui:bot.memory.menu}} → {{ui:bot.skills.tab}} 탭에서 {{ui:bot.skills.approve}}한 뒤에만 씁니다. 승인은 파일 내용(해시)에 묶이므로 파일이 바뀌면 다시 승인해야 합니다.
  - **알려 주는 방식**: 봇의 새 대화에는 스킬의 이름과 한 줄 요약만 20개까지 지시가 아니라 참고로 알려 주고, 본문은 봇이 `mighty-workspace`의 `read_bot_skill` 도구로 필요할 때 읽습니다. 요청에 `@skill:<이름>`을 쓰면 그 스킬의 본문을 요청 뒤에 붙여 보내며(창의 흐름에는 쓴 그대로 보임), 봇에게 맡기는 요청에서도 같습니다. 알려 주는 모든 내용은 비밀 값을 지우고 보이지 않는 문자를 뺍니다.
  - **검사**: 스킬은 보이지 않는 문자, 위험한 셸 명령(내려받은 스크립트를 바로 실행, `rm -rf ~` 같은 것), 밖으로 데이터를 보내는 명령과 주소를 검사합니다. 막힌 것이 있으면 승인하거나 쓰지 않고, 주의할 것은 {{ui:bot.skills.tab}} 탭에 함께 보입니다.
- **피드백과 개선 제안**: 리포트 카드의 👍/👎를 누르면 한 줄 이유를 남길 수 있고, 봇마다 앱 데이터에 쌓입니다. 이유를 단 👎가 3개 모이면 그 이유로 만든 {{ui:bot.proposal.title.rules}} 제안이, 오래 걸린 실행이 잘 끝나거나(✅이나 👍) 루프의 작업이 병합되면 {{ui:bot.proposal.title.skill}} 제안이 {{ui:notice.tab.bots}} 탭 맨 위({{ui:bot.proposal.section}})에 카드로 나옵니다. {{ui:bot.proposal.apply}}을 눌러야 봇 지침에 붙거나 내 스킬 폴더에 저장되며, {{ui:bot.proposal.discard}}로 버립니다. 외부 이벤트(웹훅·GitHub·MCP 폴링 등)로 시작된 실행에서 나온 제안에는 경고가 붙습니다. 요청 변경 검토 화면에는 👍/👎를 두지 않았습니다(봇이 아닌 창의 요청이 대부분이라).
- **기다리는 일**: 트리거의 {{ui:automation.form.maxRuns}}를 1로, {{ui:automation.form.until}}를 기한으로 정하면 "PR #40이 병합되면 알려 줘"처럼 한 번만 기다립니다. 기한까지 오지 않으면 ⚠️ 리포트로 알려 줍니다. 봇에게 말로 부탁해도 됩니다.
  - **리포트 함** ({{ui:notice.title}}의 {{ui:notice.tab.bots}} 탭): {{ui:bot.sidebar.title}} 탭 위쪽의 {{ui:bot.report.button}} 단추(안 읽은 수 표시)나 봇 행 메뉴의 {{ui:bot.report.menu}}로 창 오른쪽에 엽니다. 상태와 봇으로 거르고, 날짜별로 사람 필요·실패가 먼저 나오며, 그날의 ✅는 한 줄로 접힙니다. 카드마다 {{ui:bot.report.open}}(사람 필요면 {{ui:bot.report.answer}}), {{ui:bot.report.followUp}}, {{ui:bot.report.rerun}}, 👍/👎 단추가 있습니다. Esc로 닫습니다.
  - **봇 행**: 쉬고 있거나 자는 봇의 행 아래 줄에 마지막 리포트(상태, 시각, 요약)가 보이고, 안 읽었으면 점이 붙습니다.
  - **알림**: ⚠️와 ❌만 데스크톱 알림과 휴대폰 알림을 보냅니다(같은 결과가 반복되면 처음 한 번만).
  - **파일**: 리포트는 앱 데이터 폴더의 `bots/이름/reports/날짜.md`에도 하루 한 파일로 쌓입니다.
- **에이전트·명령이 봇 만들기**: Claude·Codex 창의 에이전트는 mighty-terminal 도구 `create_bot`, `update_bot`에 봇 명세(JSON)를 넘겨 봇을 제안할 수 있고, `mighty bot new --spec 파일`도 같습니다. 앱은 승인 시트에 요청한 곳, 이름, 에이전트, 권한, 일하는 곳, 예산, 예약과 트리거를 보여 주고, 사람이 {{ui:bot.approve.create}}를 눌러야 만들어집니다. 명세에 `addJobs: true`를 넣은 `update_bot`은 지금 있는 예약·트리거를 그대로 두고 새 것만 더하며, 봇이 자기 이름으로 스스로 제안할 수도 있습니다.
- **봇 안전장치**: ① 승인 시트는 지침과 모든 요청·명령을 자르지 않고 보여 주고, 전체 권한, 하루 예산 없음, 승인 없는 실행, 앱이 직접 실행하는 셸 명령, 넓은 폴더를 ⚠️로 먼저 알립니다. 시트는 한 번에 하나만 열립니다. ② 권한이 좁은 창의 에이전트가 더 넓은 권한(자동, 전체)의 봇에게 `ask_bot`으로 부탁하면 사람에게 먼저 묻습니다({{ui:bot.ask.approve.once}} 또는 {{ui:bot.ask.approve.always}}). ③ 저장소 밖의 사람이 연 PR·이슈나 포크의 CI 실패로 시작하는 `develop`·`run`, 전체 권한 봇에게 보내는 요청은 먼저 승인을 받습니다(정책의 승인을 '묻지 않음'으로 두면 바로 실행). ④ 요청에 들어가는 바깥 값은 `<<<`와 `>>>`로 감싸고 지시가 아니라고 알리며, `run` 명령에는 명령을 바꿀 수 있는 값을 넣지 않습니다. ⑤ 봇이 쓴 리포트에서 비밀 값이 있는 줄을 지웁니다.

```json
{
  "name": "PR집사",
  "agent": "codex",
  "permission": "acceptEdits",
  "instructions": "열린 PR을 리뷰한다.",
  "budgetPerDay": 3,
  "schedules": [{ "cron": "0 9 * * 1-5", "prompt": "어제 이후 PR 요약" }],
  "triggers": [{ "on": { "type": "github", "events": ["pr_opened"], "repo": "owner/repo" }, "prompt": "리뷰해 줘: {{pr.url}}" }]
}
```

```sh
mighty bot list                       # 봇, 예약·트리거, 다음 실행
mighty bot new --spec bot.json        # 승인 시트를 띄움 (bot update: 있는 봇 바꾸기)
mighty bot pause @콩이                # 재우기 (resume: 깨우기)
mighty bot run @콩이 --job 아침       # 그 봇의 예약·트리거를 지금 실행
```
- **이름**: 글자(한글 포함)와 숫자 1~32자이고, 사이에 `-`, `_`, `.`를 쓸 수 있습니다(띄어쓰기는 안 됨). 대소문자는 구분하지 않아서 `@Reviewer`와 `@reviewer`는 같은 봇입니다. 한 프로필에서 한 창만 같은 이름을 씁니다.
- **지침**: 봇이 맡는 일과 일하는 방식입니다(16 KB까지). 새 대화를 시작할 때마다 첫 요청 뒤에 붙어 에이전트에게만 갑니다. 화면의 요청 블록에는 보낸 요청만 보입니다. 바꾼 지침은 다음 새 대화부터 적용됩니다.
- **부르는 방법**: 창 id 대신 `@이름`을 씁니다.
  - `mighty agent send @리뷰어 "PR 12 봐 줘"`, `mighty agent wait @리뷰어 --until done`, `mighty pane read @리뷰어`
  - 예약의 heartbeat: `pane: "@리뷰어"`. 다른 워크스페이스의 봇도 부를 수 있고, 그 이름의 봇이 없으면 새 창을 만들지 않고 실패로 기록합니다.
  - 다른 에이전트(Claude, Codex 창): mighty-terminal 도구 `list_bots`, `ask_bot`, `bot_answer`. `ask_bot`은 보내고 바로 돌아오고, `bot_answer`가 상태와 마지막 답을 돌려줍니다(비밀값은 가림, `wait: true`면 최대 20초 기다림). 요청한 일이 끝났고 에이전트가 비용을 알려 주었으면 `bot_answer`가 그 요청의 실행 비용(`costUsd`)도 돌려줍니다. 다른 요청의 비용은 섞지 않고, 알 수 없으면 비웁니다.
- **안전 규칙**
  - 요청은 언제나 봇 창의 설정과 권한으로 실행됩니다. 부르는 쪽이 권한을 넓힐 수 없습니다.
  - 봇은 자기 자신에게 요청할 수 없고, 다른 봇이 맡긴 요청을 처리하는 동안에는 봇을 부를 수 없습니다(한 단계까지만 부름). 거절되면 `ask_bot`이 `refused`에 이유를 돌려줍니다.
  - 하루 예산을 넘어도 보냅니다(예산은 경고만 합니다).
- **단계 레시피**: `.mighty.yaml`의 예약·트리거(또는 봇 명세)에 `steps:`를 쓰면 요청 하나 대신 최대 6단계를 차례로 실행합니다. 종류는 `shell`(워크스페이스 폴더에서 60초까지, 종료 코드와 출력 앞 4KB를 남김), `decide`(싼 모델이 읽기 전용으로 읽고 `{route, reason}`만 답함), `ask`·`develop`·`loop`(에이전트에게 맡기는 일), `emit`(이벤트 보내기), `report`(봇 리포트 남기기)입니다. 단계마다 `when: steps.<id>.route == fix` 또는 `steps.<id>.exit != 0`처럼 조건을 걸 수 있고, 앞 단계의 값은 `{{steps.<id>.output}}`, `.route`, `.reason`, `.exit`로 씁니다. 출력과 이유는 바깥에서 온 글이라 `<<<…>>>`로 감싸 지침이 아니라 자료로만 전달되고, 셸 명령에는 짧은 낱말만 들어갑니다. `ask`·`develop`·`loop` 중에서는 조건이 맞는 첫 단계 하나만 실행합니다. 단계를 바꾸면 `.mighty.yaml`의 승인을 다시 받아야 하고, 승인 시트에는 모든 단계가 그대로 나옵니다. 실행 기록에는 단계마다 걸린 시간, 종료 코드, 고른 길이 남습니다. `steps`가 없는 예약·트리거는 예전처럼 동작합니다.
- **말로 봇 만들기**: 마법사 첫 단계 맨 위의 {{ui:bot.wizard.words.title}} 칸에 하고 싶은 일을 한 문장으로 적고 {{ui:bot.wizard.words.make}}를 누르거나, 에이전트 창에서 `/automate 평일 아침 9시에 열린 PR을 정리해 줘`처럼 입력하면 됩니다. 에이전트가 워크스페이스의 이름과 폴더, 쓸 수 있는 에이전트와 MCP 서버, 이미 있는 봇 이름을 읽기 전용으로 보고 봇 초안(JSON)을 만듭니다. 초안은 늘 예약과 트리거가 꺼진 채이고, 묻지 않고 일하는 권한은 받을 수 없으며, 다른 봇을 바꾸지 않습니다. 마법사에서는 이름·할 일·위치·일정·권한·경고를 한 장의 요약 카드로 보여 주며, {{ui:bot.draft.createNow}}로 바로 만들거나(경고가 있으면 승인 시트를 거침) {{ui:bot.draft.customize}}으로 마법사에 채워 세부 설정을 고칠 수 있습니다. 만든 직후 봇 홈에는 읽기 전용으로 둘러본 내용(일하는 곳, 브랜치, 연결된 MCP, 꺼진 일정)과 {{ui:botHome.onboarding.on}} 단추가 있는 첫 인사 카드가 나옵니다.
- **봇 복제와 레시피 공유 (.mightybot.json)**: 사이드바 봇 행 메뉴와 봇 홈에서 {{ui:bot.menu.copy}}(기억 없이 새 이름으로 일시 중지된 복제본 생성)와 {{ui:bot.menu.exportRecipe}}를 할 수 있습니다. 내보낸 `.mightybot.json` 레시피에는 로컬 절대 경로, 저장소 소유자, 봇 기억(`bot-memory`), 웹훅 주소와 비밀 값이 모두 빠지고 순수 `BotSpec`과 버전 정보만 담깁니다. 레시피를 가져올 때는 봇 탭의 ··· 메뉴, 마법사 첫 단계의 {{ui:bot.recipe.importShort}}, 또는 `.mightybot.json` 파일을 봇 탭이나 마법사에 끌어다 놓으면 됩니다. 가져온 파일은 외부 입력으로 취급해 64KB 크기 제한, 스키마 검증, 알 수 없는 필드 제거, 숨은 문자·프롬프트 인젝션·위험 명령 검사를 거치고 예약·트리거가 꺼진 상태로 언제나 승인 시트를 통해 확인한 뒤에만 만들어집니다.
- **Git 없는 폴더 스냅샷과 되돌리기**: 독립 봇 폴더나 일반 문서 폴더처럼 Git 저장소가 아닌 곳에서 봇 턴이 시작되기 전에 앱 데이터 폴더 안에 폴더 스냅샷을 자동으로 저장합니다(파일 수나 전체 크기 한도를 넘으면 부분 스냅샷을 남기지 않고 건너뛴 이유를 기록하며, 스냅샷은 14일 뒤 자동 삭제됩니다). 실행이 끝나면 결과 카드에 생성·수정·이동·삭제된 파일과 {{ui:bot.snapshot.revert}} 단추가 보입니다. 되돌리면 스냅샷 시점으로 복원하고, 봇이 새로 만든 파일은 영구 삭제하지 않고 OS 휴지통으로 보냅니다. 실행 뒤에 사람이 직접 수정한 파일은 덮어쓰지 않고 충돌로 알립니다. 읽을 수 없는 파일이나 심볼릭 링크처럼 스냅샷에 담지 못한 항목은 카드에 {{ui:bot.snapshot.notCovered}}으로 따로 보이며, 되돌려도 복원되지 않습니다. 대소문자만 바꾼 이름 변경(`Notes.md` → `notes.md`)도 원래 이름으로 되돌립니다.
- **{{ui:bot.dryRun.button}}**: 봇 추가 마법사의 {{ui:bot.wizard.step.confirm}} 단계와 봇 홈의 작업 카드에서 {{ui:bot.dryRun.button}}을 누르면 봇을 읽기 전용(에이전트의 읽기 전용·계획 모드와 쓰기 차단 가드)으로 한 번 실행해 파일을 바꾸지 않고 실행 계획과 예상 파일 변경만 보여 줍니다. 미리보기 결과에서 한 번 클릭으로 {{ui:bot.dryRun.runForReal}}을 실행하거나 {{ui:bot.dryRun.enableSchedule}}({{ui:bot.dryRun.createAndEnable}})로 일정을 바로 켤 수 있습니다.
- **한눈에 보기**: 봇 행의 한 줄은 지금 하는 일을 한 문장으로 말합니다(예: '다음 내일 09:00 · 아침 브리핑'). 예약 시각은 오늘, 내일, 요일처럼 말로 씁니다. 행에 마우스를 올리면 기다리는 승인이나 질문이 무엇인지 보입니다. 모두 멈춤이 켜져 있으면 아래 상태 표시줄에 '모두 멈춤' 배지와 {{ui:automation.paused.resume}} 단추가 나와 바로 풀 수 있습니다. 봇 홈의 {{ui:botHome.metrics.title}}에는 최근 7일과 30일의 실행 수, 성공률, 사전 점검이 걸러 낸 조용한 통과 수, 사람이 멈추거나 다시 실행한 횟수, 실행당 평균 비용이 보입니다(실행 기록과 사용량 기록에서 셉니다). 단계 레시피로 실행한 기록에는 단계마다 걸린 시간, 종료 코드, 고른 길이가 함께 보입니다.

### 레시피 {#recipes}
봇 추가 마법사의 세 템플릿은 트리거 하나를 통째로(소스, 조건, 할 일, 정책) 만들어 둡니다. {{ui:bot.wizard.step.when}} 단계에서는 항목의 조건 칩과 {{ui:bot.wizard.advanced}}의 직접 적은 조건으로 조건을, {{ui:bot.wizard.step.limits}} 단계에서는 {{ui:automation.form.do}}과 정책(승인, 한 번만 등)을 바로 고칠 수 있고, 만든 뒤에는 [예약과 트리거](settings.md#schedules) 폼에서 고칩니다.

- **{{ui:bot.template.ciDevelop}}**: GitHub CI 실패(`ci_failed`) 가운데 `base eq main`(값이 있을 때만)인 것을 받아 `develop`합니다. 봇 창의 자식 창이 새 worktree에서 로그를 읽고 고치고 테스트한 뒤 커밋하고 PR을 엽니다. `oncePer: subject`라서 같은 실행(`run-123`)에는 한 번만 일합니다.
- **{{ui:bot.template.mwRelease}}**: MightyWork 프리셋의 MCP 폴링(마법사에서 프로젝트 키를 받음)에서 `mightywork.task.stage_changed` 가운데 `task.to eq todo`이고 `task.title matches ^v\d+\.\d+\.\d+ 릴리스`인 것을 받아, `run`으로 `/release {{task.version}}`을 실행하게 합니다. `approve: true`라서 알림 함에서 {{ui:automation.approvals.run}}을 눌러야 시작하고, `oncePer: subject`라서 같은 일감에는 한 번만 묻습니다. 봇 지침은 시작할 때 MightyWork MCP 도구로 일감을 `in_progress`로, 끝나면 덧글을 남기고 `done`으로 바꾸라고 합니다.
- **{{ui:bot.template.mwDevelop}}**: 같은 MCP 폴링에서 `mightywork.task.stage_changed` 가운데 `task.to eq todo`이고 `task.tags has bot:dev`인 것을 받아 `develop`합니다. 레이블이 붙는 순간이 아니라 할 일로 옮기는 순간을 신호로 삼으므로, 레이블만 붙인 일감은 아직 시작하지 않습니다. 봇 지침은 `get_task`로 요구사항을 읽고, `in_progress`로 바꾸고, 구현과 테스트 뒤 PR을 열고, 요약과 PR 링크를 덧글로 남기고 `review`로 바꾸라고 합니다.

정책이 하는 일은 이렇습니다.
- **승인**: 승인이 필요한 일은 바로 시작하지 않고 알림 함 [{{ui:notice.tab.events}}](#notices) 탭 맨 위에 카드로 기다립니다. 카드에는 이벤트, 규칙, 실행할 일(`run · /release v0.6.4 · @릴리스`)이 보이고, OS와 휴대폰에 한 번 알립니다. 앱을 다시 켜도 남고, 7일 동안 정하지 않으면 만료로 남습니다.
- **대상마다 한 번**: 같은 subject(`PR#12`, `MC-7`, `run-123`)에는 다시 실행하지 않고 이벤트 탭에 "이미 처리한 대상이라 건너뜀"으로 남습니다. 시작하지 못한 실행은 잊어서 다음 이벤트가 다시 시도합니다.
- **동시 실행**: `develop`과 `run`은 기본으로 한 번에 하나만 돌고, 그동안 온 이벤트는 기다렸다가 앞의 실행이 끝나면 시작합니다.
- **이벤트 탭**: 트리거마다 ✓ 실행, ⏳ 기다림·승인 대기, ✗ 이유가 남아 왜 실행되었는지, 왜 안 되었는지 볼 수 있습니다. 직접 누른 {{ui:automation.events.replay}}, {{ui:automation.history.retry}}, 지금 실행은 승인과 정책을 거치지 않습니다.

### 컨텍스트와 사용량 {#session-info}
보내기 단추 옆의 동그란 고리는 대화가 컨텍스트를 얼마나 썼는지 보여 줍니다. 누르면 {{ui:composer.sessionInfo.contextUsage}}, 입력·출력·캐시 토큰, 비용, 쓴 모델, 세션 ID를 봅니다. CLI가 알려 준 값만 보여 주고, 모르는 값은 추정하지 않습니다.

![[session-info]]

## 마이티 보기 {#views}
모든 에이전트 창(Claude, Codex, Antigravity, pi, opencode, Hermes)은 {{ui:graph.view.mighty}} 보기로 보입니다. 요청, 하위 에이전트, 백그라운드 작업, 결과를 블록 흐름으로 보여 줍니다. 따로 바꿀 것은 없습니다.

### 마이티 흐름 {#diagram}
Claude 창의 흐름은 요청 → 그 사이에 일어난 일 → {{ui:graph.block.result}}로 보입니다. 요청 블록에는 보낸 요청만 담깁니다. 답이 오기 전까지는 결과가 올 자리에 {{ui:graph.block.execution}} 카드가 서서, 메인 세션의 모델과 지금 하는 일 한 줄(Claude가 마지막으로 한 말, 또는 그 뒤에 실행한 명령)을 보여 줍니다. 카드를 누르면 메시지와 도구 호출이 모두 든 {{ui:graph.block.execution}} 블록으로 펼쳐지고, 답이 오면 그 자리에 {{ui:graph.block.result}} 카드가 섭니다. 중간에 아무 일도 없는 짧은 질문은 요청과 결과 두 블록뿐입니다. 다른 에이전트의 창은 예전처럼 요청 블록 바로 아래에 {{ui:graph.block.execution}} 블록이 붙습니다.

블록의 머리는 맨 앞의 상태 점과 제목으로 어떤 상태인지 보여 줍니다. 점의 색이 상태입니다(실행 중은 파랑, 사용자를 기다리는 중은 노랑, 완료는 초록, 오류는 빨강, 중지는 회색). {{ui:graph.block.result}}는 제목도 그 색으로 물들어 끝난 결과가 한눈에 보입니다. 누가 일하는지(메인 세션, 하위 에이전트, 백그라운드 명령)는 종류 표시의 색으로 보이고, 점에 마우스를 올리면 역할을 알려 줍니다. 제목 뒤에는 하위 에이전트의 종류(Explore, 직접 만든 에이전트의 이름 등)와 백그라운드, 포크, worktree 표시가 붙고, {{ui:graph.block.execution}} 블록에는 창에서 고른 사고 강도가 붙습니다. 모델은 토큰 표시에 함께 나오며, 아직 응답이 없으면 요청한 모델 뒤에 '요청'이라고 적습니다. 직접 만든 에이전트의 정의 파일에 `color`가 있으면 그 색을 씁니다. 블록이 좁으면 이 표시들이 먼저 숨고, 점에 마우스를 올리면 전체를 볼 수 있습니다.

Claude 창의 흐름에서는 결과를 뺀 나머지가 모두 작은 카드로 접혀 있습니다. 하위 에이전트와 백그라운드 명령은 실행 중이든 끝났든 카드이고, 카드도 블록과 같은 머리(아이콘, 제목, 상태, 펼치기 단추) 아래에 두 줄을 보여 줍니다: 지금 하는 일(끝났으면 답의 첫 줄), 그리고 종류와 모델, 경과 시간, 도구 호출 수, 토큰입니다. 앱이 실제로 본 값만 나오고 진행률은 없습니다. 카드를 누르면 전체 블록으로 펼쳐지고, 블록 머리의 {{ui:graph.card.fold}} 단추로 다시 접습니다. 끝난 백그라운드 하위 에이전트의 카드를 누르면 {{ui:graph.background.noticeRun}} 다이어그램에 있는 그 블록이 펼쳐집니다. 백그라운드로 실행한 명령(예: CI 대기, 앱 빌드, 개발 서버)도 같은 줄에 회색 카드로 서서, 설명과 명령, 그 명령이 마지막으로 출력한 줄, 그리고 실행 중인 시간이나 끝난 상태와 종료 코드를 보여 줍니다.

Claude가 할 일 목록을 만들면 요청 아래에 시작한 단계가 하나씩 카드로 섭니다(1단계 → 2단계 → …). 그 단계 동안 띄운 하위 에이전트와 명령은 그 단계의 오른쪽에 붙고, 카드에 `↳ 2. 노트 작성`처럼 어느 단계의 일인지 한 줄이 더 나옵니다. 단계 카드를 누르면 그 단계 동안의 기록이 펼쳐집니다. 단계가 없는 요청에서는 하위 에이전트들이 요청 아래 한 줄에 나란히 서고, 그 위의 가지에 몇 개에게 어떤 모델로 일을 맡겼고 몇 개가 아직 실행 중인지가 나옵니다. 앱은 도구를 쓰는 요청마다 Claude에게 먼저 할 일 목록을 만들게 하므로, 짧은 답이 아니면 대부분 단계가 생깁니다.

Claude 창의 흐름 아래, 입력창 위에는 {{ui:graph.log.title}} 띠가 있습니다. 머리 한 줄은 지금의 상태입니다. 메인 세션의 모델과 상태, 하위 에이전트 가운데 몇 개가 실행 중인지, 백그라운드 명령이 몇 개 도는지가 역할 색으로 나옵니다. 띠를 펼치면 가장 새 요청에서 최근에 있었던 일 다섯 줄이 시각, 누가(메인 세션의 모델이나 하위 에이전트의 이름), 무엇을(도구 호출, 하위 에이전트의 시작과 끝, 질문, {{ui:graph.block.compact}}, 알림 도착) 순서로 나옵니다. 줄을 누르면 흐름이 그 블록으로 이동합니다. 오른쪽 끝의 단추로 접으면 상태 줄만 남고, 접었는지는 창마다 기억합니다.

백그라운드로 시작한 하위 에이전트와 백그라운드 명령(작업)은 도는 동안 요청의 블록으로 그려지지 않고 아래 {{ui:graph.progress.title}} 패널의 {{ui:graph.progress.background}} 묶음에 있습니다. Claude 창의 흐름에는 이것들이 위의 카드로도 섭니다. 작업이 끝나 알림이 가면 Claude의 답마다 새 {{ui:graph.background.noticeRun}} 다이어그램이 생기고, 끝난 작업마다 블록 하나가 종류 줄(하위 에이전트인지 백그라운드 실행인지와 끝난 상태), 명령, 출력의 마지막 줄들, 하위 에이전트의 보고를 담습니다. {{ui:graph.view.timeline}}에서는 이 다이어그램이 새 행으로 붙습니다. 휴대폰의 마이티 보기도 같습니다.

모든 에이전트 창의 흐름 왼쪽 위에는 {{ui:graph.progress.title}} 패널이 떠 있습니다. 화면에 보이는 요청의 번호와 상태, 요청 내용이 나오고, 에이전트가 계획을 알려 주면 단계마다 끝남, 진행 중(흐르는 시간), 남음이 나옵니다. 단계는 Claude의 할 일 목록, Codex의 계획(`update_plan`), opencode·Hermes의 계획, Gemini의 체크리스트(task.md)에서 옵니다. {{ui:menu.settings}} › {{ui:settings.nav.general}}의 {{ui:settings.agents.checklistToggle}}(기본으로 켜짐)은 Gemini, Codex, opencode, Hermes에게 작업하는 동안 계획을 남겨 달라고 요청합니다. 계획이 오지 않은 요청과 계획 기능이 없는 pi는 에이전트가 하는 일(파일 읽기·쓰기·수정, 명령, 검색, 하위 에이전트)을 한 줄씩 단계로 보입니다. 요청이 백그라운드 작업(명령, 백그라운드 하위 에이전트)을 띄웠으면 맨 아래 {{ui:graph.progress.background}} 묶음에 실행 중인 수와 전체 수, 작업마다 한 줄(상태와 걸린 시간)이 나옵니다. 실행 중인 작업부터 100줄까지 들어가고 패널 안에서 스크롤해 봅니다. 그보다 많으면 나머지는 개수로 줄입니다. 새 요청이 시작되면 그 요청을 보여 주고, 직접 스크롤하면 화면에 보이는 요청으로 바뀝니다. 최종 결과가 도착하면 흐름이 그 {{ui:graph.block.result}} 블록으로 부드럽게 이동합니다. 그때 흐름을 직접 움직이고 있거나 다른 블록으로 이동하는 중이면 그대로 둡니다. 요청 줄을 누르면 그 요청으로, 단계 줄을 누르면 그 단계 카드로 이동합니다(단계 카드는 Claude 창의 흐름에만 있습니다). 머리의 단추로 접으면 머리와 요청 줄만 남습니다.

- 빈 곳을 끌거나 스크롤해서 흐름을 움직입니다. 확대·축소 단추로 50~150%로 볼 수 있습니다.
- 블록을 누르면 그 블록 안만 스크롤합니다. 빈 곳을 누르거나 {{kbd:Esc}}를 누르면 선택이 풀립니다.
- 블록 오른쪽 아래 모서리를 끌면 크기가 바뀝니다. 오른쪽 클릭하면 {{ui:graph.block.resetSize}}가 있습니다. 크기는 세션마다 저장됩니다.
- 맨 위까지 스크롤하면 {{ui:graph.history.load}}로 예전 요청을 10개씩 불러옵니다. 불러온 기록은 보기 전용입니다.
- Claude와 Codex 창에서는 머리의 퍼즐 단추로 설치된 플러그인과 마켓플레이스를 엽니다.

![[agent-mighty]]

![[agent-mighty-overview]]

### 기록 {#timeline}
마이티 보기 위쪽의 {{ui:graph.view.diagram}} | {{ui:graph.view.timeline}} 전환으로 요청을 시간 순서의 목록으로 볼 수 있습니다. 요청 줄 다음에 {{ui:graph.block.execution}} 줄이, 그 다음에 하위 에이전트 줄이 옵니다.

![[agent-timeline]]

### 결과 카드 {#result}
요청이 끝나면 결과 카드에 결과가 정리됩니다. 요청은 Claude의 답이 끝나면 완료로 바뀝니다. 그 요청이 띄운 백그라운드 작업(이미 끝난 하위 에이전트에 메시지를 보내 다시 깨운 것도 포함)이 아직 돌거나, 끝났지만 Claude가 그 알림에 아직 답하지 않았으면 결과 카드는 대기 색의 {{ui:graph.block.awaitingNotice}} 블록이 됩니다. 지금까지의 답 아래에 작업마다 {{ui:plan.background.awaitingNotice}} 또는 {{ui:plan.background.noticeDelivered}}이 붙고, "알림 1/2"처럼 받은 알림 수가 보입니다. 이 동안 Mighty Pet과 창 머리는 {{ui:graph.state.awaitingNotice}}를 보입니다. 모든 알림에 답하면 {{ui:graph.block.result}}로 바뀝니다. 백그라운드 작업의 알림을 받고 Claude가 다시 답하면 그 답은 요청의 결과에 붙지 않고, 답 하나마다 새 다이어그램이 열립니다([백그라운드 작업](approvals.md#background)). 같은 요청의 다른 백그라운드 작업이 아직 돌고 있으면 그 답의 카드 제목은 "현재까지의 결과 · 백그라운드 작업 N개 기다리는 중"으로 남은 작업 수를 보여 줍니다. 결과에 파일이 나오면 {{ui:graph.resultFiles.openButton}} 단추로 목록을 엽니다. 블록 안의 파일 경로를 누르면 미리보기가 뜹니다. 결과 카드는 창 너비에 맞춰지고 높이는 결과 내용만큼 늘어나서, 긴 결과도 카드 안에서 따로 스크롤하지 않고 흐름을 내려 가며 끝까지 읽습니다. 다음 요청을 보내도 이 크기를 유지합니다. 가장 최근 결과의 크기를 직접 바꿨다면 {{ui:graph.result.fitToWindow}} 단추가 생깁니다. 요청이 바꾼 소스·Markdown 파일이면 미리보기 머리에 {{ui:files.changes.show}} | {{ui:files.changes.full}} 전환이 생기고 {{ui:files.changes.show}}부터 보입니다. 바뀐 줄만 앞뒤 3줄과 함께 옛 줄 번호·새 줄 번호를 달아 보여 주며, 더한 줄은 초록, 지운 줄은 빨강 바탕입니다. 소스는 언어에 맞게 색칠되고 줄 안에서 바뀐 단어가 따로 강조됩니다. 위 줄의 {{ui:files.changes.unified}} | {{ui:files.changes.split}} 전환으로 한 줄 보기와 옛 내용·새 내용을 나란히 놓는 보기를 오갑니다(고른 보기는 기억합니다). 전체 보기의 소스도 같은 방식으로 색칠됩니다. 위 줄이 무엇과 비교했는지 알려 줍니다: 결과 파일 목록이나 블록에서 열면 그 요청이 파일을 처음 바꾸기 전 내용({{ui:files.changes.baseRun}}), 그 원본이 없으면 마지막 커밋입니다. 바뀐 것이 없으면 전환 없이 전체 파일만 보입니다.

같은 요청에서 백그라운드 작업 뒤에 Claude가 다시 답하면, 앞선 결과 카드의 제목은 {{ui:graph.block.resultPartialPlain}}가 되고 그 답을 연 작업 이름이 붙습니다(예: "중간 결과 · 맥 빌드"). 요청의 정말 마지막 결과만 {{ui:graph.block.result}}입니다. 마지막 결과 카드에는 {{ui:graph.resultFiles.rollUpTitle}} 목록이 붙습니다. 앱은 요청을 시작할 때, 체크리스트 단계가 끝날 때마다, 백그라운드 작업의 답이 끝날 때, 실행이 끝날 때 작업 폴더의 git 스냅샷을 찍어 두고, 그 사이에 바뀐 파일을 단계마다 모아 보여 줍니다. 에이전트가 편집 도구로 고쳤든 명령으로 고쳤든 같고, Codex·Gemini·opencode·Hermes·pi 창도 같습니다(도구 호출 하나하나가 단계인 창은 실행 전체가 한 묶음입니다). {{ui:graph.rollUp.bySteps}} | {{ui:graph.rollUp.byFiles}}로 단계별 묶음과 파일별 목록을 오갑니다. 묶음이 다섯 개 이상이면 마지막 두 개만 펼쳐 두고, 묶음마다 다섯 줄까지 보이며 나머지는 "N개 더 보기"로 엽니다. 한 폴더에 파일이 세 개 이상이면 폴더 이름 아래로 모으고, 파일이 스무 개를 넘으면 찾기 칸이 생깁니다. 파일 이름을 누르면 미리보기가 뜨고, 오른쪽의 +/− 숫자를 누르면 그 단계에서 그 파일이 어떻게 바뀌었는지 바로 아래에 보여 줍니다. 답변에 나온 파일은 그 아래에 이어집니다. 스냅샷은 git 저장소 안의 폴더에서만 찍히고, 저장소의 `.git`에는 아무것도 쓰지 않고 앱 데이터 폴더의 `snapshots`에 보관하며, 14일 동안 쓰지 않은 것은 지웁니다.

모든 에이전트의 답변에서 웹 링크를 누르면 브라우저가 열리고, 작업 폴더 안의 파일을 누르면 미리보기가 열립니다. 링크에 초점을 놓고 Enter를 눌러도 됩니다. 같은 폴더에서 만든 시안을 공유할 때는 `artifacts/design/index.html`처럼 작업 폴더 기준의 경로를 답변에 넣으세요.

대화와 결과 카드, {{ui:graph.view.timeline}}의 답변 아래에는 연결된 로컬 이미지와 HTML 페이지가 최대 6개까지 표시됩니다. 이미지나 페이지를 누르면 크게 볼 수 있습니다. HTML은 작은 화면에서는 스크립트를 실행하지 않으므로 일부 내용은 열어야 보입니다. 외부 이미지는 자동으로 받지 않습니다. 작업 폴더 밖의 파일이나 원격 컴퓨터의 파일은 자동 미리보기에 표시되지 않습니다.

![[result-card]]

### 검증 영수증 {#verify-receipt}
[턴 종료 검증](delegation.md#verify)을 한 요청의 결과 카드 아래에 영수증이 붙습니다. 통과·실패와 몇 번째 확인인지, 실패면 멈춘 이유, 명령마다 통과 여부와 걸린 시간(실패면 종료 코드나 시간 초과), 브라우저 점검의 페이지·콘솔 오류·예외·실패한 요청 수와 스크린샷 단추가 보입니다. 수리하는 동안은 마지막 수리 요청의 결과 카드로 옮겨 갑니다.

- {{ui:verify.card.autoRepair}}: 끄면 이 창에서는 실패해도 고쳐 달라고 보내지 않고 결과만 남깁니다.
- {{ui:verify.card.runAgain}}: 지금 한 번 확인합니다(고쳐 달라고 보내지는 않습니다). 확인하는 동안에는 {{ui:verify.card.stop}} 단추가 되어, 누르면 지금 명령이 끝난 뒤 멈춥니다.
- 아직 확인하지 않은 최근 결과에는 {{ui:verify.card.run}} 단추가 있습니다. 휴대폰의 창 화면에도 최근 검증 결과 한 줄이 보입니다.

### 감사 기록 {#audit}
결과 카드 머리의 {{ui:turnAudit.open}} 단추(또는 머리를 오른쪽 클릭한 메뉴)를 누르면 그 요청이 한 일을 시간순으로 한 줄씩 봅니다. 자동 편집 모드로 오래 돌린 뒤 무엇을 했는지 확인할 때 쓰세요.

- 실행한 명령, 편집한 파일과 요청이 끝났을 때 바뀌어 있던 파일(더한·지운 줄 수), 연 주소와 웹 요청, 계획 카드 결정과 거부한 도구 요청, 하위 에이전트와 위임으로 생긴 자식 창, [검증](#verify-receipt) 결과가 나옵니다. 하위 에이전트가 한 일에는 그 이름이 붙습니다.
- 파일을 읽거나 검색한 것은 목록에서 빼고 개수만 아래에 적습니다. 위쪽 단추로 종류별로 거를 수 있습니다.
- 앱이 이미 저장한 실행 기록에서 만들 뿐 새로 기록하지 않습니다. 그래서 묻지 않고 허용된 도구 호출은 승인 줄로 나오지 않고, 거부한 요청과 계획 카드 결정만 승인 줄로 나옵니다.
- {{ui:turnAudit.copy}} 단추나 메뉴의 {{ui:turnAudit.copyMarkdown}} 항목은 목록을 Markdown으로 복사합니다. 복사할 때 비밀값과 홈 폴더 경로는 지웁니다.

### 요청 변경 검토 {#request-changes}
Claude 창의 요청이 Edit·Write·MultiEdit로 파일을 바꾸면 바꾸기 직전 내용이 보관됩니다. 그런 요청이 끝나면 결과 카드 머리에 {{ui:runChanges.openButton}} 단추가 생기고, 누르면 {{ui:runChanges.title}} 창이 열립니다. 왼쪽에는 그 요청이 바꾼 파일과 더한·지운 줄 수가, 오른쪽에는 고른 파일을 요청 전 내용과 비교한 변경이 보입니다.

- 변경의 줄을 누르면 그 줄에 의견을 남길 수 있습니다. "의견 N개 입력창에 넣기"를 누르면 의견들이 파일과 줄 위치가 붙은 후속 요청 하나로 입력창의 글 뒤에 들어갑니다. 바로 보내지는 않습니다.
- 파일을 체크하고 "선택한 N개 되돌리기"를 누른 뒤 확인하면 그 파일이 요청 전 내용으로 돌아갑니다. 요청이 새로 만든 파일은 휴지통으로 옮깁니다. 파일의 지금 인코딩과 권한은 그대로 두고, 요청 뒤에 직접 고친 내용은 함께 사라집니다.
- 뒤의 요청도 같은 파일을 바꿨으면 그 요청을 먼저 되돌려야 합니다. 없어졌거나 텍스트로 읽을 수 없는 파일(1 MiB 초과·바이너리)과 이미 요청 전과 같은 파일은 되돌리지 않습니다.
- 바뀐 부분(hunk)마다 머리에 {{ui:hunks.accept}}와 {{ui:hunks.discard}} 단추가 있습니다. {{ui:hunks.discard}}는 그 부분만 요청 전 내용으로 되돌리고 다른 줄은 그대로 둡니다. 파일의 인코딩, 줄 끝(CRLF·LF), 마지막 줄바꿈, 권한은 유지합니다. 마지막 부분까지 버려 요청 전과 같아지면 파일 되돌리기와 같아서, 요청이 만든 파일은 휴지통으로 옮깁니다. {{ui:hunks.accept}}는 파일을 바꾸지 않고 검토한 것으로만 표시하며, 앱을 다시 켜도 남습니다. 받은 부분은 흐리게 접히고, 머리를 누르면 다시 펼쳐집니다.
- 왼쪽 목록에 파일마다 처리한 부분 수(n/m)가 보이고, 모든 부분을 받거나 버린 파일은 {{ui:hunks.reviewed}}(✓)입니다. {{ui:hunks.acceptRest}}는 아직 처리하지 않은 부분을 모두 받습니다. 모든 파일이 검토되면 그 요청은 [검토 대기열](layout.md#review)에서 빠집니다.
- 검토 창에 포커스가 있을 때 `]`·`[`는 다음·이전 부분, `a`는 받기, `x`는 버리기입니다.
- 요청 뒤에 그 부분이 바뀌었으면 버리지 않습니다({{ui:hunks.refusalShort.conflict}}). 위에 줄이 더해져 몇 줄 밀리기만 했으면 그 자리를 찾아 버립니다. 뒤의 요청이 같은 줄을 바꿨으면 그 부분만 막고 떨어진 부분은 버릴 수 있습니다. 뒤의 요청이 그 파일의 원본을 보관하지 못했으면 파일 전체를 막습니다.
- worktree 창, 자식 창, 비교 실행의 변경 보기에서도 같은 단추와 키를 씁니다. 거기서는 기준 브랜치와 갈라진 커밋의 내용이 기준입니다.
- 창마다 최근 요청 20개의 원본을 보관합니다. 셸 명령이 바꾼 파일, 다른 에이전트의 창, 원격 작업 공간의 창에는 이 단추가 없습니다.
- 변경의 줄을 오른쪽 클릭하면 그 파일의 그 줄을 외부 편집기에서 엽니다. 머리의 단추({{ui:editor.open}})는 고른 파일을 엽니다([편집기에서 열기](terminal-files-browser.md#open-in-editor)).
