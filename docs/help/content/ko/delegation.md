---
title: 마이티 오케스트레이션
order: 6
section: delegation
---
마이티 오케스트레이션은 에이전트 창 하나가 일하는 동안 다른 일을 옆의 자식 창에 맡겨 함께 진행하는 기능입니다. 자식은 부모와 같은 에이전트(Claude, Codex, Antigravity)로 실행되고, 셋 중 다른 에이전트로도 실행할 수 있습니다([Codex와 Antigravity](#agents)). 자식 창은 저마다 자기 git worktree와 브랜치에서 일하므로 서로의 파일을 건드리지 않고, 끝나면 사이드바의 카드에서 결과를 부모 브랜치에 병합합니다. 예전 이름은 에이전트 위임입니다.

자식 창을 여는 방법은 둘입니다.

- **직접 띄우기**: 실행 중인 Claude 창이나, 자식이 파일을 바꿀 수 있는 모드의 Codex·Antigravity 창([Codex와 Antigravity](#agents))에 다음 요청을 쓰고 {{kbd:⌘Enter}}를 누릅니다. 요청이 새 worktree의 자식 창에서 바로 실행됩니다([새 worktree에서 실행하기](#worktree)).
- **Claude에게 나눠 맡기기**: Claude(또는 Codex)에게 일을 나눠 자식 창에 맡기라고 요청합니다. 에이전트가 자식을 만들고, 보고를 읽고, 병합까지 합니다([Claude에게 나눠 맡기기](#delegate)).

> [!warning]
> 실험 기능입니다. 기본으로 켜져 있고 설정에서 끌 수 있습니다. 연습용 저장소에서 먼저 써 보세요.

## 한눈에 보기 {#overview}
직접 띄울 때의 흐름입니다.

1. git 저장소 폴더를 작업 공간으로 열고, Claude 창에서 일을 시킵니다.
2. Claude가 일하는 동안 다음 요청을 쓰고 {{kbd:⌘Enter}}를 누릅니다. 돌고 있는 작업은 그대로 이어지고, 이 창 옆에 자식 창이 열려 요청을 바로 실행합니다.
3. 자식 창은 사이드바에서 부모 창 아래 한 칸 들여 보이고, 옆에 상태가 붙습니다.
4. 자식이 일을 마치고 커밋한 뒤 보고서를 남기면 상태가 {{ui:delegation.child.state.reported}}이 됩니다.
5. 자식의 카드에서 {{ui:delegation.card.merge}} 단추를 눌러 결과를 부모 브랜치에 넣습니다.
6. 병합되면 worktree에 커밋하지 않은 파일이 없을 때 자식 창과 worktree, 브랜치를 바로 정리합니다. 남은 파일이 있으면 그 목록을 보여 주고 {{ui:worktree.mergedCleanup.confirm}}와 {{ui:worktree.mergedCleanup.keep}} 가운데 고르게 합니다. 병합한 내용은 부모 브랜치에 남습니다.

![[delegation-tree]]

| 하고 싶은 일 | 방법 |
|---|---|
| 지금 작업 뒤에 이어서 실행 | {{kbd:Enter}} ({{ui:composer.busySend.title}}가 {{ui:composer.busySend.queue}}일 때, 기본) |
| 지금 작업과 따로, 바로 실행 | {{kbd:⌘Enter}} 또는 {{ui:queue.worktree}} 단추, 실행 중 {{ui:composer.busySend.title}}에서 고른 에이전트로 {{kbd:Enter}}, 대기열 행의 {{ui:queue.runNow}} 단추 |
| 결과를 부모 브랜치에 넣기 | 카드의 {{ui:delegation.card.merge}} 단추 |
| 병합을 무르기 | 카드의 {{ui:delegation.card.undo}} 단추 |
| 결과를 버리기 | 카드의 {{ui:delegation.card.discard}} 단추 |

## 새 worktree에서 실행하기 {#worktree}
Claude·Codex·Antigravity 창이 실행 중일 때 요청을 쓰고 {{kbd:⌘Enter}}를 누르거나, 중지 단추 옆의 둥근 {{ui:queue.worktree}} 단추(브랜치 아이콘)를 누릅니다. 돌고 있는 작업은 그대로 이어지고, 요청은 자기 worktree를 가진 새 자식 창에서 바로 실행됩니다. 그사이 부모 창에 글을 쓰기 시작하지 않았다면 새 창이 곧바로 화면에 보입니다.

- 실행 중인 창에서 {{kbd:Enter}}는 기본으로 요청을 대기열에 넣어 지금 작업이 끝난 뒤 실행합니다. {{ui:composer.busySend.title}}에서 에이전트를 골라 두면 {{kbd:Enter}}도 그 에이전트의 새 worktree에서 바로 실행합니다(아래). 입력창의 안내 문구가 {{kbd:Enter}}가 지금 하는 일을 보여 줍니다.
- 새 worktree는 만들 수 있는 곳에서만 씁니다. 커밋이 있는 브랜치가 체크아웃된 git 저장소여야 합니다. 그 밖의 곳(git 저장소가 아님, 커밋이 아직 없음, 브랜치가 아닌 커밋이 체크아웃됨)에서는 {{kbd:⌘Enter}}가 {{kbd:Enter}}처럼 요청을 대기열에 넣습니다.
- 자식은 부모의 마지막 커밋에서 시작합니다. 브랜치 `mighty/<자식 id>`가 생기고, worktree는 프로젝트 폴더 밖(Mac은 `~/.mightycode/worktrees/<자식 id>`, Windows는 `%USERPROFILE%\.mightycode\worktrees\<자식 id>`)에 생겨 부모의 작업을 건드리지 않습니다. 부모 폴더에서 아직 커밋하지 않은 변경은 자식에게 가지 않습니다.
- 창과 같은 에이전트의 자식은 부모 창의 권한 모드와 모델, {{ui:composer.effort.label}}, 그 밖의 실행 설정(빠른 모드, 웹 검색, 최대 턴, 예산)을 그대로 이어받아 실행합니다. 모든 요청을 계획 모드로 시작하는 스타일에서는 계획 모드로 시작합니다. 부모와 같은 보기로 열리고, 부모가 마이티 보기에서 스타일을 쓰고 있었다면 같은 스타일로 시작합니다(스타일의 진행 상태는 자식의 첫 요청부터 따로 셉니다). 첨부 파일도 함께 갑니다.
- 첫 메시지에는 입력한 글이 먼저 오고, 그 뒤에 앱이 자식이 일하는 곳을 알려 주며 끝나면 커밋하고 REPORT.md를 쓰라고 덧붙입니다. 그래야 카드에서 병합할 수 있습니다. 슬래시 명령(`/`로 시작하는 글)은 입력한 그대로 혼자 실행되고, 앱의 안내는 자식 창의 다음 요청으로 따라가므로 명령의 인자가 되지 않습니다.
- 요청을 다른 에이전트로 실행하려면 실행 중에 입력창 아래 줄의 {{ui:composer.busySend.title}}에서 '워크트리 · Codex'처럼 Claude, Codex, Antigravity 중 하나를 고른 뒤 {{kbd:Enter}}로 보냅니다. 글 없이 첨부 파일만 있는 요청은 대기열로 갑니다. {{kbd:⌘Enter}}(Windows는 {{kbd:Ctrl+Enter}})와 {{ui:queue.worktree}} 버튼은 늘 창과 같은 에이전트를 씁니다. 흐리게 표시된 항목은 실행할 수 없는 까닭을 함께 보여 줍니다. CLI가 설치되어 있지 않거나 로그인되어 있지 않은 경우({{ui:menu.settings}} › {{ui:settings.nav.tools}}에서 확인), 파일을 바꿀 수 있는 모드가 없는 경우입니다. 직접 시작한 자식 창의 개수에는 제한이 없습니다. 다른 에이전트의 자식은 새 창을 추가할 때처럼 그 에이전트의 마지막으로 쓴 창의 권한 모드와 모델, {{ui:composer.effort.label}}, 그 밖의 실행 설정을 그대로 씁니다(그 모드가 파일을 바꿀 수 없으면 아래 규칙). 그 에이전트의 창이 아직 없으면 파일을 바꿀 수 있으면서 창의 모드가 허용하지 않는 일은 하지 않는 자기 모드 가운데 가장 넓은 모드로 시작합니다([Codex와 Antigravity](#agents)). 다른 에이전트의 자식은 창과 같은 보기로 열리지만 스타일은 이어받지 않습니다. 그 자식을 만들거나 시작하지 못하면 글과 첨부 파일은 입력창으로 돌아가고 대화에 까닭이 적힙니다. 창 자신에게는 보내지 않습니다. 창의 에이전트는 그 모드에서 자식을 둘 수 없지만 다른 에이전트는 둘 수 있으면 {{ui:queue.worktree}} 버튼은 보이지 않고 {{ui:composer.busySend.title}}에서 다른 에이전트만 고를 수 있으며, {{kbd:⌘Enter}}는 요청을 대기열에 넣습니다.
- 이미 대기열에 있는 요청도 그 행의 {{ui:queue.runNow}} 단추로 같은 방식으로 보낼 수 있습니다. 에이전트는 단추 앞의 에이전트 선택에서 고릅니다(기본은 창의 에이전트). 그 자식을 만들거나 시작하지 못하면 요청은 대기열 맨 앞으로 돌아가고 대화에 까닭이 적힙니다.
- 자식 창은 같은 에이전트의 보통 창처럼 씁니다. 승인 카드에 답하고, 후속 요청을 보내고, 권한 모드를 바꿀 수 있습니다.
- 직접 띄운 자식에 대해서는 부모 창의 Claude가 알림을 받지 않습니다. 부모가 맡긴 일이 아니기 때문입니다. 부모의 도구도 이 자식을 목록에 보여 주지 않고, 병합하거나 후속 지시를 보내지 못합니다(`human_started`). 사이드바에서 상태를 보고, 카드의 단추를 직접 씁니다.
- 부모 창 하나가 열어 둘 수 있는 자식 수에는 제한이 없고, 디스크 여유가 10 GB 있어야 합니다. 끝난 자식 창은 닫거나 폐기해 정리하세요.
- 디스크 여유가 10 GB보다 적어 자식이 거절되거나 여유가 그 아래로 떨어지면, 창 위 알림줄과 시스템 알림(휴대폰에는 푸시)이 알려 줍니다. 알림줄의 {{ui:diskCleanup.bannerAction}} 단추나 작업 공간 메뉴의 {{ui:diskCleanup.menu}} 항목을 누르면 정리 창이 열립니다. 병합했거나 닫은 자식, 닫은 창과 봇의 worktree, 아무도 쓰지 않는 남은 폴더, 그리고 git이 무시하는 빌드 캐시(`target`, `node_modules` 등)를 크기와 마지막 사용 시각과 함께 보여 줍니다. 커밋하지 않은 변경이나 병합하지 않은 커밋이 있는 worktree는 기본으로 빠지고, 남길 항목은 고정할 수 있습니다. {{ui:diskCleanup.apply}} 단추를 누르면 비운 용량을 알려 주고, 공간 부족으로 거절됐던 위임을 다시 시도할지 묻습니다.
- 자식을 만들 수 없거나 만든 뒤 시작하지 못하면(디스크 부족, worktree나 첫 실행 실패 등) 창의 대화에 이유가 남습니다. 그러면 글은 {{kbd:Enter}}를 누른 것처럼 그 창의 다음 요청이 됩니다. 대기열이 가득 차 있으면 입력창으로 돌아갑니다. 시작하지 못한 자식은 카드에서 폐기할 때까지 목록에 남습니다.
- 자식 창이나 마이티 오케스트레이션을 끈 창에서는 {{kbd:⌘Enter}}도 {{kbd:Enter}}처럼 대기열에 넣습니다. 휴대폰에서 실행 중인 창에 보낸 글도 언제나 대기열에 들어갑니다. 사람이 보낸 글은 실행 중인 작업에 바로 전달되지 않습니다.

## 창마다 worktree {#pane-worktree}
한 워크스페이스에서 에이전트 창 여러 개가 동시에 일하도록, 워크스페이스의 에이전트 창도 자식처럼 자기 git worktree와 브랜치에서 일할 수 있습니다. 서로의 파일을 덮어쓰지 않고, 끝나면 창 위의 막대에서 워크스페이스 브랜치로 병합합니다.

- **언제 worktree에서 열리나**: 같은 워크스페이스에 워크스페이스 폴더에서 일하는 에이전트 창이 이미 열려 있으면 새 에이전트 창을 열 때 {{ui:paneWorktree.choice.worktree}}, {{ui:paneWorktree.choice.always}}, {{ui:paneWorktree.choice.sameFolder}} 중에서 고릅니다. 사이드바 워크스페이스 행의 오른쪽 클릭 메뉴 {{ui:paneWorktree.menu.mode}}에서 {{ui:paneWorktree.mode.ask}}, {{ui:paneWorktree.mode.further}}, {{ui:paneWorktree.mode.every}} 중 하나로 정해 둘 수 있습니다. {{ui:paneWorktree.mode.every}}로 두면 첫 창도 worktree에서 일해서, 워크스페이스 폴더는 병합만 받습니다(다른 창이 워크스페이스 폴더에서 일하는 중이면 병합이 막히기 때문입니다). 폰에서 연 창은 이 설정을 따르고, 묻는 설정이면 워크스페이스 폴더에서 열립니다. 이어 하기로 연 창은 언제나 워크스페이스 폴더입니다.
- **만드는 방식**: 자식과 같은 규칙입니다. 워크스페이스 브랜치의 마지막 커밋에서 `mighty/<창 id>` 브랜치가 생기고 worktree는 `~/.mightycode/worktrees/<창 id>`에 생깁니다. git 저장소가 아니라서 만들 수 없으면 그 이유와 함께 같은 폴더에서만 열 수 있습니다.
- **SSH 워크스페이스**: worktree는 그 머신의 `~/.mightycode/worktrees/<창 id>`에 생기고, 병합·커밋·되돌리기·버리기와 복사·준비 명령도 그 머신에서 같은 규칙으로 합니다([SSH 머신](remote.md#ssh)).
- **에이전트에게 알림**: 창의 첫 요청에 앱이 한 단락을 붙여, 에이전트가 자기 worktree와 브랜치, PORT를 알고 끝나면 커밋하도록 합니다. 병합은 사람이 앱에서 합니다.
- **막대**: 창 위에 브랜치와 기준 브랜치, 기준에 없는 커밋 수(↑), 그새 기준이 앞서간 커밋 수(↓), 커밋하지 않은 변경 파일 수(±, 누르면 변경 보기), PORT(누르면 localhost를 엽니다)가 보입니다. 변경이 남아 있으면 단추가 {{ui:paneWorktree.bar.commitMerge}}으로 바뀌어, 새 파일까지 커밋한 뒤 병합합니다. 이미 병합되어 병합할 것이 없으면 단추가 보이지 않습니다. 비밀번호처럼 보이는 새 파일이나 5MB가 넘는 새 파일은 커밋하지 않고 알려 줍니다. 병합이 끝나면 커밋하지 않은 파일이 없을 때 worktree와 브랜치를 지우고 창을 닫습니다. 남은 파일이 있으면 그 목록과 함께 지울지 묻습니다. 휴대폰에서 병합하면 남은 파일이 없을 때만 정리합니다.
- **남은 worktree 정리**: 앱이 시작되고 조금 지나면, 어떤 창이나 기록도 쓰지 않는 worktree 폴더나 `mighty/*` 브랜치가 남아 있는지 봅니다. 남아 있으면 목록(병합 안 된 커밋, 커밋 안 된 파일 표시)을 보여 주고 {{ui:worktree.leftovers.confirm}}할지 묻습니다.
- **충돌**: 병합이 충돌로 막히면 {{ui:paneWorktree.bar.resolve}} 단추가 생깁니다. 누르면 에이전트에게 기준 브랜치를 가져와 충돌을 풀고 커밋하라고 요청합니다.
- **막대의 메뉴**: {{ui:paneWorktree.bar.changes}}(기준 대비 바뀐 파일과 diff), {{ui:paneWorktree.bar.terminal}}, {{ui:paneWorktree.bar.finder}} (Windows: {{ui:menu.showInExplorer}}), 마지막 병합 되돌리기(워크스페이스 폴더가 그 뒤로 바뀌지 않았을 때만), {{ui:paneWorktree.bar.pr}}(확인 후 브랜치를 origin에 올리고, GitHub이면 PR 만들기 화면을 엽니다. 강제로 덮어쓰지 않습니다), {{ui:paneWorktree.bar.discard}}(자식 창이 이 창의 브랜치에서 갈라져 있으면 거절합니다).
- **준비**: 워크스페이스 행 메뉴의 {{ui:paneWorktree.menu.copy}}에 적은 파일(예: `.env`)을 새 worktree에 복사하고, {{ui:paneWorktree.menu.setup}}을 한 번 실행합니다. 창의 실행에는 `PORT`, `MIGHTY_WORKSPACE_FOLDER`, `MIGHTY_WORKTREE` 환경 변수와 [포트 범위](#mighty-yaml)의 변수가 들어갑니다.
- **닫기와 목록**: 병합하지 않은 작업이 없으면 창을 닫을 때 worktree도 지웁니다. 작업이 남아 있으면 남겨 두고, 워크스페이스 행 메뉴의 {{ui:paneWorktree.menu.list}}에서 다시 창으로 열거나 병합하거나 지울 수 있습니다.
- **검토 대기열**: 일이 끝나 변경이 남은 worktree 창과 자식 창은 [{{ui:review.open}}](layout.md#review)에 모입니다. 막대의 메뉴에 있는 {{ui:editor.openFolder}}는 창이 일하는 폴더를 외부 편집기에서 엽니다.

## 이슈에서 시작하기 {#issues}
GitHub·Linear·Jira·GitLab 이슈나 MightyWork 일감을 골라 바로 작업을 시작합니다. 워크스페이스 머리의 {{ui:header.tools}} 메뉴나 사이드바 워크스페이스의 오른쪽 클릭 메뉴에 있는 {{ui:integrations.menu.browse}}에서 목록을 엽니다.

- **연결**: 같은 메뉴의 {{ui:integrations.menu.settings}}에서 합니다. GitHub는 `gh`를 씁니다. {{ui:integrations.tracker.section}}에서 Linear, Jira, GitLab, MightyWork를 하나씩 고르고 {{ui:integrations.tracker.enabled}}을 켭니다.
  - Linear: {{ui:integrations.tracker.linearToken}}와 {{ui:integrations.tracker.linearTeam}}(비우면 모든 팀).
  - Jira Cloud: {{ui:integrations.tracker.jiraSite}}(`https://팀.atlassian.net`), {{ui:integrations.tracker.email}}, {{ui:integrations.tracker.jiraToken}}, {{ui:integrations.tracker.jiraProject}}.
  - GitLab: `glab`이 설치되어 로그인되어 있으면 그것을 쓰고, 아니면 {{ui:integrations.tracker.gitlabToken}}을 넣습니다. {{ui:integrations.tracker.gitlabProject}}와 주소는 비우면 `origin`에서 읽습니다.
  - MightyWork에서 프로젝트 키(예: `MC`)를 입력합니다. MCP 허브의 `mightywork` 로그인(`https://mightywork.duckdns.org/mcp`)을 쓰거나 MCP 토큰을 입력합니다. 저장한 토큰이 우선이고, 허브 로그인은 허브에서 관리합니다. {{ui:integrations.tracker.test}}을 눌러 저장하고 연결을 확인하세요. {{ui:integrations.tab.mightywork}} 탭에서 키·제목·태그로 일감을 찾고 설명과 체크리스트를 확인한 뒤 입력창에 첨부하거나 새 창·워크트리에서 시작할 수 있습니다. 단계 변경과 PR 댓글은 기본으로 꺼져 있으며 사용하려면 쓰기 권한이 필요합니다. 목록에는 단계별로 최대 200건이 표시됩니다. 한도를 넘으면 검색 시 최대 10건을 추가로 확인합니다. {{ui:integrations.filter.mine}}에서는 목록 안에서만 검색합니다.
  - 여기에서 입력한 토큰은 OS 키체인(Mac 키체인, Windows 자격 증명)에만 저장되고 화면, 로그, 상태 파일에는 남지 않습니다. {{ui:integrations.tracker.test}}으로 확인하고 {{ui:integrations.auth.logout}}로 지웁니다.
- **목록**: 켠 트래커마다 탭이 생깁니다. {{ui:integrations.filter.mine}}, {{ui:integrations.filter.open}}, {{ui:integrations.filter.all}}로 거르고, 처음 고르는 칩은 {{ui:integrations.tracker.filter}}({{ui:integrations.tracker.filterMine}}, {{ui:integrations.tracker.filterOpen}})를 따릅니다.
- **{{ui:integrations.action.startWorktree}}**: 이슈마다 [자기 worktree](#pane-worktree)를 가진 창을 엽니다. Linear·Jira·GitLab 이슈의 브랜치는 `<접두>/<키>-<제목>`(예: `lin/ENG-123-fix-login`, `jira/PROJ-7-…`, `gl/12-…`)이고, GitHub 이슈는 `mighty/<창 id>`입니다. 이슈의 제목, 본문(Jira 본문은 Markdown으로 바꿉니다), 하위 항목, 링크가 첫 요청에 들어갑니다. worktree 막대에 연결된 이슈 칩이 보이고, 누르면 이슈를 엽니다.
- **PR**: Git 작업대에서 PR을 만들면 본문 끝에 이슈 링크가 붙습니다(본문을 비우면 커밋 제목 목록과 함께).
- **{{ui:integrations.tracker.writeBack}}**: 트래커마다 스위치로 켭니다. {{ui:integrations.tracker.writeStart}}, {{ui:integrations.tracker.writePr}}, {{ui:integrations.tracker.writeMerge}}, {{ui:integrations.tracker.commentPr}}(MightyWork 외에는 기본으로 켜짐). Linear는 팀의 시작(started)·완료(completed) 상태로, Jira는 이름이 맞는 전환으로, GitLab은 `In Progress`·`In Review` 라벨과 닫기로 옮깁니다. 쓴 결과는 창 기록에 남습니다. GitHub에는 쓰지 않습니다.

## 대화 갈라내기 {#fork}
쌓아 온 맥락을 그대로 두고 다른 방법을 시도하고 싶을 때, 창의 대화를 이어받은 새 창을 새 worktree에서 엽니다. 원본 창의 대화와 파일은 그대로입니다.

- **여는 곳**: 창의 ··· 메뉴 {{ui:fork.menu.pane}}, 또는 결과 블록 머리의 오른쪽 클릭 메뉴 {{ui:fork.menu.here}}(그 요청까지의 대화). 실행 중인 창은 끝난 뒤에 갈라낼 수 있습니다.
- **worktree**: 원본 창의 HEAD에서 `mighty/fork-<짧은 id>` 브랜치와 worktree를 만듭니다. 원본이 worktree 창이면 원본과 같은 기준 브랜치로 병합합니다. 복사할 파일, 준비 명령, `.mighty.yaml`, [포트 범위](#mighty-yaml)는 다른 worktree 창과 같습니다.
- **커밋 안 된 변경**: {{ui:fork.dialog.carry}}(기본 켬)를 두면 원본의 바뀐 파일과 새 파일을 새 worktree로 옮깁니다(`git stash create`로 원본을 건드리지 않고 만든 뒤 새 worktree에 적용합니다). gitignore에 걸린 파일은 옮기지 않습니다. 옮기지 못하면 원본은 그대로 두고, 새 창 기록에 이유를 남깁니다.
- **대화 이어받기**: Claude와 Codex는 첫 요청에서 CLI가 원본 세션을 새 세션으로 복제합니다(Claude `--fork-session`, Codex `exec fork`). 원본 세션은 바뀌지 않습니다. Antigravity, opencode, Hermes, pi와 마지막이 아닌 요청에서 갈라낸 경우에는 첫 요청 앞에 마지막 요청, 계획, 마지막 결과, 바뀐 파일 목록을 담은 요약(최대 12,000자, 비밀값으로 보이는 줄은 지움)을 붙입니다. CLI가 원본 세션을 찾지 못하면 다음 요청에 요약을 붙입니다.
- **표시**: 새 창은 사이드바에서 원본 아래에 들여 보이고, 창 위에 원본 이름과 원본 창으로 가는 단추가 있습니다. 휴대폰의 창 정보에도 `forkedFrom`으로 들어갑니다.
- **SSH 워크스페이스**: 갈라낸 창의 worktree는 그 머신에 생기고, 커밋 안 된 변경도 그 머신에서 옮깁니다(새 파일은 링크를 따라가지 않고 이미 있는 파일을 덮지 않습니다). Claude의 대화 기록도 그 머신에서 새 폴더 이름으로 복사합니다. 머신에 닿지 못하면 갈라내지 않고 이유를 알려 줍니다.

## 비교 실행 {#compare}
어려운 일은 여러 방법을 시도해 보고 가장 나은 것을 고르는 편이 빠릅니다. 한 요청을 여러 에이전트(또는 같은 에이전트 여러 번, 예: Claude 3개)에 같은 기준 커밋에서 동시에 맡기고, 결과를 나란히 비교해 하나를 병합합니다.

- **시작**: 입력창에 요청을 쓰고, 쉬고 있는 창은 보내기 단추의 오른쪽 클릭 메뉴, 실행 중인 창은 {{ui:composer.busySend.title}} 메뉴에서 {{ui:compare.menu}}을 고릅니다. 고르기 창에서 에이전트와 모델 행을 고르고({{ui:compare.picker.add}}, 같은 에이전트를 여러 번 넣을 수 있음), {{ui:compare.picker.base}}(기본은 HEAD, 이 브랜치의 최근 커밋 중에서), 원하면 {{ui:compare.picker.test}}(`.mighty.yaml`의 실행 액션이나 작업)를 고른 뒤 {{ui:compare.picker.start}}을 누릅니다.
- **고를 수 있는 에이전트**: 지금 자식을 만들 수 있는 에이전트(Claude, Codex, Antigravity 중 설치·로그인되어 있고 파일을 바꿀 수 있는 모드가 있는 것)만 보입니다. 행은 최대 4개입니다. 직접 연 자식과 `delegate`가 만든 자식은 개수 제한이 없지만, 비교 실행의 자식은 한 창에 4개까지 열립니다(그 창의 모든 비교 실행을 합쳐서, SSH 워크스페이스도 같음). 그래서 두 번째 비교 실행은 첫 번째 실행의 자식을 병합하거나 버리거나 닫기 전까지 남은 자리만큼만 고를 수 있습니다.
- **실행**: 행마다 [새 worktree에서 실행하기](#worktree)와 같은 자식 창이 같은 요청 글, 같은 기준 커밋, 자기 [포트 범위](#mighty-yaml)로 동시에 열립니다. 행에서 모델을 고르면 그 자식은 그 모델로 실행합니다. 한 행이 시작하지 못하면 그 열에 이유가 남고 나머지는 그대로 진행합니다.
- **예산**: 하루 예산을 정해 두었고 오늘 쓴 비용에 예상 비용을 더하면 넘을 것 같으면 시작 전에 경고합니다. 예상 비용은 사용량 장부의 최근 30일 기록에서 같은 에이전트·모델의 실행 한 번 평균을 자식마다 더한 대략값입니다(기록이 없으면 그 에이전트 평균, 그것도 없으면 자식마다 $1).
- **묶음 카드와 {{ui:compare.view.title}}**: 시작한 창 아래 사이드바에 묶음 카드가 생기고, 누르면 {{ui:compare.view.title}}가 열립니다. 열마다 에이전트와 모델, 상태, 기준 대비 바뀐 파일 수와 +/− 줄(`git diff --shortstat <기준>...<브랜치>`), 걸린 시간, 사용량 장부의 비용, 고른 테스트의 결과(자식이 보고하면 그 worktree에서 한 번 실행)가 보이고, {{ui:compare.action.open}}, {{ui:compare.action.diff}}, {{ui:compare.action.merge}}, {{ui:compare.action.discard}} 단추가 있습니다. 묶음은 창 상태에 저장되어 앱을 다시 켜도 열 수 있습니다.
- **고르기**: {{ui:compare.action.merge}}은 보고를 마친 자식만 할 수 있고, 카드의 병합과 같은 규칙과 머지 전 점검을 거칩니다. 병합이 끝나면 나머지 자식을 한꺼번에 폐기할지 묻습니다. 병합 되돌리기는 자식 카드에서 그대로 할 수 있습니다. {{ui:compare.view.dismiss}}는 카드만 지우고 자식은 남깁니다.
- 휴대폰의 창 정보에는 `compareRuns`로 들어가지만, 휴대폰 화면에는 아직 보이지 않습니다.
- **SSH 워크스페이스**: 자식마다 그 머신에 worktree 창이 하나씩 생겨 고른 커밋에서 시작하고, 요청이 그 창의 첫 실행이 됩니다. 그 머신에서 실행되는 에이전트(Claude, Codex, Antigravity, pi)만 고를 수 있습니다. 병합은 worktree 막대의 {{ui:paneWorktree.bar.commitMerge}}과 같고(머지 전 점검 포함), 폐기는 막대의 버리기와 같습니다. 테스트는 그 머신에서 `.mighty.yaml`의 실행 동작·태스크 중에서 고릅니다. 머신에 닿지 못하면 자식을 만들지 않고, 병합은 실패하고, 폐기는 멈춥니다.

## 포트, 실행 액션, 정리 명령 {#mighty-yaml}
저장소 맨 위의 `.mighty.yaml`에 worktree마다 쓸 포트, 실행 액션, worktree를 지울 때 돌릴 정리 명령을 적을 수 있습니다. 이 파일의 명령은 {{ui:projectTasks.title}} 창에서 {{ui:projectTasks.approve}}을 누른 뒤에만 실행되고, 파일이 바뀌면 다시 승인해야 합니다. 원격 워크스페이스에서는 쓰지 않습니다.

```yaml
version: 1
worktree:
  setup: npm ci
  teardown: docker compose down -v
  teardownTimeoutSeconds: 60
  ports: 10
run:
  dev:
    command: npm run dev -- --port $MIGHTY_PORT
  e2e:
    command: npm run test:e2e
    concurrent: false
    url: off
```

- **포트 범위**: worktree마다(메인 체크아웃도) 다른 곳과 겹치지 않는 포트를 `ports`개(기본 10개) 41000번부터 배정합니다. 다른 프로그램이 이미 듣고 있는 포트는 건너뜁니다. 배정은 앱 데이터 폴더의 `ports.json`에 남고, worktree를 지우면 돌려받습니다. 앱이 꺼진 사이 사라진 worktree의 포트는 다음 시작 때 돌려받습니다. `ports: 0`이면 배정하지 않습니다. 막대에 `:41010–41019`처럼 보입니다.
- **환경 변수**: 준비 명령, 정리 명령, 실행 액션, 작업, worktree 창의 에이전트에 `MIGHTY_PORT`(첫 포트), `MIGHTY_PORT_COUNT`, `MIGHTY_WORKTREE_NAME`, `MIGHTY_ROOT_PATH`(메인 체크아웃), `MIGHTY_WORKTREE_PATH`가 들어갑니다. 명령의 `$MIGHTY_PORT`는 셸이 풉니다(Windows의 cmd는 `%MIGHTY_PORT%`). `worktree.env`에서는 이 이름을 쓸 수 없습니다.
- **실행 액션(`run`)**: {{ui:projectTasks.title}} 창의 {{ui:projectTasks.runActions}} 절에 액션마다 상태와 {{ui:projectTasks.start}}·{{ui:projectTasks.stop}} 단추가 보입니다. 출력에서 `http://localhost:<포트>` 같은 주소를 찾으면 링크로 보여 주고(`url: auto`, 기본), 그 포트가 이 worktree의 범위 밖이면 {{ui:projectTasks.urlOutside}}이라고 알립니다. `url`에 주소를 적으면 그 주소를, `off`면 아무것도 보여 주지 않습니다. `concurrent: false`인 액션에는 {{ui:projectTasks.notConcurrent}} 표시가 붙고, 시작하면 같은 저장소의 다른 worktree에서 도는 같은 액션을 먼저 멈춥니다. 실행 중인 액션은 막대에도 보입니다.
- **정리 명령(`teardown`)**: worktree를 버리거나, 병합한 창을 닫아 worktree를 지울 때 먼저 그 worktree의 실행 액션을 멈추고 worktree 폴더에서 정리 명령을 실행합니다. `teardownTimeoutSeconds`(기본 60초) 안에 끝나지 않으면 멈춥니다. 실패하거나 멈춰도 worktree는 지우고, 결과는 창 기록과 {{ui:projectTasks.title}} 창에 남습니다.
- **개인 설정**: `.mighty.local.yaml`에 같은 키를 적으면 그 값이 우선합니다. 실행 액션은 이름별로 덮어씁니다.

## 턴 종료 검증 {#verify}
`.mighty.yaml`의 `verify`에 타입 검사, 린트, 단위 테스트 같은 명령을 적어 두면, 에이전트 창의 요청이 잘 끝날 때마다 그 명령을 실행해 결과를 확인합니다. 실패하면 실패 요약을 같은 에이전트에 다음 요청으로 보내 고치게 하고 다시 확인합니다. 다른 명령처럼 {{ui:projectTasks.title}} 창에서 {{ui:projectTasks.approve}}을 누른 뒤에만 실행되고, `verify`를 더하거나 바꾸면 다시 승인해야 합니다. 승인 전 목록에 `verify:` 줄로 명령이 그대로 보입니다.

```yaml
verify:
  commands:
    typecheck: npx tsc --noEmit
    test:
      command: npm test
      cwd: web
      timeoutSeconds: 600
  maxRounds: 2
  when: changed
  browser:
    runAction: dev
    paths: [/, /settings]
```

- **언제**: 요청이 정상으로 끝났을 때만입니다. 멈췄거나 실패했거나, 승인·질문을 기다리거나, 대기열에 다음 요청이 있으면 하지 않습니다. 위임한 자식 창, 비교 실행의 자식, 미러 창도 하지 않습니다. `when: changed`(기본)는 요청이 파일을 바꿨을 때만, `always`는 매번 확인합니다. 스냅샷으로 바뀐 것을 알 수 없는 폴더에서는 확인합니다.
- **어디서**: 요청이 일한 폴더(worktree 창이면 그 worktree)에서, `cwd`가 있으면 그 하위 폴더에서 순서대로 실행합니다. 실행 액션과 같은 환경 변수(`MIGHTY_PORT` 등)와 `worktree.env`가 들어갑니다. 명령마다 `timeoutSeconds`(기본 300초) 안에 끝나지 않으면 실패입니다. SSH 워크스페이스는 그 기계에서 실행하고, [샌드박스](approvals.md#sandbox)를 켠 워크스페이스는 에이전트 실행과 같은 샌드박스 안에서 실행합니다(샌드박스를 준비하지 못하면 실행하지 않습니다).
- **자동 수리**: 실패한 명령마다 출력의 마지막 40줄을 모아(비밀값으로 보이는 줄과 `worktree.env` 값은 지우고, 모두 6,000자 이내) "검증 실패 — 고쳐 주세요" 요청으로 보냅니다. 에이전트가 끝나면 다시 확인합니다.
- **멈추는 때**: 통과하면 끝납니다. 수리 요청을 `maxRounds`번(기본 2, 0–5) 보냈는데도 실패하거나, 수리 뒤에도 같은 오류(시간·숫자를 뺀 출력이 같음)가 나오거나, 사람이 그 창에 무엇이든 보내거나 실행을 멈추거나, 수리 요청이 정상으로 끝나지 않으면 멈춥니다. 사람이 멈춘 경우가 아니면 OS 알림과 휴대폰 알림으로 알려 줍니다. `maxRounds: 0`이면 확인만 하고 고쳐 달라고 하지 않습니다. [하루 예산](settings.md#schedules)은 넘어도 경고만 하고 수리를 멈추지 않습니다.
- **브라우저 점검(`browser`)**: [프리뷰](terminal-files-browser.md#live-preview)와 같은 순서로 브라우저를 선택합니다. Mac에서는 Chrome for Testing을 먼저 찾습니다. 별도 프로필로 창 없이 실행해 개발 서버의 `paths`(기본 `/`)를 열고 콘솔 오류, 잡히지 않은 예외, 실패한 요청(4xx·5xx, 네트워크 오류), 접근성 트리 요약과 스크린샷을 남깁니다. 주소는 `url`(이 컴퓨터의 주소만)이나 `runAction`으로 고른 실행 액션이 출력한 주소이고, 이 worktree의 [포트 범위](#mighty-yaml)나 그 실행 액션의 포트가 아닌 주소는 열지 않습니다. 브라우저를 내려받지 않으며, 설치된 것이 없으면 그렇다고 적고 나머지 확인은 그대로 합니다. 에이전트도 `mighty_browser_check` 도구로 같은 점검을 스스로 할 수 있습니다. 점검의 스크린샷은 창마다 따로 보관하고, 에이전트가 도구로 부르면 그림으로 받습니다(`viewport`는 desktop·phone, `theme`은 light·dark). 페이지가 이 worktree 밖의 주소로 옮겨 가려 하면 막고 그 페이지를 실패로 적습니다.
- 결과는 결과 카드의 [검증 영수증](agent-pane.md#verify-receipt)에 남습니다.

## Claude에게 나눠 맡기기 {#delegate}
부모 창의 대화와 실행 결과에서 **통합 보고**를 확인하세요. 요청마다 자식 창별 최신 차수와 승인 대기, 시작 실패를 표시합니다. **전체 기록**을 펼치면 받은 순서대로 이전 알림과 원문을 볼 수 있습니다. 대화에서는 앞선 답변도 원래 위치에 다시 나타납니다. 새 요청을 보내면 따로 모읍니다.

Claude나 Codex 창(부모)이 일을 나눠 다른 창(자식)에게 맡길 수도 있습니다. 다른 에이전트를 지정하지 않으면 자식은 부모와 같은 에이전트입니다. 자식이 보고하면 부모가 알림을 받아 보고서를 읽고, 결과를 병합할지 정합니다. Claude와 Codex 부모 모두 Mac 앱과 Windows 앱에서 됩니다.

1. git 저장소 폴더를 작업 공간으로 열고 Claude 창을 엽니다. 이 창이 부모입니다.
2. "delegate 도구로 Mighty 자식 창 두 개를 열어 이 일을 나눠 맡겨"처럼 도구 이름을 넣어 요청합니다. 그냥 "나눠서 해"라고 하면 Claude가 자기 안의 하위 에이전트로 처리할 수 있습니다.
3. 자식 창이 부모 옆에 열리고, 사이드바에서 부모 아래 한 칸 들여 보입니다.

- 부모가 쓰는 도구는 `delegate`(맡기기. `agent`로 자식의 에이전트를 `claude`, `codex`, `antigravity` 중에서 지정할 수 있습니다), `list_children`(자식 목록), `child_status`(상태와 보고서 읽기), `merge`(병합), `follow_up`(후속 지시), `discard`(폐기)입니다. `discard`는 잃을 것이 없는 자식만 폐기하고, 병합하지 않은 작업이 있는 자식은 사람만 카드에서 폐기합니다([폐기하기](#discard)).
- 자식마다 브랜치 `mighty/<자식 id>`와 worktree(Mac은 `~/.mightycode/worktrees/<자식 id>`, Windows는 `%USERPROFILE%\.mightycode\worktrees\<자식 id>`)가 생깁니다. 자식은 부모의 마지막 커밋에서 시작합니다.
- 맡긴 일은 TASK.md에, 결과는 REPORT.md에 적힙니다. 두 파일은 worktree 안의 git이 무시하는 폴더에 있어 커밋되지 않습니다.
- 자식의 권한 모드는 부모가 고른 모드이고, 부모 창의 모드보다 넓을 수 없습니다. 다른 에이전트의 자식은 부모의 모드가 하지 않는 일을 할 수 없습니다. 부모의 모드가 묻지 않고 파일을 바꿀 때만(편집 수락·auto 모드의 Claude, {{ui:permission.label.onRequest}}·{{ui:permission.label.acceptEditsCodex}} 모드의 Codex, {{ui:permission.label.acceptEdits}} 모드의 Antigravity, {{ui:permission.label.fullAccess}} 모드의 모든 에이전트) 묻지 않고 파일을 바꾸고, 부모의 모드가 파일을 바꿀 수 있을 때만 물어본 뒤 파일을 바꾸며, 부모의 모드가 묻지 않고 셸 명령을 실행할 때만(auto 모드의 Claude, {{ui:permission.label.defaultCodex}}·{{ui:permission.label.acceptEditsCodex}} 모드의 Codex, {{ui:permission.label.fullAccess}} 모드의 모든 에이전트) 묻지 않고 실행하고, {{ui:permission.label.fullAccess}} 모드 아래에서만 전체 권한을 가집니다. 그래서 셸 명령 전에 묻는 Claude의 편집 수락 모드 아래에서 Codex 자식은 {{ui:permission.label.acceptEditsCodex}} 모드가 아니라 {{ui:permission.label.onRequest}} 모드를 받고, 계획 모드나 수동 모드의 Claude 창에는 Codex·Antigravity 자식을 둘 수 없습니다. 넓히는 것은 사람만, 실행과 실행 사이에 자식 창 입력창의 권한 메뉴나 휴대폰 설정에서 할 수 있습니다.
- 자식 창은 부모 창과 같은 보기({{ui:graph.view.diagram}}, {{ui:graph.view.timeline}} 중 같은 것)로 열립니다.
- 부모는 자식의 승인 카드에 답하지 못합니다. 자식 창에 카드가 뜨면 그 창에서 직접 답하세요.
- 부모 하나가 `delegate` 도구로 만들 수 있는 열린 자식 수에는 제한이 없습니다. 자식은 다시 위임하지 못합니다. 끝난 자식 창은 닫거나 폐기해 정리하세요. 디스크 여유가 10 GB보다 적으면 맡기기가 거절됩니다.
- 부모는 알림으로 자식의 보고를 알게 되고([알림과 보류](#notices)), `follow_up`으로 후속 지시를 보내고([후속 지시](#follow-up)), `merge`로 병합합니다([병합하기](#merge)).

### 처음부터 들어 있는 조율 안내 {#multi-agent}
앱을 처음 설치하면 {{ui:sharedMemory.open}}의 {{ui:sharedMemory.tab.user}} 탭에 `multi-agent` 기억이 하나 들어 있습니다. 에이전트가 직접 코드를 고치는 대신 새 일을 자식 창에 맡기고, 보고를 검사해 병합하고, 병합한 자식 창을 폐기하게 하는 안내입니다. 모든 워크스페이스의 에이전트 실행에 함께 전달됩니다.

- 자식 창, 봇, 루프로 실행 중이거나 `delegate` 도구를 쓸 수 없을 때(예: git 저장소가 아닌 폴더)는 맡은 일을 직접 하라고 적혀 있습니다.
- [워크스페이스 머리](layout.md#header-tools)의 {{ui:header.tools}} 메뉴에서 {{ui:sharedMemory.open}}를 열어 내용을 고치거나 지웁니다. 남겨 두되 전달하지 않으려면 {{ui:sharedMemory.autoInject}}을 끕니다. 지운 안내는 다시 생기지 않습니다.
- 처음 실행할 때의 앱 언어로 들어가고, 앱 언어를 바꿔도 내용은 그대로입니다. 이미 쓰던 앱을 업데이트할 때는 넣지 않습니다.
- 사용자 공통 메모리를 다른 기기와 맞추면, 그 기기에서 쓴 `multi-agent`(썼다가 지운 것도)가 손대지 않은 이 안내를 대신합니다. 손대지 않은 이 안내를 지우면 이 기기에서만 지워집니다.

## Codex와 Antigravity {#agents}
마이티 오케스트레이션은 Codex와 Antigravity 창에서도 됩니다. 기본으로 자식은 부모의 에이전트로 실행됩니다. Codex 창의 자식은 Codex 창이고, Antigravity 창의 자식은 Antigravity 창입니다.

어느 에이전트든 세 에이전트 중 아무 에이전트의 자식이나 둘 수 있습니다. 실행 중 {{ui:composer.busySend.title}}나 대기열 행의 에이전트 선택에서 고르거나([새 worktree에서 실행하기](#worktree)), Claude나 Codex 부모가 `delegate`의 `agent`(`claude`, `codex`, `antigravity`)로 지정합니다. 자식은 아래에 적은 자기 에이전트의 규칙대로 일합니다. 모드도, 작업을 누가 커밋하는지도(Claude 자식은 스스로 커밋하고, Codex·Antigravity 자식의 작업은 앱이 커밋합니다) 자식의 에이전트를 따릅니다. 알림과 병합은 부모의 에이전트를 따릅니다. `delegate`는 모르는 에이전트(`agent_unknown`), 설치되어 있지 않거나 로그인하지 않은 에이전트(`agent_unavailable`), 자식 에이전트의 모드가 아니거나, 그 모드에서 파일을 바꿀 수 없거나, 부모의 모드보다 많은 일을 할 수 있는 모드를 거절합니다(모드를 비교하는 방법은 [Claude에게 나눠 맡기기](#delegate)에 있습니다).

- **자식이 일할 수 있는 모드**: 자식은 부모의 권한 모드로 시작하므로, Codex와 Antigravity 창은 자식이 파일을 바꿀 수 있는 모드에서만 {{kbd:⌘Enter}}로 자식을 띄웁니다. Codex는 {{ui:permission.label.acceptEditsCodex}}·{{ui:permission.label.onRequest}}·{{ui:permission.label.fullAccess}} 모드, Antigravity는 {{ui:permission.label.acceptEdits}}·{{ui:permission.label.fullAccess}} 모드입니다. 그 밖의 모드에서는 {{kbd:⌘Enter}}가 예전처럼 요청을 대기열에 넣습니다.
- **Codex** 창에는 {{ui:permission.label.acceptEditsCodex}} 모드와 {{ui:permission.label.fullAccess}} 모드에서만 위임 도구가 붙습니다. {{ui:permission.label.defaultCodex}} 모드에서는 Codex가 도구를 거절하고, {{ui:permission.label.onRequest}} 모드에서는 앱이 보여 줄 수 없는 방식으로 묻기 때문입니다. `delegate`는 파일을 바꿀 수 없는 자식 모드를 거절합니다. Codex는 실행이 {{ui:permission.label.fullAccess}} 모드로 시작했을 때만 `merge`를 부를 수 있고, 그렇지 않으면 거절되므로(`merge_human_only`) 카드에서 병합합니다. 실행 중인 Codex 턴은 글을 받지 못하므로, 실행 중인 Codex 부모에게 가는 알림은 그 실행이 정상으로 끝난 뒤 다음 실행으로 가고, 중지나 오류로 끝나면 보류됩니다.
- **Antigravity** 창에는 위임 도구가 없습니다(Antigravity는 전역 설정에서만 도구를 받는데, 앱은 그 설정을 바꾸지 않습니다). 자식은 {{kbd:⌘Enter}}, {{ui:queue.worktree}} 버튼, {{ui:composer.busySend.title}}로만 띄웁니다.
- Codex와 Antigravity 자식은 {{ui:permission.label.fullAccess}} 모드가 아니면 자기 worktree에서 커밋할 수 없어서, 변경을 그대로 두라는 안내를 받습니다. 자식의 실행이 REPORT.md가 바뀐 채 정상으로 끝나면 앱이 변경을 자식 브랜치에 커밋하고(`mighty: <자식 id> report r<n>`) 그 커밋에서 보고를 기록합니다. 중지나 오류로 끝나면 다음 정상 종료를 기다립니다. .gitignore가 빼는 새 파일, 비밀 정보처럼 보이는 새 파일(`.env*`, `*.pem`, `*.key`, `*.pfx`, `*.p12`, `*.ppk`, `id_rsa*`, `id_ed25519*`, `id_ecdsa*`, `id_dsa*`, `credentials*`, `secrets.*`, `.npmrc`, `.pypirc`), 5 MB를 넘는 새 파일은 커밋하지 않고, 뒤의 두 가지는 자식 창에 이름을 알립니다. 커밋에는 git에 설정한 이름과 이메일을 쓰고(없으면 실패하고 창에 그렇게 알립니다) 서명하지 않습니다. worktree에 풀리지 않은 병합 충돌이 있으면 아무것도 커밋하지 않고 창에 그렇게 알립니다.
- 카드의 병합이 충돌로 거절되면 커밋할 수 있는 자식({{ui:permission.label.fullAccess}} 모드)에게만 충돌을 풀라고 요청합니다. 그렇지 않으면 자식을 {{ui:permission.label.fullAccess}} 모드로 바꾼 뒤 자식 창에서 요청하거나, 그 worktree의 터미널에서 직접 충돌을 풀고 커밋하세요.
- 저장소의 하위 폴더를 작업 공간으로 연 경우, Codex 자식은 REPORT.md가 있는 worktree 맨 위 폴더에도 쓸 수 있고, Antigravity 자식에게는 그 폴더가 추가됩니다.

## 자식의 상태 {#states}
사이드바에서 자식마다 상태가 보입니다.

| 상태 | 뜻 |
|---|---|
| {{ui:delegation.child.state.creating}} | worktree와 창을 만드는 중입니다. |
| {{ui:delegation.child.state.running}} | 일하고 있습니다. |
| {{ui:delegation.child.state.waiting}} | 승인이나 질문에 사람의 답을 기다립니다. |
| {{ui:delegation.child.state.reported}} | REPORT.md를 남기고 실행을 마쳤습니다. 병합할 수 있습니다. 보고한 뒤의 실행이 아무것도 바꾸지 않고 끝나도 이 상태로 남습니다. |
| {{ui:delegation.child.state.merged}} | 부모 브랜치에 병합되었습니다. |
| {{ui:delegation.child.state.ended}} | 새 보고 없이 실행이 끝났습니다. |
| {{ui:delegation.child.state.interrupted}} | 앱을 끄는 바람에 실행이 끊겼습니다. |
| {{ui:delegation.child.state.failed}} | 자식 창을 시작하지 못했습니다. |
| {{ui:delegation.child.state.closed}} | 창이 닫혔습니다. 병합하지 않은 채 닫았거나 닫을 때 worktree가 남았으면 폐기할 때까지 목록에 남고, 병합한 뒤 닫았으면 목록에서 사라집니다. |

자식이 새 실행을 시작하면 {{ui:delegation.child.state.reported}} 상태가 풀리고, 다시 보고하면 다음 보고 번호가 붙습니다. 자식이 보고 없이 끝났다면 자식 창에 커밋하고 REPORT.md를 쓰라고 다시 요청하세요.

## 병합하기 {#merge}
자식의 결과를 부모 브랜치에 넣는 방법은 둘입니다.

1. **카드의 {{ui:delegation.card.merge}} 단추**: 사람이 누릅니다. 직접 띄운 자식은 이 방법으로만 병합합니다. 빨리 감기(fast-forward)가 되면 그렇게 하고, 안 되면 병합 커밋을 정확히 하나 만듭니다. 먼저 충돌을 미리 살펴 보고, 거절되면 그 이유를 카드에 보여 줍니다.
   자식이 아직 일하는 중이거나, 부모 창이 실행 중이거나, 부모 폴더에 커밋하지 않은 변경이 있으면 거절하지 않고 병합을 예약합니다. 카드에 무엇을 기다리는지 나오고, 그것이 끝나면 저절로 병합됩니다. 자식이 새 보고 없이 끝나면 예약이 취소됩니다. 자식을 만들 때의 부모 브랜치가 그 뒤 지금 체크아웃된 브랜치(예: main)에 병합됐거나 지워졌다면, 지금 브랜치에 병합합니다. 부모의 `merge` 도구도 이렇게 브랜치를 따라갑니다.
   병합이 되면 worktree에 커밋하지 않은 파일이 없을 때 자식 창을 닫고 worktree와 브랜치를 바로 지웁니다. 남은 파일이 있으면 그 목록과 함께 지울지 묻습니다. 다른 창이 떠 있으면 그 창이 닫힌 뒤에 묻고, 여러 자식을 잇달아 병합하면 하나씩 묻습니다. 자식 worktree 안에 다른 worktree가 있거나 git이 답하지 못하면 예전처럼 바로 폐기할지 묻고, {{ui:delegation.mergedDiscard.confirm}}를 고르면 자식 창을 닫고 worktree와 브랜치를 지웁니다. 병합된 내용은 부모 브랜치에 그대로 남지만, 그 병합은 더 이상 되돌릴 수 없습니다. {{ui:delegation.mergedDiscard.later}}를 고르면 카드가 그대로 남습니다.
   충돌로 거절되면 앱이 자식 창에 부모 브랜치를 가져와 충돌을 풀고, 커밋하고, 다시 보고하라고 요청합니다. 카드에 그렇다고 나오고 자식은 {{ui:delegation.child.state.running}} 상태가 됩니다. 자식이 다시 보고하면 저절로 병합됩니다. 이 요청은 보고마다 한 번만 갑니다. 자식 창이 지금 실행을 시작하지 못하면 보내지 않고 거절 이유만 카드에 남으며, 다음에 병합할 때 다시 시도합니다. 요청을 받고도 시작하지 못했거나, 자식이 계획 모드여서 계획만 세우고 끝났다면, 자식 창에 직접 충돌을 풀고 다시 보고하라고 요청하세요. Codex와 Antigravity 자식에게는 {{ui:permission.label.fullAccess}}일 때만 요청합니다([Codex와 Antigravity](#agents)).
2. **부모의 `merge` 도구**: Claude에게 맡긴 자식만 됩니다. 빨리 감기만 합니다. 부모는 `child_status`가 준 자식의 head를 함께 넘깁니다. 자식이 아직 보고하지 않았거나, 자식이나 부모 폴더에 커밋하지 않은 변경이 있거나, 자식의 head가 움직였거나, 부모 브랜치가 그새 더 나아갔거나(갈라짐), 부모 브랜치가 체크아웃되어 있지 않으면 거절하고 아무것도 바꾸지 않습니다. 이 도구에 승인 카드가 뜨는지는 부모 창의 권한 모드에 따릅니다. Codex 부모는 실행이 {{ui:permission.label.fullAccess}} 모드로 시작했을 때만 쓸 수 있고, 다른 모드에서는 `merge_human_only`로 거절되므로 카드에서 병합합니다.
   병합이 되면 카드로 병합했을 때와 똑같이 자식을 정리합니다. 커밋하지 않은 파일이 없으면 묻지 않고 자식 창과 worktree, 브랜치를 지우고, 남은 파일이 있으면 묻습니다. 자식을 지운 뒤에는 이 병합을 {{ui:delegation.card.undo}} 단추로 되돌릴 수 없습니다. 부모는 그 뒤에도 `child_status`로 보고서를 읽을 수 있습니다.

> [!tip]
> 자식 하나를 병합하면 부모 브랜치가 앞으로 가므로, 나머지 자식은 보통 `merge` 도구에서 갈라짐으로 거절됩니다. 그때는 카드의 {{ui:delegation.card.merge}} 단추로 병합하세요.

병합한 뒤 자식을 바로 정리하지 않았다면(남은 파일이 있어 남겨 두었을 때 등), 자식이 새 실행을 시작하기 전까지는 창이 열려 있는 동안 카드에 {{ui:delegation.card.undo}} 단추가 남습니다. 병합한 자식 창을 닫으면 카드도 목록에서 사라지므로, 되돌릴 생각이 있으면 창을 닫기 전에 되돌리세요. 부모 브랜치가 그 병합에 머물러 있고, 부모 창이 쉬고 있고, 커밋하지 않은 변경이 없을 때만 됩니다. 되돌리면 파일이 병합 전으로 돌아가고, 창이 열린 자식은 다시 {{ui:delegation.child.state.reported}} 상태가 됩니다.

> [!note]
> 병합은 됐는데 위임 기록을 저장하지 못하면 카드가 그렇다고 알려 줍니다. 병합은 그대로이고, 기록은 다음에 저장할 때 다시 씁니다.

## 폐기하기 {#discard}
카드의 {{ui:delegation.card.discard}} 단추는 자식의 worktree와 브랜치를 병합하지 않은 작업까지 함께 지웁니다. 병합하지 않은 작업은 사람만 폐기할 수 있고, 부모는 하지 못합니다. 병합한 자식은 병합 직후에 묻는 창에서도 폐기할 수 있습니다([병합하기](#merge)).

- 확인 창({{ui:delegation.discard.title}})이 자식 worktree 안에 들어 있어 함께 지워질 다른 worktree를 모두 보여 줍니다.
- 그 목록을 확인할 수 없으면 확인 창에 폐기 단추가 나오지 않고, 아무것도 멈추거나 지우지 않습니다.

> [!tip]
> 앱은 병합하지 않은 작업을 스스로 지우지 않습니다. 병합하지 않은 작업이 사라지는 길은 사람이 누르는 폐기뿐입니다.

부모의 `discard` 도구는 잃을 것이 없는 자식만 폐기합니다. 조사만 하고 커밋하지 않은 자식을 정리할 때 씁니다. 다음이 모두 맞아야 하고, 하나라도 맞지 않거나 git이 답하지 못하면 거절하고 아무것도 바꾸지 않습니다.

- 그 부모가 맡긴 자식입니다. 직접 띄운 자식은 거절합니다(`human_started`).
- 보고를 마쳤거나 병합되었고, 실행 중이 아니며 기다리는 후속 지시가 없습니다.
- 자식의 커밋이 모두 부모 브랜치에 들어 있습니다. 커밋이 없는 자식도 됩니다. 병합하지 않은 커밋이 있으면 `discard_human_only`로 거절합니다.
- worktree에 커밋하지 않은 파일이 없고, 안에 다른 worktree도 없습니다. `skip-worktree`나 `assume-unchanged`로 숨긴 수정도 커밋하지 않은 파일로 봅니다. git이 무시하는 파일은 빌드 결과나 설치한 패키지처럼 도구가 만든 것만 worktree와 함께 지우고, 나머지는 커밋하지 않은 파일로 봅니다. 설치한 npm 패키지 안에서 고치거나 더한 파일도 그렇습니다.
- 자식의 브랜치를 다른 worktree가 체크아웃하고 있지 않습니다.
- 부모가 `merge` 도구를 쓸 수 있는 모드입니다. Codex 부모는 실행이 {{ui:permission.label.fullAccess}} 모드로 시작했을 때만 됩니다.

## 창 닫기와 정리 {#close}
- **병합된 자식 창을 닫으면** 작업이 모두 병합되어 있고 남은 변경이 없을 때 앱이 worktree와 브랜치를 정리하고, 그 자식은 사이드바에서 사라집니다. 브랜치는 그 커밋이 모두 부모 브랜치에 들어 있을 때만 지우고, 원격에 올린 브랜치는 건드리지 않습니다. 조건이 맞지 않으면 창만 닫히고 worktree는 남으며, 카드도 남아 무엇이 남았는지 알려 줍니다.
- **정리가 중간에 멈추면**(다른 프로그램이 파일을 열어 둔 경우 등) 무엇이 남았는지 알려 줍니다. 카드의 {{ui:delegation.card.discard}} 단추로 나머지를 지웁니다.
- **병합하기 전에 자식 창을 닫으면** 앱에서는 더 이상 병합할 수 없습니다. 카드에는 폐기만 남고, 브랜치와 worktree는 폐기할 때까지 그대로 있습니다.
- **열린 자식이 있는 부모 창을 닫으면** 데스크톱 앱에서 먼저 묻습니다({{ui:delegation.parentClose.title}}). 부모 창만 닫히고 자식은 계속 일합니다.
- 부모가 닫힌 자식은 사이드바의 {{ui:delegation.tree.parentClosed}} 항목 아래 카드로 남습니다. 그 자식의 알림은 카드에 보류되어 개수가 보이고, 후속 지시는 더 받지 않습니다.
- 열린 자식이 있거나 정리되지 않은 자식 worktree가 남은 작업 공간은 제거할 수 없습니다.
- {{platform:windows}} 자식 worktree 안에 정션이나 심볼릭 링크(예: 링크로 만든 `node_modules`)가 있으면, 병합된 자식 창을 닫아도 앱이 worktree를 정리하지 않고 남깁니다. 링크를 따라가 그 대상 폴더까지 지우는 일을 막기 위해서입니다. 이때는 카드의 {{ui:delegation.card.discard}} 단추로 지웁니다. 폐기는 링크 자체만 먼저 떼고, 링크가 가리키는 폴더는 건드리지 않습니다.

![[delegation-parent-closed]]

## 알림과 보류 {#notices}
Claude에게 맡긴 자식이 보고하거나 시작하지 못하면 부모에게 알림이 한 번 갑니다. 부모가 시작한 실행(처음 맡긴 일이나 후속 지시)이 보고 없이 끝날 때도 알림이 갑니다. 알림은 `[Mighty Code notice …]`로 시작하는 짧은 안내일 뿐이고, 보고서 내용은 부모가 `child_status`로 읽습니다. 직접 띄운 자식은 알림을 보내지 않습니다. Antigravity 자식이 허용되지 않은 작업을 스스로 거절하고 멈췄다면, 그 알림은 '보고 없이 끝남'이 아니라 '허용 대기'라고 알려 줍니다. 부모는 `child_status`의 `permission`에서 거절된 작업, 그때의 권한, 지금의 권한을 봅니다. 자식 창의 카드에서 허용하거나 권한을 바꾼 뒤 부모가 후속 지시를 보내면 이어서 일합니다.

- 부모가 Claude로 실행 중이면 알림이 그 실행에 바로 전달되고, 부모의 마이티 보기에 주황색 {{ui:graph.block.delegationNotice}} 블록으로 보입니다. 부모가 답을 마친 뒤에 도착한 알림도 같은 블록으로 보이고, 그 알림에 Claude가 한 답은 부모 요청의 결과에 붙지 않고 새 {{ui:graph.block.delegationNotice}} 다이어그램으로 열립니다. 실행 중인 Codex 부모는 그 실행이 정상으로 끝난 뒤 다음 실행으로 받습니다.
- 부모가 앱을 연 뒤 정상으로 끝나 쉬고 있으면 알림이 다음 실행을 시작합니다.
- 그 밖의 경우에는 알림이 보류됩니다. 멈춘 뒤, 오류 뒤, 앱을 다시 연 뒤, CLI 업데이트 중이 그렇습니다. 이미 보류된 항목이 있으면 새 알림도 그 뒤에 보류되어 순서가 지켜집니다.

보류된 알림은 부모 입력창 위 대기열 맨 위에 핀 표시가 붙은 행으로 보입니다. 이 행에는 지우기 단추가 없고, 보통 대기 요청과 달리 멈추거나 앱을 다시 열어도 남습니다.

![[delegation-held]]

- 다음에 무언가를 보내면 보류된 항목이 모두, 오래된 것부터, 내 글 앞에 붙어 실행 하나로 들어갑니다.
- 보류된 행 가운데 맨 위 행의 {{ui:queue.runNow}} 단추를 누르면 보류된 항목 전부를 실행 하나로 이 창에 보냅니다. 나머지 보류된 행에는 단추가 없습니다. 새 worktree를 여는 {{ui:queue.runNow}}은 보류된 항목을 이 창에 그대로 남겨 둡니다. 항목이 보류되어 있는 동안에는, 원래 실행 중인 Claude에 바로 들어갈 수 있는 요청도 보류된 항목이 전달될 때까지 흐리게 표시됩니다.
- 알림은 앱을 다시 열어도 정확히 한 번만 전달됩니다. 보류된 행은 휴대폰 대기열에도 보이고, 휴대폰에서 보내도 함께 전달됩니다.

## 후속 지시 {#follow-up}
부모는 `follow_up` 도구로 Claude에게 맡긴 자식에게 후속 지시를 두 번까지 보낼 수 있습니다. 후속 지시는 알림과 같은 규칙으로 자식 창에 전달되고, 하나에 48 KiB까지입니다. 사람은 자식 창의 입력창에 직접 쓰면 되고, 횟수 제한이 없습니다.

## 켜고 끄기 {#enable}
{{platform:mac}} 끄지 않는 한 켜져 있습니다. 설정의 {{ui:settings.nav.general}} 탭 {{ui:settings.agents.sectionTitle}} 항목에서 {{ui:settings.delegation.toggle}}을 켜고 끕니다. 앱을 다시 열지 않아도 다음에 시작하는 실행부터 적용됩니다. 같은 스위치가 defaults 키 `delegation.enabled`이므로 터미널에서 다음 명령으로 꺼도 되고, `defaults delete dev.mightycode.native delegation.enabled`로 다시 켭니다.

```sh
defaults write dev.mightycode.native delegation.enabled -bool false
```

{{platform:mac}} 예전 버전은 그 키를 켜야만 켜졌고, 끄는 방법이 `defaults delete …`였습니다. 이제 그렇게 하면 켜진 채로 남으므로, 계속 꺼 두려면 설정에서 {{ui:settings.delegation.toggle}}을 끄세요.

{{platform:windows}} 끄지 않는 한 켜져 있습니다. 설정의 {{ui:settings.nav.general}} 탭 {{ui:settings.agents.sectionTitle}} 항목에서 {{ui:settings.delegation.toggle}}을 켜고 끕니다. 앱을 다시 열지 않아도 다음에 시작하는 실행부터 적용됩니다. 같은 스위치가 `HKEY_CURRENT_USER\Software\MightyCode` 아래의 `delegation.enabled` 값(REG_DWORD)이라서, 0이면 꺼지고 값이 없거나 다른 값이면 켜집니다. 그래서 명령 프롬프트나 PowerShell에서 다음 명령으로 꺼도 되고, `reg delete "HKCU\Software\MightyCode" /v delegation.enabled /f`로 다시 켭니다.

```
reg add "HKCU\Software\MightyCode" /v delegation.enabled /t REG_DWORD /d 0 /f
```

{{platform:windows}} 예전 버전은 그 값을 1로 넣어야만 켜졌습니다. 그때 넣어 둔 1은 켜진 상태를 그대로 둡니다.

- 켜면 Claude나 Codex 창에서 새 실행을 시작할 때마다 위임 도구가 붙습니다. 이미 돌고 있는 실행에는 붙지 않습니다.
- 끄면 도구만 떨어지고 {{kbd:⌘Enter}}는 {{kbd:Enter}}처럼 요청을 대기열에 넣습니다. 이미 있는 자식 창과 카드, 정리는 그대로 동작합니다.

## 한도와 지원 범위 {#limits}
| 항목 | 한도 |
|---|---|
| 부모 하나의 열린 자식 | 직접 띄운 자식·`delegate`로 만든 자식은 제한 없음, 비교 실행은 4개 |
| 위임 깊이 | 한 층(자식은 다시 자식을 만들지 못함) |
| 자식 하나의 후속 지시(`follow_up`) | 2개, 하나에 48 KiB |
| 맡기는 일(TASK.md, 직접 띄운 요청) | 64 KiB |
| 필요한 디스크 여유 | 10 GB |

- 자식은 부모와 같은 에이전트로 실행되고, 다른 에이전트로도 실행됩니다([Codex와 Antigravity](#agents)). Claude와 Codex 창은 delegate 도구로도 자식을 만들고, Antigravity 창은 도구 없이 {{kbd:⌘Enter}}, {{ui:queue.worktree}} 단추, {{ui:composer.busySend.title}}, {{ui:queue.runNow}}으로만 만듭니다([Codex와 Antigravity](#agents)).
- Mac 앱과 Windows 앱 모두 기본으로 켜져 있고 설정에 스위치가 있습니다([켜고 끄기](#enable)). 휴대폰에는 새 화면이 없고, 보류된 행은 휴대폰 대기열에도 보입니다.
