---
title: 설정
order: 9
section: settings
---
{{ui:menu.settings}}({{kbd:⌘,}})이나 사이드바 아래의 설정 단추로 엽니다. 왼쪽에서 탭을 고르고, {{ui:settings.closeButton}} 단추나 {{kbd:Esc}}로 닫습니다. 마지막에 본 탭을 기억합니다. 탭은 {{ui:settings.nav.general}}, {{ui:settings.nav.models}}, {{ui:settings.nav.styles}}, {{ui:settings.remote.navTitle}}, {{ui:settings.nav.companion}}, {{ui:settings.nav.tools}}, {{ui:settings.nav.about}}, {{ui:settings.nav.labs}} 순서입니다.

## 일반 {#general}
{{ui:settings.nav.general}} 탭의 {{ui:settings.display.sectionTitle}} 항목에서 앱의 모양을 바꿉니다.
- {{ui:settings.display.themeLabel}}: {{ui:settings.display.themeDarkWindows}} 또는 {{ui:settings.display.themeLightWindows}}. 사이드바 아래 단추로도 바꿉니다.
- {{ui:settings.display.languageLabel}}: 앱의 언어. [언어 바꾸기](getting-started.md#language)를 보세요.

![[settings-general]]

### 글자 크기와 글꼴 {#text}
같은 탭의 {{ui:settings.text.sectionTitle}} 항목에서 앱 전체의 글자를 바꿉니다.
- {{ui:settings.text.sizeLabel}}: 85%에서 150% 사이에서 고릅니다. 대화, 입력창, 사이드바, 설정, 터미널이 함께 커지고 작아집니다.
- {{ui:settings.text.uiFontLabel}}: 사이드바, 메뉴, 단추, 설정 같은 앱 화면의 글꼴입니다. 이 컴퓨터에 설치된 글꼴 가운데 고르고, {{ui:settings.text.fontSystem}}은 운영체제의 기본 글꼴(Mac은 macOS 글꼴, Windows는 Segoe UI)입니다.
- {{ui:settings.text.transcriptFontLabel}}: 에이전트의 답, 내가 보낸 말, 입력창, 마이티 카드와 보드의 본문 글꼴입니다. {{ui:settings.text.sameAsInterface}}로 두면 화면 글꼴을 따라갑니다.
- {{ui:settings.text.codeFontLabel}}: 코드 블록, 인라인 코드, 도구 출력과 명령 줄, 터미널 창의 글꼴입니다. 고정폭 글꼴만 고를 수 있습니다. 설치된 고정폭 글꼴과 함께 JetBrains Mono, D2Coding, Fira Code, Cascadia Code·Cascadia Mono, Consolas 같은 코딩 글꼴이 설치되어 있으면 나옵니다. 맨 위의 기본값은 Mac에서는 코드에 SF Mono, 터미널에 Menlo를, Windows에서는 Cascadia Mono(없으면 Consolas)를 씁니다. Mac에서 고른 글꼴이 없어지면 터미널은 Menlo로 돌아갑니다. 열려 있는 터미널에도 바로 적용됩니다. 경로, 버전, 개수 같은 앱 화면의 고정폭 글자는 시스템 고정폭 글꼴을 그대로 씁니다.
- 글꼴마다 아래에 그 글꼴로 쓴 한 줄 미리 보기가 나옵니다.
- {{ui:settings.text.reset}} 단추는 크기와 세 글꼴을 처음 상태로 되돌립니다.

Mac에서는 보기 메뉴의 {{ui:menu.textBigger}}({{kbd:⌘=}}), {{ui:menu.textSmaller}}({{kbd:⌘-}}), {{ui:menu.textActualSize}}({{kbd:⌘0}})로, Windows에서는 {{kbd:Ctrl+=}} / {{kbd:Ctrl+-}} / {{kbd:Ctrl+0}}으로도 크기를 바꿉니다(Windows에서 터미널 창에 커서가 있으면 이 키는 터미널이 씁니다). 바꾼 값은 바로 적용되고, 앱을 다시 열어도 그대로입니다.

### 에이전트 창 {#agents}
같은 탭의 {{ui:settings.agents.sectionTitle}} 항목에는 에이전트 창에 관한 설정과 키 안내가 있습니다.
- {{ui:settings.display.statusLineToggle}}: Claude 설정의 상태 줄 명령을 실행해 입력창 아래에 보여 줍니다.
- {{ui:settings.delegation.toggle}}: 기본으로 켜져 있습니다. Claude 창이 자기 worktree를 가진 자식 창을 열 수 있고, 실행 중인 Claude 창에서 {{kbd:⌘Enter}}를 누르면 요청이 새 자식 창에서 실행됩니다. [마이티 오케스트레이션](delegation.md#enable)을 보세요.
- {{ui:loop.host.settings.toggle}}: 기본으로 꺼져 있습니다. 켜면 사이드바에 {{ui:loop.ui.tab}} 탭이 생기고 보내기 메뉴에 {{ui:loop.ui.sendMenu}} 항목이 나타납니다. 목표와 완료 기준을 정하면 기준이 모두 통과할 때까지 앱이 에이전트에게 고치기를 반복해 맡깁니다. [루프](loops.md#enable)를 보세요.
- {{ui:settings.agents.checklistToggle}}: 기본으로 켜져 있습니다. 켜져 있으면 Gemini, Codex, opencode, Hermes에게 작업하는 동안 계획(체크리스트)을 남겨 달라는 짧은 지시를 함께 보내, 진행 상황 패널에 실제 계획 단계가 보입니다. 창의 요청에는 입력한 내용만 남습니다. 끄거나 계획이 오지 않으면 에이전트가 하는 일이 단계로 보입니다([마이티 보기](agent-pane.md#diagram)).
- {{ui:settings.editor.label}}: {{ui:editor.open}}가 시작할 편집기입니다. 자동(찾은 것 중 첫 번째), 이 컴퓨터에서 찾은 편집기, {{ui:settings.editor.system}} 중에서 고릅니다. 설정을 열 때마다 다시 찾습니다([편집기에서 열기](terminal-files-browser.md#open-in-editor)).
- 아래에 키 안내가 있습니다. {{kbd:Enter}}로 보내고 {{kbd:Shift+Enter}}로 줄을 바꿉니다. 탭을 끌어 다른 탭과 합치거나 가장자리로 옮겨 나눕니다. 명령 실행 창은 Mac에서는 로그인 셸, Windows에서는 PowerShell(없으면 cmd)을 여는 대화형 터미널입니다.
- 이슈 트래커(GitHub, Linear, Jira, GitLab, MightyWork) 연결은 설정 창이 아니라 워크스페이스마다 사이드바 워크스페이스 메뉴의 {{ui:integrations.menu.settings}}에서 합니다. [이슈에서 시작하기](delegation.md#issues)를 보세요.

### 터미널 {#terminal}
같은 탭의 {{ui:settings.terminal.sectionTitle}} 항목에서 터미널 창의 {{ui:settings.terminal.predictionLabel}}을 정합니다. SSH 원격처럼 응답이 느린 터미널에서 입력한 글자를 서버의 메아리를 기다리지 않고 흐리게 먼저 보여 줍니다. 서버 출력이 오면 그 자리에 실제 글자가 그려집니다.
- {{ui:settings.terminal.predictionOff}}: 기본값입니다. 예측하지 않습니다.
- {{ui:settings.terminal.predictionAuto}}: 입력한 글자가 되돌아오는 시간을 재서, 느릴 때(평균 60ms 넘게)만 보여 줍니다. 이 컴퓨터의 셸처럼 빠른 터미널에서는 보이지 않습니다.
- {{ui:settings.terminal.predictionAlways}}: 보여 줄 수 있으면 언제나 보여 줍니다.
- 비밀번호처럼 화면에 나오지 않는 입력, vim 같은 전체 화면 프로그램, 커서를 숨기는 프로그램(Claude Code 같은 TUI)에서는 보여 주지 않습니다. Enter를 누른 뒤에는 서버가 첫 글자를 되돌려 줄 때까지 예측을 그리지 않으므로, 메아리가 없는 입력은 화면에 나오지 않습니다. 줄 오른쪽에 글자가 있을 때(자동 완성 제안 같은)와 줄 끝에 닿을 때도 그리지 않습니다.
- 바꾼 값은 각 터미널 창에서 다음 글자를 입력할 때부터 적용됩니다. 예측한 글자는 화면에만 그려지고, 셸의 출력이나 `mighty pane read`가 읽는 내용에는 들어가지 않습니다.

### 음성 입력 {#voice}
같은 탭의 {{ui:settings.voice.sectionTitle}} 항목에서 마이크 받아쓰기와 음성 응답을 정합니다. 에이전트 입력창({{kbd:⇧⌘M}} / Windows는 {{kbd:Ctrl+Shift+M}}), 루프 만들기 시트, 봇 기억 관리 입력창에서 마이크 단추를 쓸 수 있습니다.
- {{ui:settings.voice.enabledToggle}}: 기본으로 켜져 있습니다. 끄면 입력창과 시트에서 마이크 단추를 숨깁니다.
- {{ui:settings.voice.languageLabel}}: 음성 인식에 쓸 언어입니다. 기본은 앱 언어를 따르며, 한국어·영어·일본어·중국어 중에서 직접 고를 수 있습니다.
- {{ui:settings.voice.engineLabel}}: 자동(로컬 Whisper가 준비되어 있으면 우선 사용, 아니면 운영체제 기본 엔진), 로컬 Whisper, 운영체제 기본 엔진 중에서 고릅니다. 아래 줄에서 현재 활성 엔진이 온디바이스인지 서버인지 표시합니다. Mac에서는 Apple 음성 인식과 로컬 `whisper-cli`를, Windows에서는 기본 Windows 음성 인식 엔진을 쓰며, 웹 음성 인식이 실패하거나 언어 팩이 없으면 {{kbd:Win+H}} 안내를 보여 줍니다.
- {{ui:settings.voice.handsFreeToggle}}: 기본으로 꺼져 있습니다. 켜면 받아쓰기 중 말이 약 1.5초 멈췄을 때 자동으로 전송하고, {{kbd:Esc}}로 취소합니다.
- {{ui:settings.voice.readAloudToggle}}: 기본으로 꺼져 있습니다. 켜면 에이전트의 최종 답변이 끝났을 때 소리 내어 읽으며, 읽는 동안 {{ui:voice.readAloud.stop}} 단추로 멈출 수 있습니다. 휴대폰 앱의 설정에서도 켜고 끌 수 있고, 휴대폰 승인 카드에서는 마이크 단추로 "허용" 또는 "거절"이라고 짧게 말해 답할 수 있습니다.
- {{ui:settings.voice.whisperTitle}}: 공식 `whisper.cpp` 모델(`base`, `small`, `large-v3-turbo`)을 앱에서 바로 내려받거나 지울 수 있습니다. 한국어는 `small` 이상을 권장합니다. 모든 모델은 내려받은 뒤 SHA-256 검증을 한 번 통과해야 `~/.mightycode/models`에 저장되며, 검증 결과(해시·크기·수정 시각)를 옆의 `.verified` 파일에 기록해 앱을 다시 열어도 큰 모델 파일을 다시 해시하지 않습니다. 직접 복사한 모델은 {{ui:settings.voice.modelVerify}} 단추로 백그라운드에서 검증할 수 있고, `whisper-cli` 설치 여부도 함께 보여 줍니다.

### 백그라운드 작업 {#background}
같은 탭의 {{ui:daemon.settings.sectionTitle}} 항목에서 {{ui:daemon.settings.toggle}} 스위치가 켜져 있으면, 앱을 종료하거나 자동 업데이트로 다시 시작해도 에이전트 실행과 터미널이 멈추지 않습니다. 기본으로 켜져 있습니다.
- 켜져 있으면 앱이 같은 실행 파일을 창 없는 백그라운드 봇으로 띄웁니다(`MightyCode --daemon`). 데이터 폴더마다 하나만 실행되고, 그 뒤에 시작하는 에이전트 실행(Claude, Codex, Antigravity, pi, opencode, Hermes)과 터미널 창의 셸은 백그라운드 봇이 맡습니다. 화면, 기록, 승인 카드는 그대로 앱이 그립니다.
- 앱을 종료할 때 실행 중인 에이전트 수와 사용 중인 터미널 수를 따로 보여 줍니다. 셸이 명령을 기다리는 빈 터미널은 제외합니다. 터미널에서 직접 연 Claude 같은 프로그램은 입력을 기다릴 때도 터미널에 포함됩니다. 상태를 확인하지 못한 터미널은 별도로 표시합니다.
- **{{ui:daemon.quit.keep}}**를 선택하면 작업이 계속되고 앱을 다시 열 때 이어집니다. **{{ui:daemon.quit.stopAll}}**를 선택하면 에이전트 실행과 터미널 세션이 모두 끝납니다. **{{ui:daemon.quit.cancel}}**를 선택하면 앱으로 돌아갑니다. 실행 중인 작업이 없으면 묻지 않고 앱만 종료합니다. 자동 업데이트로 다시 시작할 때도 작업은 유지됩니다.
- 앱을 다시 열면 이어집니다. 에이전트 창은 앱을 닫은 동안 나온 출력부터 이어서 보여 주고, 기다리던 승인·질문 카드(pi의 대화 상자, opencode·Hermes의 질문 포함)도 다시 나와 그 창에서 답할 수 있습니다. [위임된 자식 창](delegation.md)도 이어지며, 끝나면 보고와 worktree 흐름이 평소처럼 부모에게 갑니다. 터미널 창은 창을 열 때 셸과 화면 기록(최근 2MB)이 그대로 돌아옵니다. 백그라운드 봇은 실행마다 출력의 최근 8MB를 보관합니다.
- 설정의 상태 줄은 백그라운드 봇의 PID, 대기 중인 셸을 포함한 프로세스 수, 보관 중인 출력의 크기를 보여 줍니다. {{ui:daemon.settings.stop}} 단추는 백그라운드 봇과 그 안의 작업을 모두 끝냅니다. 실행 중인 작업도 연결된 앱도 없으면 백그라운드 봇은 10분 뒤 스스로 종료합니다.

> [!note]
> 이어지는 것은 모든 에이전트의 실행과 터미널 창입니다. 셸 명령 실행과 샌드박스로 도는 실행은 앱을 닫을 때 멈춥니다. 다시 붙은 실행도 Mighty 연결(터미널·위임 도구, 활동 표시)을 그대로 씁니다. 앱을 닫기 직전에 시작된 도구 줄이나 답은 끝부분만 보일 수 있고, Antigravity가 앱을 닫기 전에 거절된 작업은 턴이 끝난 뒤의 권한 카드에 나오지 않습니다. 기다리던 요청이 너무 커서 다음 앱에 넘길 수 없으면 앱을 닫을 때 거부로 답하고 창에 그렇게 적습니다. 백그라운드 봇이 비정상으로 끝나면 그 안의 작업도 끝나고 창은 멈춤으로 바뀝니다. 업데이트로 백그라운드 봇과 앱의 버전이 달라지면 앱은 연결하지 않고, 이전 백그라운드 봇의 작업을 멈출지 묻습니다. 백그라운드 봇 연결은 이 컴퓨터의 같은 사용자만 할 수 있습니다(Mac은 권한 0600의 소켓, Windows는 현재 사용자만 여는 named pipe, 데이터 폴더 `daemon/token`의 토큰).

### 작업 중에는 잠들지 않게 하기 {#keep-awake}
같은 항목의 {{ui:settings.keepAwake.toggle}} 스위치가 켜져 있으면, 에이전트가 일하는 동안 컴퓨터가 저절로 잠들지 않습니다. 기본으로 켜져 있고, **전원에 연결되어 있을 때만** 동작합니다.
- 에이전트 창, 봇, 루프, 위임된 자식 창, 비교 실행 가운데 하나라도 이 컴퓨터에서 진행 중이면 막습니다. 승인이나 답을 기다리는 실행도 진행 중으로 보므로, 그동안 휴대폰이나 웹에서 답할 수 있습니다. 그냥 열려 있는 터미널 창은 세지 않습니다.
- 마지막 실행이 끝나고 약 30초가 지나면 컴퓨터는 원래 설정대로 잠듭니다. 전원을 빼거나 스위치를 끄거나 앱을 종료하면 바로 풀립니다.
- 막는 것은 사용하지 않을 때 저절로 잠드는 것뿐입니다. 화면은 평소처럼 꺼집니다.

> [!warning]
> 다음 경우에는 컴퓨터가 잠들고 작업이 멈춥니다: 노트북 뚜껑을 닫을 때, 배터리로 쓰는 동안, 직접 잠자기를 고를 때. 앱만 종료하고 [백그라운드 봇](#background)이 작업을 이어 가는 동안에도 막지 않습니다. 그때는 앱을 열어 두거나 운영체제의 잠자기 설정을 바꾸세요.

### 창 없이 실행 (서버) {#server}
창을 열지 않고 Mighty Code 전체(휴대폰 연결, 원격 미러, `mighty` 명령, 예약과 트리거, 백그라운드 봇 연결)를 실행할 수 있습니다. 로그인해 둔 Mac이나 PC를 휴대폰이나 스크립트로 쓸 때 알맞습니다.
- `mighty server start`는 앱을 창 없이 시작하고(`MightyCode --server`, 백그라운드 봇의 `--daemon --headless`와 다릅니다), 앱이 답할 때까지 기다린 뒤 상태를 JSON으로 보여 줍니다. Mac에서는 Dock 아이콘과 메뉴 막대가 보이지 않습니다.
- `mighty status`, `mighty agent new`, `send`, `wait` 같은 명령은 그대로 씁니다. `mighty server status`는 창이 있는지, 버전, PID, 실행 시간을 보여 줍니다.
- 창이 필요하면 앱을 다시 엽니다(Mac은 Dock이나 Finder에서, Windows는 앱을 한 번 더 실행). 같은 데이터 폴더의 앱이 둘 실행되지 않고, 실행 중인 서버가 창을 엽니다. `mighty server show`도 같습니다. 이 창을 닫으면 서버는 창 없이 계속 실행되고, ⌘Q를 누르면 {{ui:server.quit.closeWindow}}와 {{ui:server.quit.stop}} 중에서 고릅니다.
- `mighty server stop`은 평소처럼 앱을 종료합니다. {{ui:daemon.settings.toggle}}이 켜져 있으면 백그라운드 봇의 작업은 계속 두고, `--stop-all`을 주면 함께 멈춥니다. Mac의 SIGTERM과 Windows의 콘솔 닫기도 같은 종료입니다.
- {{ui:daemon.settings.sectionTitle}}의 {{ui:server.settings.loginToggle}}을 켜면 로그인할 때 서버로 시작합니다(Mac은 `~/Library/LaunchAgents`의 LaunchAgent, Windows는 현재 사용자의 Run 레지스트리 키). 처음에는 꺼져 있고 다음 로그인부터 적용됩니다.

> [!note]
> 터미널 창의 셸은 창이 그 창을 처음 보일 때 시작합니다(창과 함께 시작할 때와 같습니다). 창을 닫아도 이미 실행 중인 셸은 계속 돌고 `mighty pane read`로 읽을 수 있습니다. 휴대폰 연결 승인처럼 사람의 확인이 필요한 일이 생기면 창이 열립니다.

## 모델 {#models}
{{ui:settings.nav.models}} 탭의 {{ui:settings.phaseModels.sectionTitle}}에서 작업 단계별로 쓸 모델을 이 컴퓨터 전체에 정합니다. 단계는 {{ui:settings.phaseModels.phase.planning}}, {{ui:settings.phaseModels.phase.execution}}, {{ui:settings.phaseModels.phase.review}}, {{ui:settings.phaseModels.phase.subagents}}입니다.
- {{ui:settings.phaseModels.defaultOption}}으로 두면 CLI가 정합니다.
- {{ui:settings.phaseModels.paneModel}}은 실행 창의 모델 칩에서 고른 모델을 씁니다.
- 목록에 없는 모델 이름은 {{ui:settings.phaseModels.registeredTitle}}에 {{ui:settings.phaseModels.addButton}}합니다. 그 모델이 사고 강도를 지원하면 {{ui:settings.phaseModels.supportsEffortLabel}}을 켭니다.

![[settings-models]]

## 스타일 {#styles}
{{ui:settings.nav.styles}} 탭에서 스타일 목록을 관리합니다. 파일에서 스타일을 등록하고, 내용을 확인해 허용하거나 차단합니다. 목록이 맞지 않으면 {{ui:settings.styles.rescanButton}} 단추를 누릅니다. 스타일의 ID, 해시, 개수는 이름 위에 포인터를 올리면 보입니다. 자세한 내용은 [스타일](styles.md#custom)에 있습니다.

![[settings-styles]]

## 원격 연결 {#remote}
{{ui:settings.remote.navTitle}} 탭에서 다른 컴퓨터(Mac·Windows)나 휴대폰이 이 컴퓨터의 워크스페이스를 쓰게 하거나, 다른 컴퓨터의 워크스페이스를 엽니다. 맨 위의 안내 아래에 탭이 셋 있습니다.
- {{ui:settings.remote.shareTitle}}: 위쪽 상태 줄 옆의 {{ui:settings.remote.startSharing}} / {{ui:settings.remote.stopSharing}} 단추로 공유를 켜고 끕니다. {{ui:settings.remote.pickWorkspaces}}를 고르고, 아래 {{ui:settings.remote.methodsTitle}}에서 {{ui:settings.remote.viaPairing}}과 {{ui:settings.remote.viaTailscale}} 줄을 봅니다. [이 컴퓨터 공유](remote.md#share)를 보세요.
- {{ui:settings.remote.connectTitle}}: 페어링 링크나 Tailscale 주소로 다른 컴퓨터에 연결하고, 아래 {{ui:settings.remote.connectionsTitle}} 목록에서 연결을 관리합니다. [다른 컴퓨터 연결](remote.md#connect)을 보세요.
- {{ui:settings.remote.phoneTab}}: 휴대폰을 연결합니다. 아래 [휴대폰](#mobile)을 보세요.

{{platform:windows}} {{ui:settings.remote.shareTitle}}와 {{ui:settings.remote.phoneTab}} 탭 아래에 {{ui:settings.remote.firewallTitle}} 항목이 있습니다. [Windows 방화벽](remote.md#firewall)을 보세요.

### 휴대폰 {#mobile}
{{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}} 탭에서 휴대폰 연결을 허용하고, QR 코드로 휴대폰을 연결하고, 연결된 기기를 관리합니다. 릴레이를 따로 준비할 필요는 없습니다. [휴대폰 원격](phone.md#pair)을 보세요. 접힌 {{ui:settings.advancedTitle}} 항목에는 직접 띄운 릴레이를 쓸 때의 {{ui:settings.mobileRemote.relayLabel}} 칸({{ui:settings.mobileRemote.applyButton}} 단추, 아래에 기본 주소)과 {{ui:settings.mobileRemote.legacyAppsToggle}} 스위치가 있습니다. 둘 중 하나라도 기본값에서 바꿨으면 처음부터 펼쳐져 있습니다.

화면 보기·조작은 지금 잠시 멈춰 있어서 설정에 그 항목이 없습니다([화면 보기](phone.md#screen)).

## Mighty Pet과 알림 {#companion}
{{ui:settings.nav.companion}} 탭에서 Mighty Pet과 완료 알림을 정합니다.
- {{ui:companion.settings.enabled}}를 켜면 펫이 다른 앱 위에 나타납니다. 끌어서 옮기고, 누를 때마다 진행 상황과 {{ui:companion.preview.title}}를 번갈아 보여 주고(누르기만으로는 말풍선이 닫히지 않습니다), 펫이 손을 흔들거나 뛰어오릅니다({{ui:companion.settings.motion}}를 켜면 움직이지 않음). 말풍선은 닫기(×)로 닫고, 펫은 화면에 남습니다. 펫까지 숨기려면 상태 표시줄의 발바닥 단추를 누르세요. 단추를 오른쪽 클릭하면 펫 상태 창이 열립니다.
- {{ui:companion.settings.task}}를 켜면 작업 시작과 완료 때 진행 상황이 자동으로 표시됩니다. 완료 안내는 6초 후 닫히며 직접 연 미리보기는 유지됩니다. 승인·질문이 오면 요청이 먼저 보입니다. 펫을 눌러도 응답이 전송되지 않으며 모든 요청을 처리한 뒤 원래 화면으로 돌아옵니다.
- **{{ui:companion.preview.title}}**에서 활동 작업 수를 누르면 확인이 필요한 작업부터 전체 목록을 볼 수 있습니다. 작업을 누르면 해당 대화나 루프로 이동합니다. 오늘의 토큰 수를 누르면 모델별 사용량과 컴퓨터별로 마지막에 확인한 한도를 볼 수 있습니다. 연결이 끊긴 컴퓨터는 집계에서 빠집니다. 연결된 컴퓨터 중 사용량을 알 수 없는 곳이 있거나 날짜·시간대가 다르면 합계는 ‘–’로 표시하고 컴퓨터별로 사용량을 보여 줍니다.
- {{ui:companion.settings.previewDetails}}는 기본으로 켜져 있어 직접 지정한 대화 제목, 봇 이름, 컴퓨터 이름과 현재 작업의 로컬 결과를 보여 줍니다. 화면을 공유할 때처럼 숨기고 싶으면 끄세요. 끄면 작업은 봇·대화·루프 같은 종류로만 표시됩니다. 켜져 있으면 {{ui:companion.preview.tasks}}의 행 제목은 그 작업이 지금 하는 일(진행 중인 단계, 없으면 요청 제목이나 루프 목표)이고, 봇 이름·종류·컴퓨터·에이전트는 그 아래 줄에 나옵니다. 경로, 주소, 비밀처럼 보이는 글은 보이지 않습니다. 이미지를 누르면 커지고, HTML은 {{ui:companion.preview.open}}를 눌러 앱에서 확인합니다. 확대 중에 펫을 누르면 진행 상황으로 돌아갑니다. 상세 화면에서는 위쪽의 뒤로 가기 화살표로 돌아갑니다.
- 말풍선에 요청과 지금 하는 일, 걸린 시간을 보여 줍니다. 말풍선에서 승인({{ui:permission.allowOnce}} / {{ui:permission.deny}})에 답할 수도 있습니다. 승인·질문·계획 말풍선의 기호 단추는 요청 전체를 보거나 답을 직접 쓸 수 있게 그 실행 창을 엽니다. 말풍선 머리 오른쪽 끝의 화살표를 누르면 머리(창 이름, 상태, 걸린 시간)와 에이전트 넘기기 줄만 남게 접히고, 다시 누르면 펼쳐집니다. 접은 상태는 다음에 앱을 열어도 그대로이고, 머리의 다른 곳을 누르면 예전처럼 그 실행 창이 열립니다.
- 말풍선 위에는 그 창의 최근 요청 {{ui:graph.progress.title}} 카드가 붙습니다. 실행 창의 진행 패널과 같은 내용으로, 요청 번호와 끝난 단계 수, 상태, 모든 단계와 백그라운드 작업이 각자 걸린 시간과 함께 보입니다. 줄이 여덟 줄보다 많으면 카드 안에서 스크롤해 보고, 처음에는 지금 하는 단계가 보이게 열립니다. 카드 머리를 누르면 머리만 남게 접히고 다시 누르면 펼쳐지며, 접은 상태는 다음에 앱을 열어도 그대로입니다. 단계 줄을 누르면 그 실행 창이 열립니다. 단계도 백그라운드 작업도 없는 요청이거나 말풍선이 승인·질문·계획을 보이는 동안, 말풍선이 닫혀 있을 때는 카드가 없습니다.
- {{ui:companion.settings.pet}}: 펫을 고릅니다. {{ui:companion.settings.import}}로 다른 펫을 더하고, {{ui:companion.settings.reload}} 단추로 펫 목록을 다시 읽고, {{ui:companion.settings.resetPosition}} 단추로 Mighty Pet의 위치와 말풍선 크기를 처음대로 돌립니다.
- {{ui:companion.settings.motion}}: 움직임을 줄입니다.
- {{ui:companion.settings.macNotifications}}(Windows는 {{ui:windows.notifications.toggleLabel}}): 요청이 성공적으로 끝나면 Mac 알림을 보냅니다. 알림을 누르면 그 실행 창이 열립니다. 알림에는 요청이나 결과 내용이 들어가지 않습니다.
- {{ui:terminalNotifications.toggle}}: 터미널 창이나 CLI가 보낸 알림과 벨을 그 창에 표시합니다. OS 알림은 앱이 뒤에 있거나 다른 창을 보고 있을 때만 보냅니다. 처음에는 켜져 있습니다([알림과 벨](terminal-files-browser.md#terminal-signals)).
- 그 아래에 운영체제의 알림 허용 상태가 보이고, {{ui:windows.notifications.settingsButton}} 단추로 시스템의 알림 설정을 엽니다.

![[settings-companion]]

![[companion-pet]]

## 자동화와 명령줄 {#automation}
{{ui:settings.nav.companion}} 탭의 {{ui:automation.settings.sectionTitle}} 상자에서 에이전트 창의 상태가 바뀔 때 알릴 곳을 정합니다. 요청 글, 파일 내용, 토큰은 어디에도 보내지 않습니다.
- {{ui:automation.settings.events}}: {{ui:automation.event.started}}, {{ui:automation.event.blocked}}, {{ui:automation.event.waiting}}, {{ui:automation.event.done}}, {{ui:automation.event.failed}}, {{ui:automation.event.stopped}} 중에서 고릅니다. 처음에는 승인·질문 대기, 완료, 실패가 켜져 있습니다. 웹훅과 상태 명령이 함께 따릅니다.
- {{ui:automation.webhooks.title}}: Slack, Discord, 다른 HTTPS 주소를 다섯 개까지 넣습니다. 주소는 시스템 키체인(Windows는 자격 증명 관리자)에 저장되고 화면에는 일부만 보입니다. 보내는 내용은 제목, 상태, 워크스페이스와 창 이름뿐입니다. {{ui:automation.webhooks.test}} 단추로 시험 메시지를 보냅니다. 같은 창의 같은 상태는 5초에 한 번, 주소마다 1분에 여섯 번까지 보내고, 서버 오류가 나면 한 번 더 보냅니다.
- {{ui:automation.hook.title}}: 고른 상태가 되면 이 명령을 그 창의 폴더에서 실행합니다. 상태는 인자가 아니라 `MIGHTY_EVENT`, `MIGHTY_STATE`, `MIGHTY_PREVIOUS_STATE`, `MIGHTY_REASON`, `MIGHTY_WAITING`(기다리는 백그라운드 작업 수), `MIGHTY_PANE_ID`, `MIGHTY_PANE_TITLE`, `MIGHTY_AGENT`, `MIGHTY_WORKSPACE_ID`, `MIGHTY_WORKSPACE_NAME`, `MIGHTY_WORKSPACE_PATH` 환경 변수로 받습니다. 20초가 지나면 멈춥니다.
- {{ui:automation.api.title}}: 실행 중인 앱을 `mighty` 명령으로 다룰 수 있는지 보여 줍니다. {{ui:automation.api.rotate}} 단추는 토큰을 바꾸고 열려 있던 연결을 끊습니다.

저장소마다 상태 명령을 두려면 `.mighty.local.yaml`에 적습니다. [다른 설정처럼](delegation.md#mighty-yaml) 승인한 뒤에만 실행되고, 함께 쓰는 `.mighty.yaml`에는 넣을 수 없습니다.

```yaml
hooks:
  command: ./scripts/notify.sh
  on: [blocked, done, failed]   # started, blocked, done, failed, stopped
  timeoutSeconds: 20            # 1-300
```

### mighty 명령 {#cli}
Mac에서는 {{ui:menu.workspace}} 메뉴의 {{ui:shellCommand.install}} 항목으로 `~/.local/bin/mighty`를 설치합니다. `mighty`, `mighty 폴더`, `mighty "요청"`은 예전처럼 폴더를 엽니다. 이름이 명령과 같은 폴더는 `mighty ./status`처럼 엽니다. 아래 명령은 실행 중인 앱에 연결하고 JSON으로 답합니다. 앱을 업데이트하면 다음에 시작할 때 설치된 `mighty`도 새 버전으로 바뀝니다. 직접 고친 스크립트, 심볼릭 링크, 다른 프로그램의 `mighty`는 그대로 둡니다. 이때 `mighty`가 새 명령을 모르면 메뉴에서 다시 설치하세요.

Windows에서는 설치 폴더의 `bin\mighty.exe`가 `mighty` 명령입니다. 설치 프로그램의 "mighty 명령을 PATH에 추가"(기본으로 켜짐)가 그 폴더를 내 사용자 PATH에 넣습니다. 앱을 업데이트로만 받았다면 {{ui:settings.nav.companion}} 탭의 {{ui:automation.api.title}}에서 {{ui:shellCommand.windows.addPath}}를 누르세요. 그 뒤 새로 연 cmd, PowerShell, Windows Terminal에서 Mac과 같은 명령을 씁니다. 인자, 파이프(`| jq`, `> out.json`, `-`로 표준 입력), 끝 코드, Ctrl+C가 그대로 전달됩니다. 폴더 열기(`mighty 폴더`)는 아직 Mac에서만 됩니다. `MightyCode.exe --cli status`처럼 앱을 직접 불러도 출력이 콘솔에 보이지만, 셸이 기다리지 않아 프롬프트 뒤에 찍힐 수 있으니 `mighty`를 쓰세요.

```sh
mighty status                                   # 워크스페이스, 창, 상태, 주의 표시, worktree, 포트 범위
mighty workspace list
mighty pane list --workspace <id>
mighty pane read <pane> --lines 100
mighty agent new --workspace <id> --agent codex --worktree
mighty agent send <pane> "테스트를 고쳐 줘"
mighty agent wait <pane> --until done --timeout 600
mighty pane wait-output <pane> --regex "passed|failed" --timeout 300
mighty events --type pane.state
mighty server start                             # 창 없이 시작 (status, show, stop [--stop-all])
mighty bot list                                 # 봇과 예약·트리거 (bot new|update|pause|resume|run)
mighty bot doctor --fix                         # 봇 보안·건강 진단 (--fix는 보이지 않는 문자만 지움)
mighty event emit release.done --data '{"version":"0.6.3"}'   # 이 이벤트를 기다리는 트리거 실행
```

- 창 id는 앱이 쓰는 그대로이고 바뀌지 않습니다. 상태는 `idle`, `running`, `blocked`(승인·질문 대기), `waiting`, `done`, `failed`, `stopped`입니다.
- `waiting`은 에이전트의 턴은 끝났지만 그 에이전트가 띄운 백그라운드 에이전트나 명령이 아직 도는 상태입니다. 창 머리글과 사이드바, 휴대폰의 창 목록과 상세 화면, 펫의 진행 상황에 {{ui:session.state.waiting}}과 기다리는 대상의 개수가 보입니다. 승인이나 질문이 오면 먼저 표시합니다. 아직 끝난 창이 아니므로 `agent wait --until done`은 백그라운드 작업이 끝나고 창이 정말 끝날 때까지 기다립니다. `pane.state` 이벤트와 `pane list`는 `waiting`에 `agents`, `commands`, `others`, `total` 개수를 싣습니다.
- `agent send`는 입력창에서 보낸 것과 같습니다. 실행 중이면 대기열에 들어갑니다. `-`를 주면 표준 입력에서 읽습니다.
- `agent wait`와 `pane wait-output`은 상태와 출력이 바뀔 때만 깨어납니다. `pane wait-output`은 기다리기 시작한 뒤의 새 줄을 한 줄씩 봅니다.
- `pane read`와 출력에서 비밀값처럼 보이는 줄은 가려집니다. `events`는 한 줄에 사건 하나를 씁니다(`pane.state`, `attention`, `run.completed`와 비용).
- 끝 코드는 성공 0, 오류 1, 시간 초과 2입니다.
- 연결은 이 컴퓨터의 같은 사용자만 할 수 있습니다(Mac은 권한 0600의 소켓, Windows는 현재 사용자만 여는 named pipe). 요청마다 데이터 폴더 `control/token`의 토큰이 필요합니다. `--profile`로 실행한 앱에는 `mighty --profile <폴더> status`로 연결합니다.
- Windows에서 앱을 관리자 권한으로 실행했다면 `mighty`도 관리자 권한으로 연 터미널에서만 연결됩니다. 일반 권한 터미널은 까닭을 알리고 끝 코드 1로 끝납니다(그렇지 않으면 내 계정의 아무 프로그램이나 관리자 권한으로 에이전트를 움직일 수 있습니다). 관리자 권한 터미널에서는 일반 권한 앱에도 연결됩니다. 다른 사용자 계정은 관리자여도 연결할 수 없습니다.

### 예약과 트리거 {#schedules}
{{ui:settings.nav.companion}} 탭의 {{ui:automation.jobs.sectionTitle}} 상자에서 정한 시간이나 이벤트에 에이전트 작업을 시작합니다. 워크스페이스를 고르면 그 워크스페이스의 예약과 트리거, 다음 실행 시각, 마지막 결과가 보입니다. 맨 위에는 오늘 쓴 금액과 하루 예산, 오늘의 자동화 요약이 있습니다.
- **예약**: 5칸 cron(`0 9 * * 1-5`) 또는 RRULE 일부(`FREQ=DAILY|WEEKLY|HOURLY`, `BYHOUR`, `BYMINUTE`, `BYDAY`)로 정합니다. 이 컴퓨터의 시간대를 따르고, 서머타임으로 건너뛴 시각은 바로 다음에 한 번, 두 번 오는 시각은 처음에 한 번 실행합니다.
- **{{ui:automation.form.precheck}}** (`precheck`): 예약 시각에 먼저 워크스페이스 폴더에서 실행할 셸 명령입니다(60초). 0으로 끝날 때만 에이전트를 부르고, 다른 코드면 '할 일 없음'으로 조용히 건너뛰며, 끝내지 못하면 이유를 남기고 건너뜁니다. {{ui:automation.jobs.runNow}}은 점검 없이 실행합니다. `.mighty.yaml`의 `precheck`도 같고, 바뀌면 다시 승인해야 합니다.
- **트리거**: GitHub(PR 열림, 리뷰 요청, CI 실패, 릴리스 발행, PR 병합, 이슈 열림. 저장소를 `owner/name`으로 직접 정할 수 있음), Linear(이슈가 고른 상태로 바뀜), 웹훅, 상시 점검(셸 명령을 몇 분마다 돌려 출력이 바뀔 때만 에이전트를 깨우고, 하루 상한까지만 깨움), {{ui:automation.kind.folder}}(드롭존), {{ui:automation.kind.web}}(아래), MCP 폴링(아래). GitHub는 `gh`로 로그인한 계정으로 5분에 한 번까지만 확인하고, 바뀐 것이 없거나 연결이 끊기면 더 드물게 확인합니다. Linear는 워크스페이스에 연결한 Linear를 씁니다.
- **{{ui:automation.kind.folder}}**: 지정한 폴더(비워 두면 봇 폴더 안 `inbox/`)에 파일이 추가되거나 바뀌면(`folder.file_added`, `folder.file_changed`) 봇을 깨웁니다. 확장자·글롭 필터(`*.pdf, *.png, *.md`), 복사 완료 대기 시간(1~60초, 기본 4초), 하위 폴더 포함 여부를 정할 수 있습니다. OS 파일 이벤트로 대기해 유휴 시 리소스를 쓰지 않으며, 앱 임시 파일(`.DS_Store`, `.crdownload`, `.part` 등)과 봇이 직접 쓴 파일, 감시 폴더 밖을 가리키는 심볼릭 링크는 제외합니다. 봇이 실행되는 동안 들어온 파일은 실행이 끝난 뒤 전달합니다. 실행 전부터 있던 파일을 옮겨 넣은 것, 봇이 도구를 쓰지 않던 사이에 생긴 파일(브라우저 다운로드, 스크린샷, 새로 저장한 문서), 도구가 도는 중에 생겼어도 다운로드·스크린샷 표시가 있는 파일이 사람이 넣은 것으로 전달됩니다. 봇의 도구 호출이 이름을 부른 파일과, 도구가 도는 중에 표시 없이 생긴 파일은 봇이 만든 것으로 보고 전달하지 않습니다. 봇이 이름을 부르지 않고 만든 파일(압축 풀기, 와일드카드 `cp -p`)은 한 번 잘못 발동할 수 있습니다. 기본으로 `oncePer: subject`(파일 경로+내용 해시)를 적용하고, 홈 폴더나 시스템 폴더처럼 넓은 경로를 고르면 승인 시 경고합니다. 변수: `{{file.name}}`, `{{file.path}}`, `{{file.ext}}`, `{{file.size}}`.
- **{{ui:automation.kind.web}}**: 셸 명령 없이 공개 `http(s)` 웹페이지나 RSS·Atom 피드를 주기적으로(15분~24시간, 기본 60분) 확인해 새 글이나 본문 변화(`web.page_changed`, `web.feed_item`)에 반응합니다. 자동 감지·웹페이지·피드 모드, 선택적 CSS 영역(`main`, `#notices` 등)과 키워드 필터를 지원하고, `ETag`·`Last-Modified`와 실패 시 백오프를 씁니다. 사설·루프백·메타데이터 IP는 DNS 조회 결과와 모든 리다이렉트 단계에서 차단하며, 본문은 512KB로 제한하고 외부 콘텐츠(`event.outside=true`)와 `<<<...>>>` 방어를 거칩니다. 변수: `{{web.url}}`, `{{web.title}}`, `{{web.summary}}`, `{{web.diff}}`.
- **{{ui:automation.form.where}}**: 모든 트리거에 조건을 붙여 맞는 이벤트에만 실행합니다. 폼에서 줄마다 {{ui:automation.form.whereField}}, {{ui:automation.form.whereOp}}, {{ui:automation.form.whereValue}} 칸을 채우고 {{ui:automation.form.whereAdd}} 단추로 줄을 더합니다(16개까지). 필드는 이벤트의 값(`author`, `base`, `labels`, `pr.title`, `data.키`)이나 공통 값 `type`(`github.pr.opened` 같은 이벤트 종류), `subject`(`PR#412`, `issue#7`, `run-123`처럼 무엇에 관한 것인지), `source`(`github:owner/repo`, `linear`, `webhook:<이름>`, `check`, `app`, `bot:@이름`), `actor`입니다. 비교는 `eq`(같음), `in`(쉼표로 적은 값 가운데 하나), `has`(`labels`처럼 쉼표로 이은 목록에 그 값이 있음), `matches`(정규식)와 그 반대인 `not_eq`, `not_in`, `not_has`, `not_matches`이고, 대소문자는 가리지 않습니다. 이벤트에 없는 필드는 `eq`·`in`·`has`·`matches`에 맞지 않고 `not_` 쪽에는 맞습니다. 줄의 {{ui:automation.form.whereIfPresent}} 칸을 켜면 그 필드가 없는 이벤트는 그 조건을 통과합니다(`.mighty.yaml`에서는 `base: { eq: main, if_present: true }`, 목록에는 `base?=main`으로 보임). 예전의 작성자·브랜치·라벨 거르기는 같은 뜻의 조건(`author not_eq 이름`, `base eq main`, `labels has 라벨`)으로 바뀌어 보이고, 작성자와 브랜치 조건은 예전처럼 그 값이 없는 이벤트(리뷰 요청 등)를 거르지 않도록 {{ui:automation.form.whereIfPresent}} 칸이 켜져 있습니다.
- **웹훅 본문 읽기**: 웹훅 트리거는 JSON 본문에서 이벤트의 type, subject, 제목, 링크, actor와 추가 필드를 읽습니다. {{ui:automation.form.preset}} 칸에서 기본(`webhook.received`), GitHub(`X-GitHub-Event` 헤더와 `action`으로 `github.pull_request.opened` 같은 type, PR·이슈 번호로 `PR#7` 같은 subject, `author`·`base`·`labels` 필드), MightyWork(`{"event": "task.stage_changed", "task": {"key": "MC-12", "stage": …, "previous_stage": …}, "actor": …}` 꼴의 본문을 `mightywork.task.stage_changed`로 만들고 subject는 일감 키, `task.from`·`task.to`·`task.labels`·`task.version` 필드)를 고르며, 칸마다 직접 적어 프리셋 위에 덮어쓸 수 있습니다. 위치는 `/task/key` 같은 JSON 포인터, `task.key` 같은 점 경로, `PR#{{pull_request.number}}`처럼 `{{…}}`가 든 글이고, `a || b`는 앞에서부터 비어 있지 않은 값입니다. type은 적은 글이 그대로 이름이 되고 `{{…}}` 부분만 본문에서 읽습니다(`deploy.{{env}}`). 본문의 값은 언제나 `data.키`로도 씁니다.
- **MCP 폴링**: {{ui:automation.kind.mcp}} 트리거는 MCP 허브에 등록된 HTTP MCP 서버의 도구를 정한 분마다(2분 이상, 기본 5분) 부르고, 결과 속 항목 목록(`/tasks` 같은 위치, `key` 같은 키)을 지난번과 비교합니다. 처음 볼 때는 기준만 잡고 아무것도 실행하지 않습니다. 새 키는 `<접두어>.created`, 지켜보는 필드가 바뀌면 `<접두어>.<필드>_changed`(이전 값 `<이름>.from`, 새 값 `<이름>.to`), 태그 같은 목록 필드에 값이 붙으면 `<접두어>.labeled`, 빠지면 `<접두어>.unlabeled`(그 값은 `label`)이고(목록 필드는 `_changed`를 내지 않아 레이블 하나에 한 번만 실행됨), 목록에서 사라진 항목과 키가 없는 항목은 무시합니다. source는 `mcp:<서버>`, subject는 항목 키이며, 항목의 값은 `<이름>.*` 필드(`task.stage` 등)로 들어갑니다. 서버는 이름으로 찾고 로그인은 MCP 허브의 것(설정의 헤더, 허브의 OAuth 로그인, bearer 토큰 변수, Claude Code의 로그인 순)을 씁니다. 명령으로 실행하는 stdio 서버는 부를 수 없습니다. 서버를 찾지 못하거나 로그인이 필요하거나 도구가 없으면 트리거 줄에 이유가 보이고, 이유가 바뀔 때 한 번만 [{{ui:notice.tab.events}}](agent-pane.md#notices) 탭에도 남으며, 다음 확인은 점점 늦어집니다(1시간까지). {{ui:automation.form.preset}} 칸의 MightyWork는 `mightywork` 서버의 `list_tasks`(`{"project": "<키>", "limit": 100}`)로 일감을 읽고 `stage`와 `tags`를 지켜봐 `mightywork.task.created`, `mightywork.task.stage_changed`, `mightywork.task.labeled`, `mightywork.task.unlabeled`를 만듭니다. 인수의 `project`에 프로젝트 키를 적으세요. 폴링은 읽기만 합니다. 이름이 `list_`, `get_`, `search_`, `read_`, `query_`, `find_`, `fetch_`로 시작하는 도구만 부르고, 서버가 `readOnlyHint: false`로 표시한 도구는 이름과 상관없이 부르지 않습니다. 다른 도구는 {{ui:automation.form.allowWrite}}(`allowWrite: true`)를 켜야 부릅니다.
- **이벤트**: `mighty event emit <이름> --data '{"version":"0.6.3"}'`로 보낸 이벤트를 받습니다(`release.*`처럼 끝에 `*`를 붙이면 그렇게 시작하는 이벤트를 모두 받음). `scripts/release.py`는 릴리스가 끝나면 `release.done`을 보냅니다.
- **봇 연쇄**: 다른 봇(`@이름`, 아무 봇이나는 `@*`)의 요청이 끝나거나 실패하면 실행합니다. 봇은 자기 자신을 깨우지 않고, 연쇄는 두 단계까지입니다.
- **{{ui:automation.form.do}}** (`do`): 트리거와 예약이 할 일입니다. `ask`(기본): 지금까지처럼 프롬프트를 새 창이나 봇에게 보냅니다. `develop`: 자기 worktree에서 개발합니다. 봇의 일이면 사람이 입력창에서 새 worktree에서 실행할 때처럼 그 봇 창의 자식 창을 새 worktree에 만들고, 아니면 자기 worktree를 가진 새 창을 만듭니다. 요청에 "이 worktree에서 일하고, 테스트를 돌리고, 커밋하고, `with.pr`(기본 켜짐)이면 PR을 열라"는 단계가 붙고, `with.merge: true`일 때만 검사를 통과한 PR을 병합합니다. 워크스페이스 폴더 자체에서는 일하지 않아서 worktree를 만들 수 없으면(git 저장소가 아니거나 검증 모드) 실패로 남깁니다. 끝나면 `bot.develop.done` 또는 `bot.develop.failed` 이벤트(subject는 원래 이벤트의 subject, `develop.pr`·`develop.branch` 필드)가 오므로 `event: bot.develop.*` 트리거로 이어 받을 수 있습니다. `run`: `with.command`(`/release {{task.version}}`, `python3 scripts/foo.py`) 하나만 그대로 실행하게 하고 결과를 보고받습니다. 앱이 명령을 직접 실행하지 않고 에이전트가 자기 권한으로 실행하며, `{{…}}` 값이 이벤트에 없으면 실행하지 않습니다. `emit`: `with.event`와 `with.data`(값에 `{{…}}`)로 다른 앱 이벤트를 보냅니다. 이벤트를 만드는 동작은 세 번까지만 이어집니다. 예약은 승인할 정책이 없어서 `run`과 병합하는 `develop`을 쓸 수 없습니다.
- **{{ui:automation.form.policy}}** (`policy`): 트리거마다 `approve`(승인. `run`과 병합하는 `develop`은 기본으로 켜지고, 끌 수 있음), `oncePer: subject`(같은 PR·일감에 두 번 실행하지 않음, 최근 1000개 기억), `concurrency`(동시 실행 수. `develop`·`run`은 기본 1이고, 넘친 이벤트는 10개까지 기다렸다가 차례로 실행하며 그 뒤는 건너뜀), `cooldownMinutes`(마지막 실행 뒤 쉬는 분), `dailyCap`(하루 실행 상한), `maxRuns`(모두 몇 번 실행할지)와 `until`(언제까지 이벤트를 받을지. `2026-12-05`, `2026-12-05 18:00`, RFC 3339)을 정합니다. 승인이 필요하면 알림 함의 [{{ui:notice.tab.events}}](agent-pane.md#notices) 탭 맨 위에 승인 카드가 뜨고 OS와 휴대폰에 한 번 알립니다. 건너뛰거나 기다린 이유는 모두 그 탭에 남습니다. 쓰임새는 [레시피](agent-pane.md#recipes)를 보세요.
- **프롬프트 변수**: 프롬프트에 `{{pr.title}}`, `{{pr.url}}`, `{{pr.author}}`, `{{ci.url}}`, `{{release.tag}}`, `{{issue.title}}`, `{{file.name}}`, `{{file.path}}`, `{{file.ext}}`, `{{file.size}}`, `{{web.url}}`, `{{web.title}}`, `{{web.summary}}`, `{{web.diff}}`, `{{data.version}}`(이벤트·웹훅 JSON), `{{bot.handle}}`, `{{bot.answer}}`, 그리고 모든 이벤트의 `{{event.type}}`, `{{event.subject}}`, `{{event.source}}`를 쓰면 그 값으로 바뀝니다. 없는 값은 빈칸이 됩니다.
- **실행 방식**: 새 창(필요하면 워크트리에서)에 프롬프트를 보내거나, {{ui:automation.form.heartbeat}}를 켜면 같은 이름의 창에 같은 대화로 보냅니다. 에이전트와 모델을 고를 수 있습니다.
- **예산**: 하루 예산은 경고만 합니다. 오늘 쓴 금액이 하루 예산을 넘으면 OS 알림과 휴대폰 알림으로 한 번 알려 주고, 예약·트리거는 멈추지 않고 그대로 실행합니다. 봇 홈 머리에 오늘 예산을 넘었다고 나오면 {{ui:botHome.usage}}로 누적 비용·예산 대시보드를 엽니다. 예산을 넘어 시작하지 못한 예전(0.8.5 이전) 실행의 카드에도 같은 단추가 있습니다.
- **알림**: 자동으로 시작한 작업이 승인이나 답을 기다리면 휴대폰과 OS 알림으로 바로 알립니다. 나머지는 실행 기록과 오늘 요약에 모읍니다. 모든 실행은 `automation.fired`, `automation.skipped`, `automation.blocked`, `automation.finished` 이벤트로 `mighty events`에서도 볼 수 있고, {{ui:automation.settings.events}}에서 {{ui:automation.event.automation}} 항목을 켜면 웹훅과 상태 명령도 따릅니다.
- **왜 실행되지 않았나**: 트리거에 들어온 이벤트는 알림 함의 [{{ui:notice.tab.events}}](agent-pane.md#notices) 탭에 남고, 트리거마다 실행했는지, 어떤 조건에 어떤 값으로 걸렸는지, 봇이 자는 중이라 건너뛰었는지 보입니다. 정책이 건너뛴 이유(이미 처리한 대상, 쉬는 시간, 하루 상한), 실행 중인 일을 기다리는 중, 승인 대기도 보입니다.
- {{ui:automation.history.title}}: 실행마다 시각, 상태, 비용(사용량 장부 기준), 결과 링크(창이 연 PR), 오류가 남습니다. {{ui:automation.history.retry}} 단추로 다시 실행하고, {{ui:automation.history.continue}} 단추로 그 창을 엽니다.

**앱이 꺼져 있을 때**: {{ui:automation.wake.toggle}}을 켜면(기본 꺼짐) 다음 예약 시각이나 트리거를 확인할 때 컴퓨터가 Mighty Code를 창 없이 시작합니다(Mac은 LaunchAgent, Windows는 작업 스케줄러, 관리자 권한 없이 내 계정으로). 시작한 앱은 놓친 예약을 처리하고 때가 된 트리거를 확인합니다. 실행과 승인·질문 대기가 모두 끝난 뒤 5분 동안 할 일이 없으면(확인에서 새로운 것이 없었으면 1분) 다음 깨우기를 등록하고 스스로 닫힙니다. 트리거는 정한 간격대로 확인하되, 앱이 꺼져 있을 때는 15분보다 자주 확인하지 않습니다. 폴더 감시는 앱이 꺼진 사이 들어온 파일을 찾아 실행합니다. 컴퓨터가 잠자거나 꺼져 있었으면 깨어난 뒤에 시작합니다. 앱이 이미 열려 있으면 열린 앱이 실행합니다. 상자에서 등록 여부, 다음 깨우기 시각, 마지막 깨우기 결과를 보고, {{ui:automation.wake.again}} 단추로 다시 등록할 수 있습니다. [{{ui:server.settings.loginToggle}}](#background)를 켜 두었다면 그 서버가 계속 실행됩니다.

> [!warning]
> **웹훅**은 앱이 실행 중일 때만 받습니다. 창 없이 시작한 서버도 실행 중으로 칩니다. 앱을 닫아 둔 동안에도 웹훅을 받으려면 [{{ui:server.settings.loginToggle}}](#background)를 켜 두세요. {{ui:automation.wake.toggle}}을 끈 채 앱을 닫으면 예약과 트리거가 멈추고([백그라운드 작업](#background)을 켜도 이미 실행 중인 작업만 이어짐), 놓친 예약은 다음에 앱을 열 때 가장 최근 것 하나만 실행합니다. {{ui:automation.form.skipMissed}}를 켜면 실행하지 않고 "건너뜀"으로만 남깁니다.

**웹훅 받기**: {{ui:automation.listener.toggle}}를 켜면 이 컴퓨터의 `127.0.0.1:<포트>`에서만 요청을 받습니다(기본 꺼짐). 웹훅 트리거마다 주소(`http://127.0.0.1:<포트>/hooks/<id>`)와 비밀 키가 있고, 비밀 키는 시스템 키체인에 저장됩니다. 요청 본문을 비밀 키로 HMAC-SHA256 서명해 `X-Mighty-Signature-256: sha256=<hex>`(GitHub의 `X-Hub-Signature-256`도 됨) 헤더로 보내야 합니다. 256KB를 넘는 본문, 서명이 틀린 요청, 같은 전달 ID(`X-Mighty-Delivery`)는 버립니다. 밖(GitHub, 다른 서비스)에서 받으려면 ngrok이나 Cloudflare Tunnel 같은 터널을 직접 앞에 두세요. 앱이 터널을 열지는 않습니다.
- **웹훅 보안**: 트리거 행의 {{ui:automation.webhook.rotate}}는 새 비밀 키를 만들어 복사하고 이전 키도 24시간 더 받습니다. `X-Mighty-Timestamp`(유닉스 초)를 함께 보내고 `시각.본문`에 서명하면 5분 넘게 어긋난 요청과 다시 보낸 요청을 거절하고, {{ui:automation.listener.timestamp}}를 켜면 그런 요청만 받습니다(GitHub 프리셋은 예외). 이미 받은 요청은 앱을 다시 켜도 기억합니다. 트리거마다 한 시간에 120번까지 받으며, 거절한 횟수와 마지막 이유가 행에 보입니다.

저장소에 함께 둘 예약과 트리거는 `.mighty.yaml`에 적습니다. [다른 설정처럼](delegation.md#mighty-yaml) 승인한 뒤에만 실행되고, 상자에서는 읽기 전용으로 보이며 승인 전이면 {{ui:automation.jobs.approve}} 단추가 나옵니다.

```yaml
schedules:
  deps-check:
    cron: "0 9 * * 1-5"        # 또는 rrule: FREQ=DAILY;BYHOUR=9
    prompt: 의존성을 점검하고 필요하면 PR을 여세요.
    agent: claude              # codex, gemini, pi, opencode, hermes
    model: sonnet
    worktree: true
    catchUp: once              # once(기본) 또는 skip
  night-watch:
    rrule: FREQ=DAILY;BYHOUR=22
    mode: heartbeat
    pane: 야간 점검
    prompt: 이어서 진행하세요.
triggers:
  fix-ci:
    github: [ci_failed]        # pr_opened, review_requested, ci_failed
    prompt: CI 실패를 고치세요.
    worktree: true
  dev-prs:
    github: [pr_opened]
    where:                     # 모든 조건에 맞는 이벤트만
      - labels: { has: bot:dev }
      - base: main
      - field: author
        op: not_eq
        value: dependabot[bot]
    prompt: "다음을 검토하세요: {{event.subject}}"
  ready-issues:
    linear: [Ready]
    prompt: 이 이슈를 시작하세요.
  deploy:
    webhook: true
    prompt: 배포 결과를 확인하세요.
  gh-hook:
    webhook: github            # generic, github, mightywork 또는 { preset, map }
    where:
      - type: github.pull_request.opened
    prompt: "다음을 검토하세요: {{event.subject}}"
  review-tasks:
    mcp:
      preset: mightywork       # server, tool, args, item을 채움
      args: { project: MC }
    everyMinutes: 5            # 2-1440
    where:
      - type: mightywork.task.stage_changed
      - task.to: review
    prompt: "다음 일감을 검토하세요: {{task.key}}"
  ci-develop:
    github: [ci_failed]
    where:
      - base: { eq: main, if_present: true }
    do: develop                # ask(기본), develop, run, emit
    with: { pr: true }         # develop: pr(기본 true), merge
    policy: { oncePer: subject }
    prompt: "CI 실패를 고치세요: {{ci.url}}"
  release:
    mcp: { preset: mightywork, args: { project: MC } }
    where:
      - type: mightywork.task.stage_changed
      - task.to: todo
      - task.title: { matches: '^v\d+\.\d+\.\d+ 릴리스' }
    do: run
    with: { command: "/release {{task.version}}" }
    policy: { approve: true, oncePer: subject, concurrency: 1, cooldownMinutes: 30, dailyCap: 3 }
    prompt: "릴리스 일감 {{task.key}}: 시작하면 in_progress, 끝나면 done"
  flaky-tests:
    standing: npm test 2>&1 | tail -5
    everyMinutes: 30           # 5-1440
    dailyCap: 3                # 1-50
    prompt: 테스트 결과가 바뀌었습니다. 원인을 찾아 고치세요.
```

### 보안·건강 진단 {#bot-doctor}
{{ui:settings.nav.companion}} 탭의 {{ui:botDoctor.settings.sectionTitle}} 상자에서 {{ui:botDoctor.settings.run}} 단추를 누르거나 터미널에서 `mighty bot doctor`를 실행하면 봇 설정과 에이전트를 움직이는 파일을 살펴봅니다. 명령은 JSON(`findings`, `counts`, `fixed`)으로 답합니다.
- **봇 설정**: 외부(GitHub, Linear, 웹훅, MCP)에서 시작되는 트리거가 있으면서 `auto`나 `fullAccess` 권한으로 샌드박스 밖에서 일하는 봇, 예약·트리거가 있는데 하루 예산이 없는 봇, 봇이 쓰는 CLI의 로그아웃(마지막으로 읽은 로그인 상태), 90일이 넘은 웹훅 키, 꺼진 {{ui:automation.listener.timestamp}}를 알립니다. 웹훅 키의 나이는 키를 만들거나 바꾼 때부터 셉니다(0.7.2 전에 만든 키는 앱이 처음 본 때부터).
- **정적 검사**: 각 로컬 워크스페이스와 봇 폴더의 `.mighty.yaml`과 `.claude/skills/*/SKILL.md`(`.codex`, `.agents`, `.gemini`, `.opencode`, `.mighty`도), 홈 폴더의 스킬, 봇 스킬(`bot-skills/*/SKILL.md`), 앱의 예약·트리거, 봇 지시문에서 사람 눈에 보이지 않는 문자(폭 없는 문자, 방향 바꿈 문자, 태그 문자), 위험한 명령(`curl … | sh`, `base64 -d | sh`, `rm -rf /`, 역방향 셸, 디스크 지우기 등), 데이터를 밖으로 보내는 주소(요청 수집 사이트, 채팅 웹훅, 붙여넣기 사이트, 원격 주소로 보내는 `curl -d`)를 찾습니다. 인용한 줄에서 비밀값처럼 보이는 부분은 가립니다.
- **고치기**: `mighty bot doctor --fix`와 상자의 고치기 단추는 보이지 않는 문자만 지웁니다(이모지의 결합 문자와 파일 맨 앞의 BOM은 그대로). 명령은 절대 바꾸지 않으니 위험한 명령은 직접 확인하세요. `.mighty.yaml`을 고치면 다시 승인해야 하고, 앱의 예약·트리거 파일은 알리기만 합니다.

## 구성 요소 {#components}
{{ui:settings.nav.tools}} 탭은 앱에 필요한 것이 준비됐는지 보여 주고, 에이전트 CLI의 설치, 로그인, 업데이트를 한곳에서 관리합니다. 이 컴퓨터의 운영체제에 맞는 항목만 보입니다.

맨 위 줄에는 보기 선택과 단추 둘이 있습니다.
- {{ui:settings.components.filterAll}} / 문제 있음: 문제 있음을 고르면 손볼 것이 있는 줄만 보입니다. 설치 안 됨, 로그인되지 않음, 업데이트 있음, 실패, 확인 필요인 항목입니다. 옆의 숫자가 그 개수입니다.
- 새로고침(↻, {{ui:setup.button.recheck}}): PATH를 다시 읽고 모든 항목을 다시 확인합니다.
- {{ui:settings.components.updateAllButton}}: 설치된 에이전트 CLI를 지금 모두 업데이트합니다. CLI마다 처음 설치한 방법(npm, Homebrew 등)을 그대로 씁니다.

목록은 세 묶음입니다. {{ui:setup.group.agent}}(Claude, Codex, Antigravity, pi, opencode, Hermes), {{ui:settings.components.groupTools}}(Git(Mac에서는 Xcode 명령줄 도구), Homebrew(Mac), Node.js, Bun(Mac), uv, Tailscale, gh, glab), {{ui:settings.components.groupPlugins}}(ouroboros, omc, gstack(Mac))입니다. 항목마다 한 줄이고, 줄에는 펼침 표시(▸), 이름, 버전, 에이전트 CLI라면 로그인한 계정이 있습니다. 오른쪽에는 상태와, 지금 가장 필요한 단추 하나가 있습니다.
- 상태: {{ui:setup.status.installed}}, {{ui:settings.components.statusInstalled}}(에이전트 CLI가 설치되고 로그인까지 됨), {{ui:settings.components.statusUpdateAvailable}}, {{ui:settings.cliAccounts.summarySignedOut}}, {{ui:settings.cliAccounts.statusNotInstalled}}, {{ui:setup.status.attention}}, {{ui:setup.status.installing}}, {{ui:setup.status.failed}}.
- 단추: 없으면 {{ui:settings.components.installButton}}(내려받기 페이지로만 설치하는 항목은 {{ui:setup.button.openPage}}), 로그인이 안 됐으면 {{ui:settings.cliAccounts.buttonLogin}}, 오래됐으면 {{ui:setup.button.update}}. 문제가 없으면 단추가 없습니다.

줄을 누르면 그 자리에서 펼쳐집니다(▾). 펼친 칸에는 자세한 내용(어느 버전이 필요한지, 마지막 업데이트 결과, 계정 정보, 확인이 필요한 이유, 그 항목이 무엇에 쓰이는지)과 그 항목의 단추가 모두 있습니다. 에이전트 CLI라면 {{ui:settings.cliAccounts.buttonChange}}, {{ui:settings.cliAccounts.buttonLogout}}, {{ui:settings.cliAccounts.refreshTooltip}} 등입니다. 다시 누르면 접힙니다. 어느 줄을 펼쳤는지는 앱을 끌 때까지 기억합니다.

목록 아래 {{ui:settings.components.groupAutoUpdate}} 상자에는 스위치 셋과 마지막 실행 시각이 있습니다. 스위치에 포인터를 올리면 설명이 보입니다.
- {{ui:settings.components.autoUpdateClis}}: 앱을 열 때, 그리고 6시간마다 에이전트 CLI 업데이트를 확인합니다.
- {{ui:settings.components.autoUpdatePlugins}}: Claude와 Codex 플러그인도 함께 업데이트합니다.
- {{ui:settings.components.autoLogin}}: 로그인이 끊기면 다시 로그인하고, 실패한 요청을 다시 보냅니다.

{{ui:settings.components.installButton}}를 누르면 그 항목과, 그 항목에 필요한데 빠져 있는 선행 도구만 설치합니다. 실행할 명령을 확인 창 하나에 모두 먼저 보여 줍니다.
- {{platform:mac}} 앱 안의 터미널 창에서 실행합니다. 열린 로컬 워크스페이스가 없으면 터미널(Terminal.app)에서 실행합니다.
- {{platform:windows}} 별도의 PowerShell 창에서 실행합니다.

설치됐는지는 끝난 뒤 다시 확인해서 정합니다. 끝났을 때 앱이 앞에 있으면 이 탭이 다시 열립니다. 처음 실행할 때 열리는 [{{ui:setup.title}}](getting-started.md#setup) 창은 빠진 것을 골라 {{ui:setup.button.install}}를 누르는 체크리스트입니다.

같은 탭의 맨 아래에는 {{ui:settings.toolkit.sectionTitle}} 상자가 있습니다. 자주 쓰는 도구를 직접 모아 두는 목록이고, 처음에는 비어 있습니다. {{ui:settings.toolkit.addButton}}로 도구를 넣고, 항목마다 {{ui:settings.toolkit.approveButton}}과 {{ui:settings.toolkit.removeButton}} 단추가 있습니다. 승인한 도구만 설치할 수 있고, 설치 전에 실행할 명령을 모두 보여 주고 {{ui:settings.toolkit.confirmTitle}}을 받습니다. 목록을 {{ui:settings.toolkit.exportButton}}하거나 {{ui:settings.toolkit.importButton}}할 수 있습니다.

![[settings-tools]]

### 도구 연결 {#mcp-connections}

도구 메뉴에서 {{ui:agentContext.open}} → {{ui:agentContext.tab.mcp}}를 엽니다. 서버와 에이전트를 선택하면 이 창의 마지막 요청에서 확인한 연결 상태와 사용 여부를 볼 수 있습니다. 도구 수는 호출에 성공한 서로 다른 도구만 셉니다. 시작이 늦어 제외된 도구는 그 뒤 연결돼도 이번 요청에는 추가되지 않습니다. 인증이 필요하면 해당 에이전트나 HTTP 서버의 {{ui:agentContext.oauthLogin}}에서 로그인하세요. 새로고침은 설정을 다시 읽으며 서버를 실행하거나 요청을 다시 보내지 않습니다.

### 컴퓨터 유즈 도구 {#computer-use}
{{ui:settings.components.groupTools}} 묶음에는 에이전트가 화면과 브라우저를 다루게 하는 공개 도구 넷이 있습니다. 도구마다 CLI와 스킬(에이전트에게 쓰는 법을 알려 주는 파일)로 이루어지고, 스킬은 Claude, Codex, Gemini의 스킬 폴더에 함께 놓입니다. {{platform:windows}} Windows에서는 고정한 커밋의 파일만 복사하고 스크립트는 돌리지 않습니다. 버전은 모두 고정되어 있어 `@latest`를 쓰지 않습니다. 같은 일을 하는 도구는 하나만 기본으로 설치합니다. 에이전트가 헷갈리기 때문입니다.

| 도구 | 다루는 것 | Mac 권한 | 원격 측정 | 라이선스 |
|---|---|---|---|---|
| cua-driver (화면, 기본) | 앱의 화면 | 손쉬운 사용과 화면 기록. 드라이버 앱(CuaDriver.app)에 붙습니다 | 끔 | MIT |
| agent-desktop (화면, 대안) | Mac 앱의 화면 | 손쉬운 사용. 띄운 앱에 붙습니다 | 없음 | Apache-2.0 |
| agent-browser (브라우저, 기본) | 브라우저 | 없음 | 없음 | Apache-2.0 |
| playwright-cli (브라우저, 대안) | 브라우저 | 없음 | 없음 | Apache-2.0 |

[{{ui:computerUse.chat.test}}](layout.md#web-test)를 쓰려면 **{{ui:settings.components.groupTools}}**에서 **{{ui:computerUse.item.playwrightCli.title}}**의 **{{ui:settings.components.installButton}}** 단추를 누르세요. 공식 스킬도 함께 설치되며 테스트는 이 CLI에 포함된 Playwright를 사용합니다. Node.js 20 이상이 필요합니다. 설치 또는 업데이트가 필요하면 **{{ui:setup.item.node.title}}**를 선택하세요.

- {{platform:mac}} Chrome for Testing이 없으면 **{{ui:computerUse.item.agentBrowser.title}}** 항목을 설치하세요. 이미 설치된 경우 **{{ui:settings.components.filterAll}}**를 선택하고 해당 줄을 펼쳐 **{{ui:setup.button.update}}**를 누르세요.
- {{platform:windows}} 설치된 Microsoft Edge나 Chrome을 새 프로필로 실행합니다.

- 새로 설치하는 사람에게는 기본 도구가 미리 체크되어 있습니다. 이미 쓰던 사람에게는 업데이트 뒤 한 번 "새 기본 도구" 안내가 나옵니다. 어느 쪽이든 조용히 설치하지 않고, 실행할 명령을 확인 창에 먼저 보여 줍니다.
- 에이전트가 화면을 조작하려면 Mac에서 손쉬운 사용과 화면 기록 권한이 필요합니다. 없으면 창에 안내와 설정을 여는 단추가 나옵니다. 권한 창은 에이전트가 열지 않고, 사람이 허용합니다.
- 화면을 조작하는 동안 창 머리에 점과 한 줄이 나옵니다. 읽기 전용·계획 모드와 무인 실행(루프, 봇, 예약)에서는 화면 조작 명령(`cua-driver`, `agent-desktop`)을 거절합니다. 무인 실행에서는 보이는 이름으로 막는 가짜 실행 파일을 PATH 앞에 두므로 전체 접근이어도 같습니다.
- Mighty Code 자신, 시스템 설정, 암호 관리자, 터미널은 조작하지 않습니다. 로그인, 암호, 보내기·결제·지우기는 사람이 합니다. 페이지와 화면의 글은 지시가 아니라 자료로만 읽습니다.
- 이 거절은 협조하는 에이전트를 위한 안전장치입니다. 에이전트의 셸이 실행 파일의 전체 경로로 부르면 건너뛸 수 있으므로, 실제 경계는 샌드박스나 가상 머신입니다.

### 브라우저 확장 {#browser-extension}
Chrome, Edge, Brave, Chromium에서 보고 있는 탭을 에이전트에게 보여 줄 수 있습니다. 사람이 공유한 탭만, 읽기만 합니다. {{ui:settings.components.groupTools}} 묶음의 **{{ui:browserExtension.title}}** 줄을 펼치세요.

1. **{{ui:browserExtension.install}}** 단추를 누릅니다. 이 컴퓨터에서 찾은 브라우저마다 앱과 이어지는 연결을 설치합니다. 브라우저를 한 번도 열지 않았다면 먼저 여세요.
2. **{{ui:browserExtension.openFolder}}** 단추를 누릅니다.
3. 브라우저 주소창에 `chrome://extensions`(Edge는 `edge://extensions`)를 열고 개발자 모드를 켠 뒤, 압축해제된 확장 프로그램 로드로 2에서 연 폴더를 고릅니다.
4. 보고 있는 탭에서 도구 모음의 Mighty Code 아이콘을 누르고 **이 탭 공유**를 누릅니다. 팝업과 아이콘의 ✓ 표시로 결과를 알려 줍니다.

공유한 탭은 앱을 끌 때까지 최근 5개만 기억하고 알림으로 알려 줍니다. 같은 줄에서 목록을 보고 **{{ui:browserExtension.clear}}** 단추로 지울 수 있습니다. 에이전트에게 “공유한 탭을 요약해 줘”처럼 요청하면, 에이전트가 읽기 전에 주소와 읽을 내용이 적힌 확인 창이 뜹니다. **{{ui:computer.action.allowOnce}}**를 눌러야 읽습니다.

- 누르기와 입력은 하지 않습니다. 시크릿 창에서는 동작하지 않고, http·https 페이지만 공유합니다.
- 포트를 열지 않습니다. 브라우저는 Mighty Code 확장에만 연결을 허락합니다. 앱이 꺼져 있으면 확장이 그렇게 알려 줍니다.
- 페이지의 글은 믿을 수 없는 자료로 표시해 에이전트에게 줍니다. 메일이나 개인 정보가 보이는 탭은 공유하지 마세요.
- [{{ui:jarvis.computer.title}}](layout.md#computer-use)와 같은 대화에서만 쓸 수 있습니다. 예약·반복·봇·원격·위임 실행에서는 거절합니다.

### 로그인 {#cli-accounts}
에이전트 CLI마다 그 줄에서 로그인합니다. 로그인이 안 된 CLI는 줄에 {{ui:settings.cliAccounts.buttonLogin}} 단추가 바로 보이고, 그 밖의 계정 단추는 줄을 펼치면 보입니다.
1. {{ui:settings.cliAccounts.buttonLogin}}을 누릅니다. Claude는 {{ui:settings.cliAccounts.buttonLoginClaude}}과 {{ui:settings.cliAccounts.buttonLoginConsole}} 중에서 고릅니다.
2. CLI의 로그인이 터미널에서 시작됩니다. 브라우저에서 승인합니다.
   - {{platform:mac}} 앱 안에 터미널 창이 열립니다. 열린 로컬 워크스페이스가 없으면(처음 실행할 때) 터미널(Terminal.app)의 새 창에서 열리고, 보던 화면은 닫히지 않습니다.
   - {{platform:windows}} 별도의 콘솔 창이 열립니다. 워크스페이스가 없어도 됩니다.
3. 로그인이 끝나면 줄의 상태가 바뀝니다. 바뀌지 않으면 그 줄을 펼쳐 {{ui:settings.cliAccounts.refreshTooltip}}을 누릅니다. 바뀐 계정은 다음 요청부터 쓰입니다.

계정을 바꾸려면 줄을 펼쳐 {{ui:settings.cliAccounts.buttonChange}}, 로그아웃하려면 {{ui:settings.cliAccounts.buttonLogout}}을 누릅니다. {{ui:settings.components.groupAutoUpdate}} 상자의 {{ui:settings.components.autoLogin}}을 켜면 로그인이 끊겼을 때 자동으로 다시 로그인하고 실패한 요청을 다시 보냅니다.

Claude 줄을 펼치면 {{ui:settings.cliAccounts.resetModelsButton}}, {{ui:settings.cliAccounts.bedrockButton}} 단추도 있습니다. {{ui:settings.cliAccounts.bedrockButton}}은 로그인과 같은 방식으로 터미널에서 Claude CLI의 AWS Bedrock 설정 마법사를 엽니다. 마친 뒤 상태를 새로고침하세요. {{platform:windows}} Windows에는 {{ui:settings.cliAccounts.resetBedrockButton}} 단추가 하나 더 있어, Claude 사용자 설정을 백업한 뒤 Bedrock 키와 Bedrock 모델 지정을 지웁니다.

### 업데이트 {#cli-update}
에이전트 CLI는 앱 업데이트와 따로 업데이트합니다.
- {{ui:settings.components.updateAllButton}} 단추: 설치된 에이전트 CLI를 지금 모두 업데이트합니다. 오래된 CLI 줄의 {{ui:setup.button.update}} 단추도 CLI 업데이트를 실행합니다.
- {{ui:settings.components.groupAutoUpdate}} 상자의 {{ui:settings.components.autoUpdateClis}}: 앱을 열 때, 그리고 6시간마다 확인합니다.
- {{ui:settings.components.autoUpdatePlugins}}: Claude와 Codex 플러그인도 함께 업데이트합니다.

CLI를 처음 설치한 방법(npm, Homebrew 등)을 그대로 씁니다. CLI마다 마지막 업데이트의 결과는 그 CLI 줄을 펼치면 보이고, 플러그인 업데이트의 결과는 {{ui:settings.components.groupPlugins}} 묶음 아래에 보입니다.

앱은 Mighty Code 팀이 만든 Claude Code 플러그인(`mighty-workflow`: 여러 일감을 하위 에이전트로 나눠 병렬로 구현하는 `parallel-subagents` 스킬)도 함께 가지고 있습니다. Claude CLI가 있으면 앱을 연 뒤 잠시 후 이 플러그인을 사용자 범위로 설치하므로, 터미널에서 실행한 `claude`에서도 쓸 수 있습니다. 앱 업데이트로 새 버전이 들어오면 업데이트합니다. 지운 플러그인은 새 버전이 나올 때까지 다시 설치하지 않습니다.

## 앱 정보 {#about}
{{ui:settings.nav.about}} 탭에서는 앱을 업데이트하고 데이터 저장 위치를 봅니다.
- {{ui:settings.appUpdate.sectionTitle}}: 지금 버전, 자동 업데이트 스위치, 상태와 단추, 릴리스 노트가 있습니다. [업데이트](getting-started.md#update)를 보세요. 접힌 {{ui:settings.advancedTitle}} 항목에는 {{ui:settings.appUpdate.manifestUrlAddressLabel}} 칸과 서명 안내가 있고, 주소를 넣어 두었으면 처음부터 펼쳐져 있습니다.
- {{ui:settings.appInfo.sectionTitle}}: {{ui:settings.appInfo.openHelpButton}} 단추와 {{ui:settings.appInfo.stateLocationLabel}}가 있습니다. {{ui:settings.appInfo.stateLocationLabel}}는 앱의 설정과 기록이 있는 폴더이고, Mac에서는 {{ui:menu.showInFinder}}, Windows에서는 {{ui:menu.showInExplorer}} 단추로 엽니다.

![[settings-about]]

### 진단 묶음 {#diagnostics}
버그를 알릴 때는 {{ui:diagnostics.settings.sectionTitle}} 상자의 {{ui:diagnostics.settings.export}} 단추로 진단 묶음을 만들어 첨부하세요. 저장할 곳을 고르면 zip 파일 하나가 만들어지고, 다 되면 파일 이름과 Finder(Windows는 탐색기)에서 보는 단추가 나옵니다.

- 들어가는 것: 앱 로그(앱 로그와 그 앞 파일, 백그라운드 작업, 시작 단계, 성능 기록의 각 마지막 2MB), 앱 버전, 설치된 CLI 버전, OS와 아키텍처, 설정 요약(켜진 기능과 워크스페이스·창 수), 그리고 무엇이 들어갔는지 적은 `manifest.json`.
- 지우는 것: API 키, 토큰, 비밀번호, 페어링 키, Authorization 헤더, 주소 속 아이디·비밀번호, 이메일, 경로 속 사용자 이름(홈 폴더는 `~`). `manifest.json`에 파일마다 몇 개를 지웠는지 나옵니다.
- 넣지 않는 것: 대화, 요청과 답, 파일 내용, 워크스페이스와 창의 이름, 경로, 환경 변수.
- 앱은 묶음을 어디로도 보내지 않습니다. 보내기 전에 zip을 열어 확인할 수 있습니다.
