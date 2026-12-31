---
title: 자주 묻는 질문과 문제 해결
order: 13
section: faq
---
## 요청을 보낼 수 없어요 {#cannot-send}
- 입력창 아래에 보내지 못하는 이유가 보입니다. CLI가 설치되지 않았거나 로그인이 필요하면 {{ui:menu.settings}} → {{ui:settings.nav.tools}}를 확인하세요.
- 터미널 창에는 파일을 첨부할 수 없습니다. AI 실행 창을 쓰세요.
- 실행 중일 때 {{kbd:Enter}}는 기본으로 바로 보내지 않고 대기열에 넣습니다. 입력창 아래 {{ui:composer.busySend.title}}에서 에이전트를 골라 두면 그 에이전트의 새 worktree에서 바로 실행합니다. [실행 중에 이어서 요청하기](agent-pane.md#queue)를 보세요.

## 모델 목록에 원하는 모델이 없어요 {#model-missing}
1. 모델 칩을 열고 {{ui:composer.model.refresh}}을 누릅니다.
2. 그래도 없으면 {{ui:settings.nav.tools}} 탭의 Claude 줄에서 {{ui:settings.cliAccounts.resetModelsButton}} 단추를 누릅니다.
3. 직접 쓰는 모델 이름은 {{ui:settings.nav.models}} 탭의 {{ui:settings.phaseModels.registeredTitle}}에 더할 수 있습니다.

## 로그인이 자꾸 끊겨요 {#login}
{{ui:settings.nav.tools}} 탭의 {{ui:settings.cliAccounts.autoLoginToggle}}을 켜세요. 끊긴 순간 다시 로그인을 시작하고, 실패한 요청을 다시 보냅니다. [로그인이 끊겼을 때](approvals.md#login-recovery)를 보세요.

## 한글 입력이 자모로 풀려요 {#korean-input}
메뉴 막대의 {{ui:menu.workspace}} 메뉴에서 {{ui:menu.reconnectInputMethod}} 항목을 누르세요. 그래도 계속되면 {{ui:menu.saveInputDiagnostics}}으로 진단 파일을 저장해 알려 주세요.

> [!warning]
> 앱이 실행 중일 때 앱 파일을 덮어쓰거나 앱을 두 개 띄우지 마세요. macOS 입력기 연결이 끊어져 한글이 자모로 풀릴 수 있습니다. 업데이트는 앱이 받아 두었다가 종료할 때 설치하게 두거나, 앱 안의 {{ui:settings.appUpdate.restartNowButton}}을 쓰세요([업데이트](getting-started.md#update)).

## Antigravity가 명령이나 파일 쓰기를 거절해요 {#antigravity-denied}
Antigravity는 일하는 도중에 물어볼 수 없어서, 물어봐야 하는 작업은 건너뛰고 턴을 끝냅니다. 그러면 실행 창에 거절한 작업을 모은 카드가 뜹니다. {{ui:permission.allowOnce}}이나 {{ui:antigravity.permission.allowAlways}}을 누르면 같은 대화에서 이어서 진행합니다. 규칙 파일을 직접 고치지 않아도 됩니다. [Antigravity의 권한 카드](approvals.md#antigravity-permission)를 보세요.

## Antigravity 카드의 {{ui:antigravity.permission.allowAlways}}이 꺼져 있어요 {#antigravity-once-only}
명령을 잇거나 파이프·리디렉션을 쓰거나 데이터를 지울 수 있는 명령은 {{ui:permission.allowOnce}}만 할 수 있습니다. 규칙은 그 글자로 시작하는 모든 명령을 허용하므로 그런 규칙을 계속 두면 위험하기 때문입니다. [Antigravity의 권한 카드](approvals.md#antigravity-permission)를 보세요.

## 휴대폰이 연결되지 않아요 {#phone}
- 컴퓨터의 {{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}} 탭에서 {{ui:settings.mobileRemote.allowToggle}}(Windows는 {{ui:windows.mobile.allow}})이 켜져 있는지 봅니다.
- 상태가 릴레이 연결 중에서 멈춰 있으면 {{ui:settings.mobileRemote.reconnectButton}} 단추를 누릅니다.
- 휴대폰 {{ui:phone.tabs.hosts}} 탭에 {{ui:phone.hosts.reachability.unauthorized}}가 보이면 컴퓨터에서 키를 다시 만들었거나 이 휴대폰의 연결을 해제한 것입니다. QR 코드로 다시 연결하세요.
- 컴퓨터가 잠자기 상태이면 연결되지 않습니다. 전원에 연결되어 있으면 에이전트가 일하는 동안에는 저절로 잠들지 않지만({{ui:settings.keepAwake.toggle}}), 뚜껑을 닫거나 배터리로 쓰거나 직접 잠재우면 잠듭니다. 일이 없을 때도 연결하려면 운영체제의 잠자기 설정을 바꾸세요([잠들지 않게 하기](settings.md#keep-awake)).
- 0.4.58 전에 연결한 휴대폰에 알림이 오지 않으면 QR 코드로 한 번 다시 연결하세요. 기본 릴레이가 새 서버로 바뀌었습니다([알림](phone.md#notifications)).

## 실행 창을 닫으면 대화가 사라지나요? {#history}
아니요. 대화 기록은 CLI의 세션으로 남습니다. 같은 폴더에서 에이전트 창을 새로 추가할 때 {{ui:resume.choice.resume}} 단추를 고르면 이어갈 수 있습니다. [이전 세션 이어가기](layout.md#resume)를 보세요.

## 창이 많고 대화가 길어도 느려지지 않나요? {#many-panes}
느려지지 않게 만들었습니다. 화면은 창마다 최근 블록만 들고 있습니다(보이는 창은 120개, 다른 탭에 가려진 창은 24개). 대화를 위로 스크롤하면 맨 위에 이전 블록 수가 보이고, 맨 위에 가까워지면 100개씩 더 불러옵니다. 읽던 자리는 그대로 있습니다. 긴 도구 출력은 블록을 펼칠 때, 그림은 화면에 보일 때만 받습니다. 쓰지 않는 워크스페이스의 창은 잠시 뒤 디스크로 내려갔다가 다시 열면 돌아옵니다. 앱이 창마다 남겨 두는 블록은 최근 400개까지이고, 전체 대화는 CLI의 세션에 남습니다. 창 메뉴의 {{ui:pane.menu.copyLog}}는 화면에 보이는 부분이 아니라 앱이 가진 기록 전체를 복사합니다.

## 내 데이터는 어디에 저장되나요? {#data}
앱의 설정과 기록은 이 컴퓨터에만 저장됩니다. 위치는 {{ui:settings.nav.about}} 탭의 {{ui:settings.appInfo.stateLocationLabel}}에서 봅니다. AI에게 보내는 요청은 각 CLI가 그 회사의 서비스로 보냅니다. 휴대폰 원격을 쓰면 내용이 암호화된 채로 릴레이를 지나갑니다.
