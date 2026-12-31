---
title: 휴대폰 원격
order: 10
section: phone
---
휴대폰 앱으로 밖에서도 Mac이나 Windows PC의 Mighty Code를 보고 다룰 수 있습니다. 작업 상태를 보고, 요청을 보내고, 승인과 질문에 답합니다.

컴퓨터와 휴대폰은 릴레이 서버를 거쳐 연결됩니다. 기본 릴레이가 앱에 들어 있어 따로 준비할 일은 없습니다. 내용은 처음부터 끝까지 암호화되어 릴레이는 내용을 볼 수 없습니다. 공유기 포트를 열거나 VPN을 쓸 필요가 없습니다. Tailscale을 쓰고 있다면 [릴레이 없이 직접](#direct) 연결할 수도 있습니다.

## 휴대폰 앱 받기 {#get-app}
[다운로드 페이지](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/index.html)에서 Android 앱(APK)을 받아 설치합니다.

작은 수정은 앱이 스스로 받습니다. 앱을 열 때 새 버전을 받아 두면 {{ui:phone.tabs.hosts}} 탭 위에 안내가 뜨고, **{{ui:phone.bundleUpdate.restart}}**을 누르거나 다음에 앱을 다시 열 때 적용됩니다. 앱의 기본 부분(권한, 알림, 음성 같은 기능)이 바뀐 버전은 지금처럼 다운로드 페이지에서 APK를 다시 받아야 합니다.

## 연결하기 {#pair}
컴퓨터에서:
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.remote.phoneTab}} 탭을 엽니다.
2. {{ui:settings.mobileRemote.allowToggle}}을 켭니다. Windows에서는 {{ui:windows.mobile.allow}}입니다. 옆에 연결 상태가 보이고, 릴레이 연결 중에서 멈춰 있으면 {{ui:settings.mobileRemote.reconnectButton}} 단추를 누릅니다.
3. {{ui:windows.mobile.pairingTitle}} 항목에 QR 코드와 세 단계 안내가 나타납니다.

휴대폰에서:
1. 휴대폰 앱을 열고 {{ui:phone.tabs.hosts}} 탭의 {{ui:phone.hosts.addHost}}를 누릅니다. 처음 열면 연결 안내가 먼저 보입니다.
2. {{ui:phone.pair.mode.qr}}으로 컴퓨터의 QR 코드를 찍습니다. 카메라를 쓸 수 없으면 컴퓨터에서 {{ui:settings.mobileRemote.copyLinkButton}} 단추를 눌러 링크를 보내고 {{ui:phone.pair.mode.manual}}에 넣습니다. 링크에는 키가 들어 있어 비밀로 복사되고, 1분 뒤 클립보드에서 지워집니다.
3. {{ui:phone.pair.connect}}를 누르면 컴퓨터에 "새 기기 연결 요청" 창과 알림이 뜨고, 휴대폰에는 컴퓨터에서 허용해 달라는 안내가 보입니다. 컴퓨터에서 {{ui:settings.mobileRemote.approval.allow}}을 누르면 연결되고, 컴퓨터의 {{ui:settings.mobileRemote.connectedDevicesTitle}}에 그 휴대폰이 나타납니다. 60초 안에 허용하지 않거나 {{ui:settings.mobileRemote.approval.refuse}}을 누르면 연결되지 않습니다(기본 단추는 거절입니다). 직접 페어링한 휴대폰이 아니면 허용하지 마세요.

QR 코드 옆에는 {{ui:settings.mobileRemote.hostIdLabel}}와 {{ui:settings.mobileRemote.keyLabel}}가 있습니다. 키는 보기 단추를 눌러야 보입니다. QR 코드, 링크, 키는 한 번만 쓸 수 있는 페어링 코드입니다. 화면에 떠 있는 동안은 계속 쓸 수 있고, 화면을 닫으면 10분 뒤 만료되며, 한 기기가 연결되거나 거절되면 새 코드로 바뀝니다. 이미 연결된 기기는 기기 토큰으로 연결하므로 허용을 다시 묻지 않습니다.

{{ui:windows.mobile.connectionTitle}} 항목에는 연결 방법이 둘 있습니다.
- {{ui:windows.mobile.relayTitle}}: 기본 방법입니다. 따로 할 일은 없습니다.
- {{ui:mobileRemote.direct.toggle}}: 포트를 정하고 적용하며, 아래에 상태가 보입니다. [Tailscale로 직접 연결](#direct)을 보세요.

![[settings-mobile]]

연결된 휴대폰과 [페어링한 컴퓨터](remote.md#pair)는 {{ui:settings.mobileRemote.connectedDevicesTitle}} 목록에 한 줄씩 보이고, 컴퓨터는 컴퓨터 아이콘으로 구분됩니다(앱을 다시 켜도 유지됩니다). 이 목록은 기기가 하나라도 있으면 휴대폰 연결 스위치가 꺼져 있어도 보입니다. 기기를 더 이상 쓰지 않으면 그 줄의 {{ui:settings.mobileRemote.revokeRowButton}} 단추를 누릅니다. 그 기기만 해제되고 다른 휴대폰과 컴퓨터는 그대로 연결됩니다. 이때 화면의 페어링 코드도 새로 바뀝니다. 이미 연결한 휴대폰을 QR 코드로 다시 연결하면 새 기기처럼 허용을 묻고(같은 기기를 대체한다고 알려 줍니다), 허용하면 예전 연결은 더 이상 쓰이지 않습니다.

> [!warning]
> {{ui:settings.mobileRemote.regenerateKeyButton}}를 누르면 연결된 휴대폰과 페어링한 컴퓨터가 모두 해제되고, 이 컴퓨터의 릴레이 ID와 암호 키도 새로 만들어져 모든 기기를 새 QR 코드나 링크로 다시 연결해야 합니다. 누군가 허락 없이 연결했거나 기기를 잃어버렸을 때 쓰세요.

## 휴대폰에서 볼 워크스페이스 {#workspaces}
{{ui:settings.remote.phoneTab}} 탭의 {{ui:settings.mobileRemote.workspacesTitle}}에서 페어링한 휴대폰이 이 컴퓨터의 어떤 워크스페이스를 볼지 고릅니다.
- {{ui:settings.mobileRemote.workspacesAll}}: 기본값입니다. 이 컴퓨터의 워크스페이스를 모두 보고, 그 창과 파일(`.env` 같은 파일도), 실행을 엽니다.
- {{ui:settings.mobileRemote.workspacesShared}}: [{{ui:settings.remote.shareTitle}}](remote.md#share)에서 지금 공유하는 워크스페이스만 보입니다. 공유를 끄면 휴대폰에는 워크스페이스가 하나도 보이지 않고, 다른 워크스페이스의 창·파일·작업 지도를 열거나 요청을 보낼 수 없으며 그 창의 알림도 오지 않습니다.

바꾸면 휴대폰의 다음 요청부터 적용되고, 연결은 끊기지 않습니다.

## Tailscale로 직접 연결 {#direct}
Mac과 휴대폰이 같은 [Tailscale](https://tailscale.com) 네트워크에 있으면 휴대폰은 릴레이를 거치지 않고 Mac에 바로 연결합니다. 연결 방법도 암호화도 그대로이고, Mac에 닿지 않을 때는 알아서 릴레이로 연결합니다.

1. Mac과 휴대폰에서 Tailscale을 켜고 같은 계정으로 로그인합니다.
2. 컴퓨터의 {{ui:settings.remote.phoneTab}} 탭에서 {{ui:mobileRemote.direct.toggle}}이 켜져 있는지 봅니다(기본으로 켜져 있습니다). 아래 줄에 Tailscale 주소가 보이면 준비된 것입니다. {{ui:mobileRemote.direct.status.notFound}}이 보이면 Mac의 Tailscale이 꺼져 있는 것입니다.
3. 이미 연결한 휴대폰은 다시 연결할 필요가 없습니다. 다음에 연결할 때 Mac이 주소를 알려 줍니다.

휴대폰의 {{ui:phone.tabs.hosts}} 탭에서 연결된 Mac 카드에 {{ui:phone.direct.route.direct}} 또는 {{ui:phone.direct.route.relay}}가 표시됩니다.

Windows PC에서도 같습니다. 다만 Windows 방화벽이 연결을 막지 않도록 규칙이 하나 필요합니다. {{ui:settings.remote.phoneTab}} 탭 아래의 {{ui:settings.remote.firewallTitle}} 항목에서 {{ui:remote.windows.firewall.add}} 단추를 누르고 Windows의 관리자 확인을 허용하세요. 이 규칙은 Tailscale 주소에서 이 앱으로 오는 연결만 허용합니다. 규칙이 있으면 {{ui:remote.windows.firewall.update}} 단추로 지금 쓰는 포트에 맞춰 고치고, {{ui:remote.windows.firewall.remove}} 단추로 지웁니다. 직접 연결이나 휴대폰 연결을 끄면 규칙도 함께 지우고(이 컴퓨터가 워크스페이스를 [공유](remote.md#share) 중이면 그 포트에 필요하므로 남깁니다), 이때도 관리자 확인을 묻습니다. 이 규칙은 휴대폰 직접 연결의 포트와 워크스페이스 공유의 포트를 함께 여는 하나의 규칙이라, {{ui:settings.remote.shareTitle}} 탭에서 고쳐도 같은 규칙이 바뀝니다([Windows 방화벽](remote.md#firewall)).

## 휴대폰에서 할 수 있는 일 {#use}
휴대폰 앱 아래에는 탭이 네 개 있습니다. {{ui:phone.tabs.hosts}} 탭의 {{ui:phone.settings.title}}에서 {{ui:phone.settings.showBots}}를 켜면 {{ui:phone.tabs.bots}} 탭이 하나 더 생깁니다.

| 탭 | 내용 |
|---|---|
| {{ui:phone.tabs.dashboard}} | {{ui:phone.dashboard.title}}: 연결한 모든 컴퓨터의 실행 중, 응답 대기, 완료 개수를 합쳐 보이고, 그 아래 컴퓨터마다 워크스페이스와 세션을 차례로 보입니다. 세션을 열어 대화를 보고 요청을 보냅니다. |
| {{ui:loop.ui.tab}} | 연결한 모든 컴퓨터의 루프. 기다리는 루프가 맨 위에 오고, 탭의 숫자는 나를 기다리는 루프의 수입니다. [루프 보기](loops.md#phone)를 보세요. |
| {{ui:phone.tabs.alerts}} | 답이 필요한 승인·질문과 끝난 작업 |
| {{ui:phone.tabs.bots}} | 연결한 모든 컴퓨터의 봇과 그 상태, 승인 대기, 봇 리포트({{ui:badge.beta}}). 처음에는 숨겨져 있습니다. [봇](#bots)을 보세요. |
| {{ui:phone.tabs.hosts}} | 연결한 컴퓨터(Mac·Windows)와 연결 상태 |

앱을 열면 지난번에 받은 내용을 먼저 보이고, 컴퓨터에 연결되면 새 내용으로 바꿉니다. 그 전까지는 읽을 수만 있습니다.

세션 안에서는 요청 보내기와 중지, 모델·권한·사고 강도 바꾸기, 슬래시 명령, 파일 첨부, 워크스페이스 파일 보기(읽기 전용)를 할 수 있습니다.

작업이 실행 중인 세션에서는 보내기 단추가 {{ui:queue.add}} 단추로 바뀌고, 보낸 글은 그 창의 다음 요청으로 대기열에 들어갑니다. 실행 중인 작업에 글을 바로 전달하지는 않습니다.

컴퓨터의 앱이 충분히 새로우면 대기 중인 요청에 {{ui:queue.runNow}} 단추가 보입니다. 누르면 컴퓨터가 정하는 대로 그 요청을 컴퓨터의 새 worktree 자식 창이나 이 창에서 실행합니다. 지금 실행할 수 없는 요청의 단추는 흐리게 표시되고, 누르면 까닭을 알려 줍니다. 휴대폰에서는 에이전트를 고르지 않습니다.

컴퓨터의 앱이 대기열 고치기를 지원하면 요청마다 {{ui:queue.edit}}와 ↑·↓ 단추도 보입니다. {{ui:queue.edit}}는 그 자리에서 글을 고치고 {{ui:queue.editSave}}으로 저장합니다(글을 비우면 저장되지 않습니다). ↑·↓는 순서를 바꾸고, 컴퓨터는 바뀐 순서대로 실행합니다. 컴퓨터가 이 창에 보류한 행은 고치거나 옮기거나 지울 수 없습니다.

{{ui:phone.session.view.blocks}} 보기에서는 끝난 요청이 요청과 {{ui:phone.blocks.finalResult}}로 바로 보입니다. 진행 과정은 한 줄로 접혀 있고, 누르면 펼쳐집니다. 실행 중인 요청은 모든 단계를 보여 줍니다.

{{ui:phone.blocks.finalResult}}에서 밑줄이 있는 파일명이나 그림을 누르면 해당 요청의 파일 미리보기가 열립니다. {{ui:phone.session.view.log}}에서도 데스크톱 앱이 답변과 파일을 연결해 보낸 경우 같은 링크를 누를 수 있습니다. 위치를 확인할 수 없는 파일은 이름이나 경로만 보입니다. 외부 그림은 링크를 눌러야 브라우저에서 열립니다. 긴 답변을 접어도 본문에서 가려진 웹 링크와 파일 이름이 최대 다섯 개까지 보입니다. 나머지는 {{ui:phone.blocks.resultMore}}를 눌러 확인하세요.

답변이 길어 접혀 있어도 카드 아래 {{ui:graph.resultFiles.title}}에서 파일을 찾을 수 있습니다. 이름 아래에는 폴더가 보입니다. 처음 다섯 개가 표시되고 나머지는 아래 단추로 펼칩니다. 파일 목록은 성공한 요청에 붙으며 최근 요청의 파일부터 유지합니다. 다른 컴퓨터의 워크스페이스나 목록을 보내지 않는 구버전에서는 보이지 않습니다.

데스크톱 앱이 변경 내역을 지원하고 이 요청에서 소스나 Markdown 파일을 바꿨다면, 미리보기 상단에 {{ui:files.changes.show}}과 {{ui:files.changes.full}}가 나타납니다. 처음에는 변경된 줄과 이전·이후 줄 번호가 보입니다. 추가한 줄은 초록색, 삭제한 줄은 빨간색입니다.

데스크톱 앱(Mac과 Windows)에서 [마이티 오케스트레이션](delegation.md)으로 만든 자식 창은 세션 목록에서 부모 창 바로 아래 한 단 들여 보이고, 오른쪽에 {{ui:delegation.child.state.reported}}, {{ui:delegation.child.state.merged}} 같은 상태가 붙습니다. 이 정보를 보내지 않는 예전 앱의 자식 창은 평범한 창처럼 목록에 보입니다. 자식을 병합하거나 버리는 일은 휴대폰에서는 못 하고, 데스크톱 앱(Mac 또는 Windows)에서만 합니다. 비교 실행의 자식만은 아래 비교 결과에서 병합하거나 폐기할 수 있습니다. Antigravity를 쓰는 데스크톱 앱(Mac 0.4.23 이상, Windows 0.4.28 이상)의 Gemini 창은 Antigravity({{ui:badge.beta}})로, 그보다 오래된 앱의 창은 Gemini로 보입니다.

자기 worktree에서 일하는 창은 창 화면 위에 worktree 막대가 보입니다. PORT 옆에 그 worktree에 배정한 포트 범위(예: `:41010–41019`)가, 그 아래에 실행 중인 [실행 액션](delegation.md#mighty-yaml)과 그 개발 서버 주소가 보입니다. 주소는 컴퓨터의 주소라서 누르면 복사만 합니다. 컴퓨터가 Mighty Code 0.6.0 이후이면 {{ui:phone.worktree.runStart}}·{{ui:phone.worktree.runStop}} 단추로 그 실행 액션을 휴대폰에서 시작하고 멈춥니다. 컴퓨터에서 승인한 `.mighty.yaml`의 실행 액션만 보이고(휴대폰은 명령이 아니라 이름만 보냅니다), SSH·원격 워크스페이스에서는 돌지 않으며, 시작·멈춤마다 컴퓨터의 그 창 기록에 한 줄이 남습니다. 컴퓨터가 [Tailscale](#direct)에 있고 개발 서버가 그 Tailscale 주소에서도 듣고 있으면(예: `--host 0.0.0.0`으로 띄운 서버) 주소가 Tailscale 주소로 보이고, 누르면 휴대폰 브라우저에서 열립니다. 휴대폰도 같은 Tailscale 네트워크에 있어야 합니다. `localhost`에서만 듣는 서버는 밖으로 내보내지 않고 예전처럼 주소를 복사합니다. {{ui:git.checks.tab}} 단추를 누르면 데스크톱 앱 점검 탭과 같은 내용(커밋 안 된 변경, PR 상태, CI 검사, 해결 안 된 리뷰 스레드, 남은 할 일)을 읽기 전용으로 봅니다. 병합할 때 이 점검에 남은 경고가 있으면 그 목록을 보이고 한 번 더 묻습니다. {{ui:git.checks.merge.confirm}}을 누르면 병합합니다.

[비교 실행](delegation.md#compare)을 시작한 창에는 막대 아래에 비교 실행 카드가 보입니다. 누르면 {{ui:compare.view.title}}에서 자식마다 에이전트와 모델, 상태, 바꾼 파일, 걸린 시간, 비용, 테스트 결과를 보고, 보고를 마친 자식을 {{ui:compare.action.merge}}하거나 자식을 {{ui:compare.action.discard}}합니다. 병합한 뒤에는 나머지 자식을 한꺼번에 폐기할지 묻습니다({{ui:compare.rest.title}}).

터미널 알림이나 벨, 승인·질문 카드, 작업 환경 설정 실패가 있으면 세션 목록에서 창 제목 옆에 주황색 점이 나타납니다. {{ui:phone.tabs.dashboard}}에서 답할 요청이 있는 창은 {{ui:myWork.title}}에 모이고, 나머지 알림은 그 아래에 표시됩니다. 알림 줄을 누르면 가장 최근에 알림이 온 창이 열립니다. [갈라낸 창](delegation.md#fork)에는 원본 창으로 가는 링크가, 샌드박스에서 실행되는 창에는 {{ui:sandbox.badge}} 배지와 샌드박스가 마지막으로 막은 일이 보입니다. 이 표시들은 그것을 보내는 데스크톱 앱(0.6.0 이상)에서만 나옵니다.

## 홈 화면에서 작업과 사용량 보기 {#glance}
컴퓨터를 연결한 뒤 휴대폰 앱의 {{ui:phone.tabs.dashboard}}에서 {{ui:glanceMobile.short}}를 여세요. iPhone과 Android의 홈 화면 위젯 목록에서 Mighty Code를 찾아 소형·중형·대형으로 추가할 수도 있습니다.

- 위젯은 작업마다 단계 막대와 3/7 같은 숫자를 보여 줍니다. 답을 기다리는 작업이 맨 위에 옵니다. 큰 위젯에서는 맨 윗줄에 남은 한도도 보입니다. Android에서는 {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}} → {{ui:glanceMobile.layout}}에서 {{ui:glanceMobile.layoutProgress}}(기본), {{ui:glanceMobile.layoutLimits}}, {{ui:glanceMobile.layoutRings}}, {{ui:glanceMobile.layoutTasks}} 중 하나를 고를 수 있습니다.
- 위젯에서 누른 곳에 따라 앱의 {{ui:glanceMobile.nowTitle}} 화면에서 열리는 곳이 다릅니다. 작업을 누르면 그 작업의 창이, {{ui:glanceMobile.answer}}를 누르면 답을 쓰는 창이, 한도를 누르면 {{ui:glanceMobile.limitsTitle}}가 열립니다. 승인과 질문은 그 창에서 바로 답하고, 계획 승인처럼 대화 화면이 필요한 요청은 {{ui:glanceMobile.openTask}}로 엽니다. 앱은 작업을 열기 전에 상태와 권한을 다시 확인합니다.
- {{ui:glanceMobile.nowTitle}} 화면은 위에서부터 컴퓨터, 답이 필요한 작업, {{ui:glanceMobile.limitsTitle}}, 진행 중인 작업을 보여 주고, 오늘 사용량은 맨 아래 {{ui:glanceMobile.usageMore}}에서 봅니다. 오늘 사용량은 컴퓨터의 날짜와 시간대가 같을 때만 합산합니다. 계정 한도는 컴퓨터의 {{ui:settings.remote.phoneTab}}에서 따로 공유를 켜야 합니다. 같은 계정을 여러 컴퓨터에서 쓰면 각 컴퓨터에 같은 한도가 보일 수 있습니다.
- 위젯은 앱을 닫아 두어도 컴퓨터가 보내는 알림을 따라 바뀝니다. 알림이 없을 때 Android 위젯은 약 30분마다 스스로 갱신합니다. 배터리가 부족하거나 휴대폰이 절전 중이면 더 늦어질 수 있습니다. 바로 갱신하려면 Android 위젯 오른쪽 위의 ↻를 누르세요. 앱을 열지 않고 컴퓨터에 다시 묻습니다. 15분이 지나면 시각이 주황색으로 바뀌고 1시간이 지나면 작업을 숨깁니다. 앱에서는 {{ui:glanceMobile.nowTitle}} 화면의 ↻를 누르거나 아래로 당겨 갱신하세요.

처음에는 위젯에 이름이 보이지 않습니다. 휴대폰의 {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}}에서 {{ui:glanceMobile.showNames}}를 켜면 작업 행의 제목에 그 작업이 하는 일(요청 제목이나 루프 제목)을 표시하고, 직접 지정한 작업 이름·봇 이름·워크스페이스 이름과 컴퓨터 이름은 그 아래 줄에 표시합니다. 경로, 주소, 비밀처럼 보이는 글은 보이지 않고 대신 이름이 제목이 됩니다.

## 봇 {#bots}

Android 공유 메뉴에서 Mighty Code를 고르면 링크·텍스트·사진·PDF를 보낼 수 있습니다. 연결된 컴퓨터와 봇을 확인하고 전송을 누릅니다. 봇 상세 화면에서 일정과 트리거를 켜거나 끌 수 있습니다. 저장소에서 정의한 작업은 읽기 전용입니다.

{{ui:phone.tabs.bots}} 탭은 데스크톱 앱의 [봇 탭](agent-pane.md#bots)을 휴대폰에서 보는 {{ui:badge.beta}} 기능입니다. 연결한 컴퓨터를 모두 한 화면에 보이고, 컴퓨터가 둘 이상이면 컴퓨터 이름 아래에 나눠 보입니다. 봇은 아직 베타라서 이 탭은 처음에 숨겨져 있습니다. {{ui:phone.tabs.hosts}} 탭의 {{ui:phone.settings.title}}에서 {{ui:phone.settings.showBots}}를 켜면 아래 탭 줄에 나타납니다. 숨겨져 있어도 봇 알림을 누르면 이 화면이 열립니다.

- 맨 위의 {{ui:automation.approvals.title}}에는 [정책](agent-pane.md#bots)이 사람의 승인을 기다리게 한 트리거의 일이 보입니다. 이벤트와 {{ui:automation.approvals.rule}}, {{ui:automation.approvals.what}}, {{ui:automation.approvals.when}}이 보이고, {{ui:automation.approvals.run}}을 누르면 한 번 더 물은 뒤 컴퓨터에서 실행하며, {{ui:automation.approvals.skip}}는 바로 건너뜁니다. 승인은 앱 안에서만 합니다. 이 알림에는 단추가 없어 잠긴 휴대폰에서는 승인할 수 없습니다.
- 그 아래에 {{ui:bot.sidebar.otherBots}}, {{ui:bot.sidebar.workspaceBots}} 순서로 봇이 보입니다. 묶음마다 기다리는 봇이 맨 위에 옵니다. 줄마다 상태 점과 낱말({{ui:bot.sidebar.state.needsYou}}, {{ui:bot.sidebar.state.working}}, {{ui:bot.sidebar.state.idle}}, {{ui:bot.sidebar.state.asleep}}), @이름과 워크스페이스, 지금 하는 일이나 다음 실행 시각, 마지막 리포트가 보이고, 읽지 않은 리포트에는 작은 점이 붙습니다.
- 봇을 누르면 그 봇의 화면이 열립니다. {{ui:automation.jobs.runNow}}은 그 봇의 예약이나 트리거를 지금 실행합니다(여럿이면 하나를 고릅니다). {{ui:bot.menu.sleep}}·{{ui:bot.menu.wake}}로 봇을 재우거나 깨우고, {{ui:bot.report.open}}는 봇의 창을 엽니다. 아래에 그 봇의 최근 리포트가 보입니다.
- {{ui:phone.bots.view.reports}}은 모든 봇의 리포트를 최근 것부터 보입니다. 리포트를 열면 읽음으로 표시되고, 링크와 계기, {{ui:bot.report.rerun}}, {{ui:bot.report.open}} 단추가 보입니다. 리포트에는 링크만 실리고 파일 경로나 기록은 오지 않습니다.
- 휴대폰에서 볼 워크스페이스를 공유한 것만으로 정했다면 그 워크스페이스의 봇과 그 리포트, 그 트리거의 승인 대기만 보입니다.
- 탭의 숫자는 승인 대기와 기다리는 봇의 수입니다.
- 이 탭은 같은 기능이 있는 데스크톱 앱이 필요합니다. 데스크톱 앱이 그보다 오래되었으면 데스크톱 앱을 업데이트하라는 안내가 보입니다. 아주 오래된 휴대폰 앱으로 페어링했다면 지금 실행, 다시 실행, 승인 실행은 거절되니 다시 페어링하세요.
- **봇 홈과 모두 멈춤**: 봇 화면에는 최근 7일·30일 지표와 최근 실행 다섯 개가 보이고, {{ui:botHome.mute}}로 그 봇의 알림을 끄거나 켤 수 있습니다. 봇 탭 맨 위에는 컴퓨터마다 비상 단추 {{ui:automation.paused.pauseAndStop}}가 있습니다. 한 번 확인하면 그 컴퓨터의 모든 봇이 일정과 트리거로 시작하지 않고 지금 일하는 봇도 멈춥니다. 어느 휴대폰에서든 쓸 수 있습니다. 멈춰 있는 동안에는 배너와 {{ui:automation.paused.resume}} 단추가 나옵니다. 풀기는 모든 워크스페이스를 보는 최신 휴대폰에서만 되고, 일부 워크스페이스만 보는 휴대폰은 컴퓨터에서 풀어야 합니다.
- **한 번 알림 부탁**: 봇이 대화에서 한 번만 확인할 부탁(예: 어느 게시판에 새 글이 올라오면 한 번 알려 주기)을 제안하면, 그 봇의 화면과 대화 위에 데스크톱과 같은 {{ui:botOnce.title}} 카드가 나옵니다. 어디서 무엇을 언제까지 확인하는지 보고 {{ui:botOnce.start}}을 눌러야 시작하고, {{ui:botOnce.cancel}}를 누르면 아무것도 등록하지 않습니다. 제안한 마감은 {{ui:botOnce.ask.yes}}를 켜서 확인합니다. 주소나 찾을 말처럼 남은 질문과 고칠 점은 대화에 적으면 봇이 카드를 고쳐 다시 보여 줍니다({{ui:botOnce.fix}}는 대화 입력칸을 채워 줍니다). 시작한 부탁은 봇 화면의 {{ui:botOnce.wait.title}}에 상태, 마감, 마지막·다음 확인과 함께 보이고, {{ui:botOnce.wait.cancel}}로 그 부탁만 멈출 수 있습니다. 하루 예산을 넘어 시작하지 못한 실행에는 {{ui:phone.bots.usage}} 단추가 있어 오늘 사용 내역을 엽니다.

## 승인과 질문 {#approvals}
{{ui:phone.tabs.dashboard}}에서 **{{ui:myWork.title}}**을 누르면 {{ui:phone.tabs.alerts}}이 열립니다. 한 창에 질문 두 개와 권한 요청 한 개가 있으면 창은 한 개, 답할 요청은 세 건입니다. 탭의 숫자도 세 건입니다. 봇 실행 승인과 검토할 결과는 따로 표시합니다.

컴퓨터 이름과 창 제목을 확인하고 행을 누르면 원래 대화가 열립니다. 질문을 읽어도 답하기 전까지 남습니다. 다른 기기에서 답하면 해당 요청만 사라집니다. 같은 창에 다른 질문이 남아 있으면 {{ui:graph.block.nextRequest}}을 눌러 확인하세요. 연결이 끊기면 해당 컴퓨터는 {{ui:myWork.checking}}으로 표시하고 새 목록을 받을 때까지 그 요청을 세지 않습니다.

- 권한 요청: {{ui:permission.allow}} 또는 {{ui:permission.deny}}를 누릅니다.
- Antigravity의 권한 카드: 거절된 작업마다 종류와 명령·주소·경로가 보이고, {{ui:permission.allowOnce}} · {{ui:antigravity.permission.allowAlways}} · {{ui:antigravity.permission.deny}} 중에서 고릅니다. 허용하면 같은 대화가 이어집니다([Antigravity의 권한 카드](approvals.md#antigravity-permission)). 규칙으로 허용할 수 없는 작업만 있으면 {{ui:antigravity.permission.deny}}만 보이고 권한 모드를 바꾸라는 안내가 나옵니다. 명령을 잇거나 파이프·리디렉션을 쓰거나 데이터를 지울 수 있는 명령이 있으면 {{ui:antigravity.permission.allowAlways}}이 보이지 않습니다. 호스트가 답을 받아들이지 못하면 이유와 함께 카드가 남습니다. 이 카드를 모르는 예전 휴대폰 앱에서는 보통 권한 카드로 보입니다.
- 질문: 답을 고르고 {{ui:phone.questionnaire.submit}}를 누릅니다.
- 계획 카드: Mac과 같은 단추({{ui:plan.card.approveAuto}}, {{ui:plan.card.revise}} 등)로 답합니다.

## 알림 {#notifications}
연결된 컴퓨터(Mac 또는 Windows)에서 작업이 끝나거나 실패했을 때, 그리고 권한 요청·질문·계획 승인·로그인 만료로 사람이 필요할 때 휴대폰에 알림이 옵니다. 지금은 Android 앱만 받습니다.
- 처음 앱을 열 때 알림을 허용할지 한 번 묻습니다(Android 13 이상). 종류별로 끄려면 {{ui:phone.tabs.hosts}} 탭의 {{ui:phone.settings.title}}에서 {{ui:phone.settings.notifications}} 스위치를 바꿉니다. 시스템 설정에서 이 앱의 알림이 꺼져 있으면 {{ui:phone.settings.title}} 화면이 그렇다고 알려 줍니다.
- 권한 요청 알림에서 바로 {{ui:permission.allow}} 또는 {{ui:permission.deny}}를 누를 수 있습니다. Antigravity 카드는 {{ui:permission.allowOnce}}·{{ui:antigravity.permission.allowAlways}}·{{ui:antigravity.permission.deny}}입니다. 명령이 이어 붙거나 지울 수 있는 것처럼 이번만 허용할 수 있는 카드에는 {{ui:antigravity.permission.allowAlways}} 버튼이 없습니다. 선택지 하나를 고르는 질문은 알림의 선택지 버튼으로 바로 답하고, 선택지가 두 개 이하면 {{ui:phone.push.action.answerText}}로 글을 보낼 수도 있습니다. 선택지가 네 개 이상이면 앞의 두 개만 버튼으로 나옵니다. 질문이 여러 개이거나 여러 답을 고르는 질문, 계획 알림은 눌러서 앱에서 답합니다. 규칙으로 허용할 수 있는 작업이 하나도 없는 Antigravity 카드도 버튼 없이 오니, 눌러서 앱에서 답하세요.
- 버튼은 휴대폰 잠금을 푼 뒤에만 동작합니다. 잠겨 있을 때 누르면 알림이 "{{ui:phone.push.outcome.locked}}"로 바뀌고 버튼은 남습니다. 컴퓨터에서 먼저 답했다면 "{{ui:phone.push.outcome.already}}"로, 답을 보내지 못했다면 "{{ui:phone.push.outcome.failed}}"로 바뀝니다. 마지막 경우는 알림을 눌러 앱에서 답하세요.
- 휴대폰 알림이 온 권한 요청·질문·계획에 컴퓨터나 웹, 앱에서 답하면 휴대폰에서도 그 알림이 사라집니다. 루프의 개선 방향 질문, 봇이 남긴 질문, 봇 실행 승인도 같습니다. 휴대폰이 꺼져 있거나 인터넷에 연결되지 않았다면 다시 연결된 뒤에 사라집니다. 한 시간 넘게 꺼져 있었다면 앱을 열어 그 컴퓨터와 연결됐을 때 사라집니다. iPhone에서는 앱을 열 때까지 남아 있을 수 있습니다.
- {{ui:phone.settings.liveProgress}}를 켜 두면 실행 중인 작업이 알림창에 진행 카드로 보입니다. 동그라미 안의 숫자(예: 3/7)는 몇 번째 단계인지, 큰 글씨는 지금 하는 단계, 작은 글씨는 작업 이름입니다. 아래 막대는 단계 수만큼 나뉘어 끝난 단계와 남은 단계를 보여 줍니다. 카드를 펼치면 바로 앞에 끝난 단계, 지금 단계, 다음 두 단계가 목록으로 보이고, 나머지는 "+2단계 더"처럼 셉니다. 작업이 여럿이면 컴퓨터마다 한 묶음으로 모이고, 묶음을 접으면 작업마다 "작업 이름 · 3/7 · 단계"가 한 줄씩 보입니다(확인을 기다리는 작업이 맨 위). Android 16 이상에서는 작업 하나만 상태 표시줄에 3/7처럼 보입니다. 확인을 기다리는 작업이 있으면 그 작업이, 없으면 먼저 올라 있던 작업이 그 자리를 차지하고, 그 카드는 목록 없이 단계 이름과 막대만 보여 줍니다.
- 알림 모양은 {{ui:phone.settings.title}} → {{ui:phone.settings.liveLayout}}에서 고릅니다. 기본인 {{ui:phone.settings.liveLayoutCards}}은 작업마다 카드가 하나이고, 같은 카드가 진행 상황에서 질문, 결과로 바뀝니다. {{ui:phone.settings.liveLayoutBoard}}은 작업이 둘 이상일 때 한 장에 모아 답 필요·진행·완료 수와 작업마다 한 줄을 보여 줍니다. 버튼은 가장 오래 기다린 작업에 답합니다.
- 진행 카드의 버튼은 앱을 열지 않아도 동작합니다. 실행 중에는 {{ui:phone.push.action.stop}}·{{ui:phone.push.action.open}} 버튼이 있습니다. {{ui:phone.push.action.stop}} 버튼을 누르면 "{{ui:phone.push.action.stopPrompt}}"라고 한 번 더 묻고, 15초 안에 다시 눌러야 멈춥니다. 허용을 기다릴 때는 무엇을 묻는지와 {{ui:permission.allow}}·{{ui:permission.deny}} 버튼이 나오고, 여기서 답해도 허용 요청 알림에 결과가 같이 적힙니다. 끝나면 결과 한 줄과 바뀐 파일, {{ui:phone.push.action.result}} 버튼이, 실패하면 {{ui:phone.push.action.retry}} 버튼이 나옵니다. {{ui:phone.push.action.retry}} 버튼은 그 창에 "{{ui:phone.push.retryPrompt}}"를 보냅니다. 이 버튼들도 잠금을 푼 뒤에만 동작합니다.
- 워크스페이스마다 알림을 끌 수 있습니다. 워크스페이스 이름 옆의 종을 누르면 그 워크스페이스의 알림이 꺼지고, 종에 빗금이 그어집니다. 다시 누르면 켜집니다. 처음에는 모두 켜져 있고, 이 휴대폰에만 적용되므로 같은 컴퓨터에 연결한 다른 휴대폰에는 그대로 옵니다. 앱이 그 워크스페이스를 아직 본 적이 없거나 하루 넘게 호스트의 목록을 받지 못했으면 알림이 올 수 있습니다.
- 알림을 누르면 그 세션이 열립니다. 휴대폰에서 그 세션을 보고 있는 동안에는 그 세션의 알림이 오지 않습니다.
- 트리거의 일이 승인을 기다린다는 알림을 누르면 {{ui:phone.tabs.bots}} 탭의 {{ui:automation.approvals.title}}가 열립니다. 창이 없는 봇 리포트 알림은 {{ui:phone.bots.view.reports}}을 엽니다.
- 알림은 잠금 화면에서 비공개로 표시됩니다. 잠금 화면에서 민감한 내용을 숨기도록 정해 두었다면 제목과 내용이 보이지 않습니다.
- 알림 내용은 컴퓨터가 이 휴대폰만 열 수 있게 암호화합니다. 릴레이와 Google은 읽지 못합니다. 알림은 릴레이를 거치므로 Tailscale로 직접 연결해도 컴퓨터가 인터넷에 닿아야 옵니다.
- 컴퓨터 앱과 휴대폰 앱이 모두 이 기능이 있는 버전이어야 합니다. 이 기능이 없는 컴퓨터 앱에서는 알림이 오지 않습니다. 아주 오래된 휴대폰 앱으로 페어링했다면 다시 페어링하세요.
- 0.4.58에서 기본 릴레이가 새 서버로 바뀌었습니다. 그 전에 연결한 휴대폰에 알림이 오지 않으면 QR 코드로 한 번 다시 연결하세요.
- 컴퓨터에서 휴대폰 연결을 끈 동안에는 컴퓨터가 아무것도 보내지 않고, 다시 켜면 그동안 있었던 일은 알리지 않습니다.
- iPhone 앱(아직 배포 전)에서는 실행 중인 작업이 잠금 화면과 Dynamic Island에 Live Activity 한 장으로 보입니다. 작업이 하나면 지금 단계 이름과 몇 번째 단계인지, 단계 목록(바로 앞에 끝난 단계, 지금 단계, 다음 두 단계), 단계 막대, 걸린 시간이 나옵니다. 작업이 여럿이면 "작업 3개 · 확인 필요 1" 아래에 작업마다 이름, 3/7, 작은 막대가 한 줄씩 세 줄까지 보이고, 나머지는 "+1개 더"처럼 셉니다. 확인을 기다리는 작업은 주황으로 맨 위에 오고, Dynamic Island에도 그 작업이 보입니다. Dynamic Island를 길게 누르면 단계 목록이 나옵니다. 줄이나 열기 단추를 누르면 그 세션이 열립니다. 끝난 작업은 결과 줄로 몇 분 남았다가 사라집니다. Live Activity는 앱이 열려 있을 때 시작됩니다. 시작된 뒤에는 앱을 닫아도 컴퓨터가 릴레이를 거쳐 계속 바꿔 줍니다(릴레이와 Firebase의 APNs 키가 준비되어 있어야 합니다). 이때 오가는 작업 내용은 암호화되어 있어 릴레이, Google, Apple은 읽을 수 없습니다. 한동안 바뀌지 않으면 "갱신 멈춤"으로 보입니다. {{ui:phone.settings.title}}의 {{ui:phone.settings.liveProgress}}로 끌 수 있습니다(iPhone 설정에서 이 앱의 Live Activity를 허용했을 때만 보입니다).
- iPhone에서는 권한 요청 알림을 길게 누르면 {{ui:permission.allow}}·{{ui:permission.deny}} 버튼이 나옵니다. iOS 17 이상에서는 Live Activity의 확인 대기 줄에도 같은 버튼이 있습니다. 어느 쪽이든 누르면 iPhone이 먼저 잠금을 풀게 한 뒤 답을 보내고, 그 자리에 "{{ui:phone.push.outcome.allowed}}"처럼 결과가 적힙니다.

앱이 멈추면 멈춘 곳만 개발자에게 보냅니다. 대화·명령·경로는 보내지 않고, {{ui:phone.settings.title}}에서 {{ui:phone.settings.crashReports}}를 끌 수 있습니다.

## 화면 보기 {#screen}
휴대폰에서 컴퓨터 화면을 보고, 허용하면 조작하는 {{ui:badge.beta}} 기능입니다.

> [!warning]
> 0.4.58부터 화면 보기·조작을 잠시 멈췄습니다(Mac과 Windows 모두). 휴대폰에 화면 보기 단추가 나오지 않고, 컴퓨터의 설정에도 화면 보기 항목이 없습니다. 휴대폰마다 정해 둔 허용 범위와 권한은 그대로 남아 다시 켜지면 돌아옵니다.

## 데스크톱 앱 업데이트 {#desktop-update}

Mac이나 Windows 앱에 새 버전이 있으면, 휴대폰에서 그 컴퓨터의 세션 목록 위에 **{{ui:phone.appUpdate.title}}** 띠가 뜹니다. **{{ui:phone.appUpdate.install}}**를 누르면 컴퓨터가 새 버전을 받아 설치하고 앱을 다시 시작합니다. 컴퓨터 앞에 없어도 됩니다.

- 실행 중인 요청이 있으면 몇 개가 멈추는지 먼저 묻고, 확인해야 진행합니다.
- 다시 시작하는 동안 연결이 잠깐 끊겼다가 저절로 다시 붙습니다.
- 업데이트 파일은 컴퓨터가 공식 주소에서 받고, 서명을 확인한 뒤에만 설치합니다. 휴대폰은 시작하라고 알릴 뿐입니다.
- 이 기능은 0.4.55부터 있는 컴퓨터에서 됩니다.

## 릴레이 주소 바꾸기 {#own-relay}
기본 릴레이(Cloudflare)가 앱에 들어 있어 보통은 바꿀 일이 없습니다. 다른 릴레이를 써야 하면 {{ui:settings.remote.phoneTab}} 탭 맨 아래의 접힌 {{ui:settings.advancedTitle}} 항목을 펼칩니다.
- {{ui:settings.mobileRemote.relayLabel}}: 릴레이 주소(`wss://…`)를 넣고 {{ui:settings.mobileRemote.applyButton}}을 누릅니다. 비워 두면 기본 릴레이를 씁니다.
- {{ui:settings.mobileRemote.legacyAppsToggle}}: 기본으로 꺼져 있습니다. 켜면(경고를 확인한 뒤) 기기 토큰이 없는 아주 오래된 휴대폰 앱이 그 아래 {{ui:settings.mobileRemote.legacyKeyLabel}}만으로 허용 없이 연결됩니다. 이 키를 아는 누구나 이 컴퓨터를 원격으로 조작할 수 있으니 꼭 필요할 때만 켜고 다 쓰면 끄세요. 최신 앱에는 필요 없습니다.
