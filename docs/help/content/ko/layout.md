---
title: 화면 구성
order: 2
section: layout
---
창은 왼쪽 사이드바와 오른쪽 작업 영역으로 나뉩니다. 작업 영역에는 실행 창을 탭으로 겹치거나 좌우·상하로 나눠 놓을 수 있습니다.

![[overview]]

## 컴퓨터 사용 {#computer-use}

로컬 Claude 또는 Codex 대화 입력창 아래의 모니터 아이콘 **{{ui:jarvis.computer.title}}**을 누르세요. 좁은 창에서는 아이콘만 보입니다. Codex는 **{{ui:permission.label.onRequest}}**, Claude는 **{{ui:permission.label.claude.acceptEdits}}** 등 도구를 허용하는 모드가 필요합니다. 실행 중인 요청이나 대기 중인 승인이 있으면 먼저 마무리하세요.

대상을 선택하고 요청을 입력하거나 받아쓴 뒤 직접 전송하세요. 도구 호출을 허용한 뒤에도 웹페이지를 열거나 앱을 조작하기 전에 대상과 동작을 확인합니다. 결과는 이 대화의 에이전트가 받습니다. 이름이 붙은 대화에서도 직접 시작할 수 있습니다. 예약·반복·원격·위임 실행에는 사용할 수 없습니다.

- **{{ui:jarvis.computer.web}}**에 공개 HTTPS 주소를 넣고 “최근 바뀐 내용을 출처와 함께 정리해 줘”라고 요청하세요. 로그인 정보가 없는 임시 브라우저에서 주소별로 확인합니다.
- **{{ui:computerUse.chat.test}}**에 [개발 서버 주소](#web-test)를 넣고 “검색창에 ‘서울’을 입력하고 검색 버튼을 누르면 ‘검색 결과’가 보이는지 확인해 줘”처럼 동작과 기대한 결과를 함께 요청하세요.
- **{{ui:jarvis.computer.app}}**에서 계산기를 고르고 “창을 열고 현재 표시된 값을 알려 줘”라고 요청하세요. 앱을 열거나 읽거나 조작하기 전에 확인합니다. 앱과 카카오톡은 Cua Driver가 필요하며 운영체제 권한은 직접 설정합니다.
- **{{ui:jarvis.computer.chat}}**에 정확한 방 이름을 넣고 “보이는 대화를 요약하고 답장 초안만 만들어 줘”라고 요청하세요. 방을 열면 읽음으로 표시될 수 있습니다. 전송하려면 방과 문구를 별도로 확인해야 합니다. 방이 여러 개이거나 내용을 읽을 수 없으면 직접 방을 열어 확인하세요. 결과가 불확실하면 다시 보내기 전에 앱을 확인하세요.

### 개발 서버 웹 테스트 {#web-test}

1. 데스크톱 앱에서 이 워크스페이스의 [실행 액션이나 할당된 포트](delegation.md#mighty-yaml)로 개발 서버를 시작하세요.
2. 로컬 Codex 또는 Claude 대화에서 **{{ui:jarvis.computer.title}} → {{ui:computerUse.chat.test}}**를 선택하세요. 감지한 주소를 확인하거나 `http://localhost:41000/search`처럼 직접 입력하세요. HTTP 또는 HTTPS 주소에서 `localhost`, `127.0.0.1`, `[::1]`만 쓸 수 있습니다. 로그인 정보나 토큰은 넣지 마세요.
3. 도구가 빠졌다면 **{{ui:settings.settingsWindowTitle}} → {{ui:settings.components.sectionTitle}}**에서 [필요한 도구를 설치](settings.md#computer-use)하세요. 설정을 닫으면 준비 상태를 다시 확인합니다. 설치가 나중에 끝났다면 **{{ui:guidedPanel.recheckButton}}**을 누르세요.
4. 테스트 내용을 직접 전송하고 주소와 단계를 확인하세요. Playwright가 임시 브라우저에서 화면 읽기, 입력, 클릭, 문구 확인을 수행합니다. 한 번에 최대 12단계까지 실행하며 첫 실패에서 멈춥니다. 다른 출처로의 이동과 비밀번호 입력은 지원하지 않습니다.

## 사이드바 {#sidebar}
사이드바에는 위에서부터 다음이 있습니다.
- {{ui:sidebar.searchPlaceholder}}: {{kbd:⌘K}}를 누르면 검색칸으로 바로 갑니다.
- {{ui:phone.dashboard.title}}: 모든 워크스페이스의 실행 창 상태를 한곳에서 봅니다.
- {{ui:sidebar.now.title}}: 확인할 작업과 진행 중인 작업을 다섯 개까지 보여 줍니다. 지금 하는 단계와 걸린 시간이 계속 바뀌고, 줄을 누르면 그 창으로 갑니다. 봇 실행 승인과 검토할 결과는 각각 한 줄로 묶이며, 누르면 그 목록이 열립니다. 제목을 누르면 개수만 남기고 접히며, 접은 상태는 앱을 다시 열어도 유지됩니다. 보여 줄 작업이 없으면 나오지 않습니다.
- {{ui:review.sidebar}}에서 답할 요청과 검토할 변경을 나누어 봅니다([검토 대기열](#review)).
- {{ui:sidebar.workspacesHeader}} 목록: 워크스페이스를 누르면 그 워크스페이스로 바뀝니다. 옆의 화살표를 누르면 실행 창 목록을 펼치거나 접습니다.
- 아래쪽: 도움말 단추, 화면 테마 단추(어둡게·밝게)와 설정 단추.

워크스페이스 목록을 펼치면 마지막 줄에 {{ui:workspace.addPane}} 단추가 있습니다. 실행 창 줄을 오른쪽 클릭하면 {{ui:menu.rename}}, {{ui:menu.closePane}} 항목이 있습니다.

### 사이드바 폭 조절 {#sidebar-resize}
사이드바와 작업 영역 사이의 경계선을 끌면 사이드바 폭이 바뀝니다({{ui:sidebar.resize}}).
- 경계선에 마우스를 올리면 강조색으로 바뀝니다. 좌우로 끌어 폭을 맞춥니다. 폭은 정해진 범위 안에서만 바뀌고, 앱을 다시 열어도 유지됩니다.
- 경계선을 두 번 클릭하면 기본 폭으로 돌아갑니다.
- 경계선을 Tab 키로 고른 뒤 {{kbd:←}} / {{kbd:→}}를 누르면 10px씩 좁아지거나 넓어집니다.
- 경계선을 왼쪽 끝까지 끌면 사이드바가 접힙니다. 다시 펼치면 끌기 전의 폭으로 돌아옵니다.

### 사이드바 접기 {#sidebar-collapse}
작업 영역을 넓게 쓰려면 사이드바를 접습니다.
1. 작업 영역 머리글 왼쪽 위의 사이드바 단추를 누르거나 {{kbd:⌃⌘S}}를 누릅니다. {{ui:phone.dashboard.title}} 화면과 첫 화면에도 같은 자리에 이 단추가 있습니다. 메뉴 막대의 보기 메뉴에도 {{ui:sidebar.collapse}} 항목이 있습니다.
2. 다시 펼칠 때도 같은 단추나 {{kbd:⌃⌘S}}를 씁니다({{ui:sidebar.expand}}).

접은 상태는 앱을 다시 열어도 유지됩니다. 접힌 상태에서 {{kbd:⌘K}}를 누르면 사이드바가 펼쳐지고 검색칸으로 갑니다.

![[sidebar-collapsed]]

## 워크스페이스 머리의 단추 {#header-tools}
작업 영역 맨 위 오른쪽에는 자주 쓰는 {{ui:menu.showFiles}}, {{ui:conversationSearch.open}}, 창 배치 단추와 {{ui:header.tools}} 메뉴가 있습니다. {{ui:header.tools}} 메뉴에는 나머지가 이름과 설명과 함께 두 묶음으로 나옵니다.
- 프로젝트: {{ui:git.workbench.open}}, {{ui:projectTasks.open}}, {{ui:workMap.open}}, {{ui:integrations.menu.browse}}
- 에이전트: {{ui:agentContext.open}}, {{ui:sharedMemory.open}}
- 사이드바에서 워크스페이스를 오른쪽 클릭한 메뉴에도 같은 순서로 있습니다. 다른 컴퓨터의 워크스페이스에서는 거기서 쓸 수 있는 것만 나옵니다.

## 작업 현황 {#dashboard}
사이드바 검색칸 아래의 {{ui:phone.dashboard.title}}을 누르면 모든 워크스페이스의 실행 창과 루프를 지금 상태에 따라 묶어 봅니다. 이름 아래 줄에는 모든 워크스페이스의 실행 창 수와 지금 일하고 있는 창과 루프 수가 늘 보입니다. 오른쪽 숫자는 답할 요청과 오류가 난 창입니다.
- {{ui:dashboard.state.check}}: 질문이나 권한 요청을 기다리는 창, 오늘 실패했는데 아직 열어 보지 않은 에이전트 창, 멈춰 있는 루프입니다. 위쪽 숫자에는 봇 실행 승인과 검토할 결과도 들어갑니다. 실패한 에이전트 창은 열어 보면 {{ui:dashboard.state.ended}}으로 옮겨집니다.
- {{ui:dashboard.state.running}}: 줄마다 지금 하는 단계, 끝난 단계 수, 걸린 시간이 보입니다. 단계가 있는 줄을 누르면 모든 단계가 펼쳐지고, 단계가 없는 줄을 누르면 그 창이 열립니다. {{ui:dashboard.row.stop}}는 그 실행만 멈춥니다. 루프는 [루프 화면](loops.md#control)에서 멈춥니다.
- {{ui:dashboard.state.ended}}: 오늘 실행을 마친 창과 마지막 답의 첫 문장입니다.
- {{ui:dashboard.state.rest}}: 오늘 일하지 않은 에이전트 창과 실행 중이 아닌 터미널 창입니다. 명령이 실패한 터미널 창도 여기에 있습니다. 접혀 있으며 누르면 펼쳐집니다. 연결이 끊긴 컴퓨터의 창도 여기에 있습니다.

위쪽 숫자를 누르면 그 상태만 보이고, 다시 누르면 모두 보입니다. 오른쪽 위에서 {{ui:dashboard.by.workspace}}을 고르면 워크스페이스마다 모든 창을 보여 주며, 고른 방식은 다음에도 유지됩니다. 이때 워크스페이스마다 {{ui:files.pane.title}} 단추와 {{ui:workspace.addPane}} 메뉴가 있습니다.

- {{ui:dashboard.by.map}}에서 상위 창이나 루프를 고르면 같은 워크스페이스에 위임한 하위 창이 보입니다. 루프가 다음 차례를 기다리는 동안에도 하위 창이 일할 수 있어 루프 수와 지금 일하는 에이전트 수가 다를 수 있습니다. 창을 누르면 담당자와 최근 상태를 확인하고 그 창으로 이동할 수 있습니다. 하위 창 결과에는 완료·미완료 창 수가 표시됩니다. 실제 보고가 도착했는지는 상위 창에서 확인하세요.
- {{ui:dashboard.by.time}}에서는 같은 묶음의 경과 시간과 그 안의 승인·답변 대기를 비교합니다. 구간을 눌러 시각과 소요 시간을 확인하세요. 시각 기록이 없으면 구간을 그리지 않습니다. 반복 회차와 경과 시간은 행 이름에, 사람이 결정하기까지의 대기는 빗금으로 표시합니다. 자동 수락은 제외합니다.
- {{ui:dashboard.by.all}}에서 상태를 고르면 이 컴퓨터와 리모트의 창별 최근 작업과 루프를 추려 봅니다. 연결이 끊긴 창은 열 수 없습니다. 이 앱을 연 뒤 직접 보낸 로컬 요청의 전송 기록과 대화 원문이 일치하고 입력창에 글이나 첨부가 없을 때 {{ui:dashboard.edit}}을 사용할 수 있습니다. 내용을 확인한 뒤 직접 보내세요.

- 질문이나 권한 요청이 있는 줄을 펼치면 첫 요청에 답할 수 있습니다. 이 컴퓨터나 다른 기기에서 답한 뒤에는 줄을 다시 펼쳐 다음 요청을 확인하세요. 읽어도 답할 때까지 남아 있습니다. 옆 화살표는 원래 창을 엽니다.
- 봇 실행 승인과 검토할 결과는 따로 표시합니다. 각각 누르면 승인 목록과 [검토 대기열](#review)이 열립니다.
- 다른 컴퓨터의 창을 그대로 보고 있다가 연결이 끊기면 그 컴퓨터의 요청 수는 다시 연결할 때까지 확인 중으로 표시합니다. 이 컴퓨터의 요청은 계속 답할 수 있습니다.
- {{ui:dashboard.usage.title}} 카드에서 계정 사용량을 봅니다. 같은 계정을 쓰는 다른 앱·세션과 함께 쓰는 한도입니다.

![[dashboard]]

## 계정 사용량 {#account-usage}
창 아래 상태 표시줄에 에이전트마다 세션(5시간)과 주간 한도를 얼마나 썼는지 보입니다. 누르면 모든 한도와 초기화 시각을 봅니다.
- 5분마다 다시 확인합니다. 창이 가려져 있으면 15분마다입니다. 한도가 초기화된 직후와 실행이 시작되거나 끝난 뒤에도 확인합니다. 바로 확인하려면 옆의 새로고침 단추를 누르세요.
- 괄호 안의 예상은 지금까지의 평균 속도로 계속 쓸 때 초기화 시각의 사용량입니다. 100%를 넘으면 초기화 전에 한도에 닿는다는 뜻이며, 누르면 언제쯤인지 보입니다. 한도가 막 시작됐거나 확인한 값이 오래되면 예상은 나오지 않습니다.
- 초기화 시각이 지났는데 아직 새 값을 확인하지 못했으면 {{ui:windows.accountUsage.chipEmpty}}로 보입니다.
- Claude는 {{ui:windows.accountUsage.toggleLabel}}를 켜야 앱이 스스로 확인합니다. 꺼져 있으면 Claude를 실행하는 동안에만 값이 바뀝니다.

## 검토 대기열 {#review}
검토할 것을 한 곳에 모아 봅니다. 사이드바 {{ui:phone.dashboard.title}} 아래의 {{ui:review.sidebar}} 항목을 누르거나 {{kbd:⇧⌘R}}(Windows: {{kbd:Ctrl+Shift+R}})를 누르면 {{ui:review.open}} 패널이 열립니다. 말풍선 옆은 답할 요청 수, 클립보드 옆은 검토할 결과 수입니다. 패널 위쪽에서 질문과 권한 요청에 바로 답할 수 있습니다.
- 검토할 결과에는 변경을 남기고 끝난 [worktree 창](delegation.md#pane-worktree)과 [자식 창](delegation.md#states), 그리고 창마다 마지막으로 끝난 요청 중 바뀐 파일이 보관된 요청([요청 변경 검토](agent-pane.md#request-changes))이 포함됩니다. 아직 일하는 창은 끝날 때까지 나오지 않습니다. 모든 파일을 받기·버리기로 검토한 요청은 빠집니다.
- 줄마다 창 이름, 에이전트, 종류, 워크스페이스, 브랜치와 기준 브랜치, 바뀐 파일 수와 더한·지운 줄 수, 상태({{ui:review.status.ready}}, {{ui:review.status.conflict}}, {{ui:review.status.merged}})가 보입니다. 충돌이 맨 위, 병합된 것이 맨 아래에 옵니다.
- 단추: {{ui:review.action.changes}}, {{ui:review.action.merge}}(커밋하지 않은 파일이 있는 worktree 창은 {{ui:review.action.commitMerge}}), {{ui:editor.open}}, {{ui:review.action.pr}}(worktree 창), {{ui:review.action.discard}}, {{ui:review.action.focus}}, {{ui:review.action.dismiss}}. 병합·버리기·PR은 창 위 막대나 자식 카드의 같은 동작이라 같은 확인을 거칩니다. 요청의 {{ui:review.action.changes}}는 요청 변경 검토 창을 엽니다.
- {{ui:review.action.dismiss}}를 누르면 그 항목은 작업이 다시 바뀔 때까지 숨겨집니다.
- 목록은 실행이 끝날 때, 패널을 열 때, {{ui:review.refresh}}을 누를 때 git을 다시 읽습니다. 화면을 그릴 때마다 읽지는 않습니다.
- worktree 창과 자식 창의 줄에는 머지 전 점검 요약({{ui:review.checks.ok}} 또는 경고 개수)이 붙습니다. 누르면 그 창의 {{ui:git.checks.tab}} 탭이 열립니다([점검](#checks)). 요약은 마지막으로 읽은 점검과 앱이 이미 아는 것(커밋 안 된 파일, 남은 할 일, 창의 PR 상태)으로 만들고, 이 목록 때문에 gh를 따로 부르지는 않습니다.

## 커밋·PR {#git}
워크스페이스의 git 작업을 한 패널에서 합니다. 사이드바 워크스페이스 메뉴의 {{ui:git.workbench.open}} 항목, 워크스페이스 머리의 {{ui:header.tools}} 메뉴와 브랜치 표시, 입력창의 `/git`으로 엽니다. worktree 창에서 열면 그 창의 worktree에서 일합니다.
- {{ui:git.checks.changesTab}} 탭: 바뀐 파일과 diff, 파일·청크 단위 스테이징, 브랜치 전환, 커밋 메시지 초안, 커밋, push, PR 만들기, 실패한 CI 고치기 요청이 있습니다. 기본 브랜치에서는 PR을 만들지 않습니다.
- {{ui:git.checks.tab}} 탭: 병합이나 머지 전에 확인할 것을 한 화면에 모읍니다([점검](#checks)).

### 점검 {#checks}
worktree 창(그 밖의 창은 지금 브랜치)에 대해 다섯 가지를 보여 줍니다.
- {{ui:git.checks.git.title}}: 커밋 안 된 변경 수와, 기준 브랜치보다 앞선(↑)·뒤처진(↓) 커밋 수.
- {{ui:git.checks.pr.title}}: PR(GitLab은 MR) 번호, 상태, 초안 여부, 충돌, 리뷰 결과(승인, 변경 요청).
- {{ui:git.checks.ci.title}}: 검사마다 결과. 실패한 검사가 있으면 {{ui:git.pr.fixChecks}} 단추로 실패 로그와 함께 에이전트에게 맡깁니다.
- {{ui:git.checks.threads.title}}: 해결 안 된 리뷰 스레드의 파일과 줄, 작성자, 첫 댓글, 답글 수, 링크.
- {{ui:git.checks.checklist.title}}: 그 창 마지막 요청의 체크리스트에서 끝나지 않은 항목.

- 탭을 열 때와, 열려 있는 동안 30초마다 다시 읽습니다. 닫혀 있으면 읽지 않습니다.
- 항목마다 따로 읽으므로, gh·glab이 없거나 로그인하지 않았거나 PR이 없으면 그 항목만 {{ui:git.checks.unknown}}으로 나옵니다.
- 스레드를 골라 {{ui:git.checks.threads.toComposer}} 단추를 누르면 "PR #42 리뷰 의견을 반영해 주세요." 아래에 `파일:줄 (작성자): 댓글` 목록이 그 창의 입력창에 들어갑니다. 바로 보내지는 않습니다. 비밀값처럼 보이는 줄은 가리고 링크의 계정 정보는 지우며, 2,000자까지만 넣습니다.
- 병합 전 확인: 실패하거나 진행 중인 검사, 해결 안 된 스레드, 남은 할 일, 커밋 안 된 변경(커밋하고 병합은 빼고), 초안, 충돌, 변경 요청 중 하나라도 있으면 worktree 막대, 자식 카드, 검토 대기열의 병합 단추가 이유를 보여 주고 한 번 더 묻습니다. {{ui:git.checks.merge.confirm}}을 누르면 그대로 병합합니다. 막지는 않습니다.

## 실행 창 추가 {#add-pane}
실행 창은 AI 에이전트(Claude, Codex, Antigravity, pi, opencode, Hermes), 터미널, 파일 중 하나입니다.

1. 사이드바의 {{ui:workspace.addPane}} 단추를 누릅니다.
2. 만들 창을 고릅니다: 에이전트(Claude, Codex, Antigravity, pi, opencode, Hermes) 실행 창, {{ui:workspace.newTerminal}}, 또는 {{ui:menu.showFiles}}({{kbd:⇧⌘E}}). 메뉴 맨 아래 묶음에는 워크스페이스를 추가하는 {{ui:workspace.add.existing}}, {{ui:workspace.add.newFolder}}, {{ui:workspace.add.fromGit}} 세 항목이 있습니다([워크스페이스 열기](getting-started.md#open-workspace)).
3. 새 AI 실행 창은 같은 에이전트로 가장 최근에 쓴 창의 모델·사고 강도·권한·보기 방식을 이어받습니다. 대화는 새로 시작합니다.

단축키: {{ui:menu.newClaudePane}}은 {{kbd:⌘N}}, {{ui:menu.addTerminalPane}} 항목은 {{kbd:⌘T}}, {{ui:menu.showFiles}} 항목은 {{kbd:⇧⌘E}}입니다. 실행 창은 모든 워크스페이스를 합쳐 128개까지 열 수 있습니다(다른 컴퓨터의 창을 그대로 보여 주는 원격 창은 세지 않습니다).

> [!note]
> Claude를 뺀 에이전트(Codex, Antigravity, pi, opencode, Hermes)의 실행 창에는 {{ui:badge.beta}} 표시가 붙습니다.

### 이전 세션 이어가기 {#resume}
에이전트 창을 추가할 때 이 폴더에 이전 세션이 있으면 고르는 창이 뜹니다. Antigravity는 이 폴더의 대화가 나오고, 하위 에이전트가 실행한 대화는 나오지 않습니다.
1. 새 대화는 {{ui:resume.choice.startNew}}, 이전 대화는 {{ui:resume.choice.resume}} 단추를 누릅니다.
2. {{ui:resume.title}} 목록에서 세션을 고릅니다. {{ui:resume.search}}으로 찾을 수 있습니다.
3. 새 창이 그 세션을 이어갑니다.

![[resume-choice]]

![[resume-list]]

### 지난 대화 검색 {#conversation-search}
{{ui:conversationSearch.open}}({{kbd:⇧⌘F}})은 이 폴더의 지난 세션에서 요청과 답에 들어 있는 말을 찾습니다. 워크스페이스 머리의 돋보기 단추, 사이드바에서 워크스페이스를 오른쪽 클릭한 메뉴, 메뉴 막대의 워크스페이스 메뉴에서도 엽니다.
- 모든 단어가 한 메시지에 들어 있는 세션이 최근 것부터 50개까지 나오고, 찾은 말에 표시가 붙습니다. 도구 실행 결과는 찾지 않습니다.
- Claude, Codex, Antigravity, pi의 세션을 찾고 opencode와 Hermes의 세션은 찾지 않습니다. 지금 창에서 열려 있는 세션과 60일보다 오래된 세션은 빠집니다.
- {{kbd:↑}} {{kbd:↓}}로 고르고 {{kbd:Enter}}를 누르거나 {{ui:conversationSearch.resume}}를 누르면 새 창이 그 세션을 이어갑니다.
- {{ui:conversationSearch.export}}은 그 대화의 요청과 답을 Markdown 파일로 저장합니다.
- 원격 워크스페이스에서는 쓸 수 없습니다. 세션 기록이 그 컴퓨터에 있기 때문입니다.

## 탭과 분할 {#tabs-splits}
- 탭을 끌어 다른 그룹 가운데에 놓으면 탭으로 합쳐집니다({{ui:layout.drop.merge}}).
- 그룹의 왼쪽·오른쪽·위·아래 가장자리에 놓으면 그쪽으로 나뉩니다.
- 나눈 경계선을 끌면 크기가 바뀌고, 두 번 클릭하면 반반으로 나뉩니다.
- 끌던 중 {{kbd:Esc}}를 누르면 취소됩니다.
- 탭을 두 번 클릭하면 이름을 바꿉니다. 오른쪽 클릭하면 {{ui:menu.rename}}, {{ui:menu.focusPane}}, {{ui:menu.closeTab}} 항목이 있습니다.

배치는 워크스페이스마다 저장됩니다. 워크스페이스를 바꿔도 각자의 배치가 그대로 남습니다.

### 실행 창 메뉴 {#pane-menu}
실행 창 머리의 … 단추에는 다음이 있습니다.
- {{ui:menu.rename}}
- {{ui:menu.focusPane}}: 이 창만 크게 봅니다. 다시 누르면 {{ui:pane.menu.restoreLayout}}로 돌아갑니다.
- {{ui:pane.menu.copyLog}}: 에이전트 창의 실행 기록을 복사합니다. 터미널 창에는 이 자리에 {{ui:pane.menu.terminalHistory}} 항목이 있습니다([터미널 창](terminal-files-browser.md#terminal)).
- {{ui:pane.menu.newConversation}}: 다음 요청부터 이전 대화를 잇지 않습니다(에이전트 창).
- {{ui:menu.closePane}}

창 머리를 오른쪽 클릭하면 {{ui:menu.rename}}, {{ui:session.menu.focus}}, {{ui:session.menu.close}} 항목이 있고, 터미널 창에는 {{ui:terminal.history.title}} 항목도 있습니다.

## 단축키 {#shortcuts}
| 단축키 | 동작 |
|---|---|
| {{kbd:⌘O}} | {{ui:menu.openProject}} |
| {{kbd:⌘N}} | {{ui:menu.newClaudePane}} |
| {{kbd:⌘T}} | {{ui:menu.addTerminalPane}} |
| {{kbd:⇧⌘E}} | {{ui:menu.showFiles}} |
| {{kbd:⇧⌘F}} | {{ui:conversationSearch.open}} |
| {{kbd:⇧⌘R}} | {{ui:review.open}} |
| {{kbd:⇧⌘U}} | {{ui:attention.next}} |
| {{kbd:⌘K}} | {{ui:menu.searchWorkspaces}} |
| {{kbd:⌃⌘S}} | {{ui:sidebar.collapse}} / {{ui:sidebar.expand}} |
| {{kbd:⌘,}} | {{ui:menu.settings}} |
| {{kbd:Enter}} | 요청 보내기. 실행 중인 창에서는 {{ui:composer.busySend.title}}에 따라 대기열에 넣거나 고른 에이전트의 새 worktree에서 바로 실행([실행 중에 이어서 요청하기](agent-pane.md#queue)) |
| {{kbd:⇧Enter}} | 줄바꿈 |
| {{kbd:⌘Enter}} | 실행 중인 창에서 새 worktree에서 바로 실행([마이티 오케스트레이션](delegation.md#worktree)이 켜진, git 저장소의 창). 그 밖의 실행 중인 창에서는 대기열에 추가 |
| {{kbd:Esc}} | 시트 닫기, 슬래시 목록 닫기 |
| {{kbd:⌘=}} / {{kbd:⌘-}} / {{kbd:⌘0}} | {{ui:menu.textBigger}} / {{ui:menu.textSmaller}} / {{ui:menu.textActualSize}} |
| {{kbd:⌘?}} | {{ui:menu.help}} |
