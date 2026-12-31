---
title: 원격 연결
order: 11
section: remote
---
Mac이나 Windows 컴퓨터 두 대의 Mighty Code를 이으면, 한쪽에서 다른 쪽 컴퓨터의 워크스페이스를 열고 그 컴퓨터에서 Claude·Codex·Antigravity와 명령을 실행할 수 있습니다. 파일과 CLI 로그인은 실행하는 컴퓨터에 그대로 있고, 프로젝트 파일을 복사하거나 동기화하지 않습니다.

잇는 방법은 두 가지입니다.
- {{ui:settings.remote.viaPairing}}: 휴대폰처럼 한 번 페어링하고 Mighty 릴레이를 거쳐 연결합니다. Tailscale이 필요 없습니다. [페어링으로 연결](#pair)을 보세요.
- {{ui:settings.remote.viaTailscale}}: 같은 [Tailscale](https://tailscale.com/kb/1017/install) 네트워크(tailnet) 안에서 주소와 연결 키로 바로 연결합니다. 이 컴퓨터의 창을 그 컴퓨터에서 실행하는 원격 창과 큰 첨부는 Tailscale로만 됩니다.

상대 컴퓨터에 Mighty Code를 설치할 수 없다면 [SSH 머신](#ssh)으로 그 컴퓨터의 폴더에서 작업할 수 있습니다.

모두 {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} 탭에서 합니다. 탭 맨 위에 안내 한 줄이 있고, 그 아래에 {{ui:settings.remote.shareTitle}} | {{ui:settings.remote.connectTitle}} | {{ui:settings.remote.phoneTab}} | {{ui:settings.web.tab}} 탭이 있습니다. 안쪽 탭은 앱이 실행되는 동안만 기억합니다. 휴대폰 연결은 [휴대폰 원격](phone.md)을 보세요.

## 웹에서 내 컴퓨터 사용하기 {#web}

웹 서비스 주소는 [https://mightycode.duckdns.org](https://mightycode.duckdns.org)입니다. 작업을 실행할 Mac이나 Windows PC에 Mighty Code 0.8.9 이상이 필요합니다. 공유한 워크스페이스의 에이전트 창은 에이전트 종류와 권한 모드(전체 권한 포함)에 상관없이 모두 웹에 보이고, 허락한 권한대로 쓸 수 있습니다(0.8.10부터. 0.8.9에서는 Mac에서 Claude와 Codex, Windows에서 Claude만 보이고 전체 권한 창은 숨겨졌습니다). 먼저 컴퓨터에서 사용할 에이전트에 로그인하세요.

1. 앱에서 {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.web.tab}} 탭을 열고 {{ui:settings.web.toggle}} 스위치를 켭니다.
2. {{ui:settings.web.new}} 아래에서 공개할 워크스페이스와 독립 봇을 고릅니다. 처음에는 {{ui:settings.web.read}} 권한만 있습니다. 필요한 경우에만 {{ui:settings.web.execute}} 또는 {{ui:settings.web.respond}} 권한을 추가하세요.
3. {{ui:settings.web.account}} 단추를 누릅니다. 기본 브라우저가 웹 서비스의 「컴퓨터 추가」 화면으로 열립니다. 주소에는 코드가 들어가지 않습니다. 다른 서비스 주소를 쓰려면 단추 아래 {{ui:settings.web.origin}}를 펼쳐 바꿉니다.
4. 웹에서 Google 계정으로 로그인합니다. 처음 가입한 계정은 관리자가 허락한 뒤에 쓸 수 있습니다.
5. 「컴퓨터 추가」에 이 컴퓨터가 보이면 이름이 맞는지 확인하고 추가를 누릅니다. 5분 안에 추가하세요.
6. 웹이 추가한 컴퓨터를 바로 선택합니다. 앱의 허용 창에서 브라우저 이름과 공유 범위를 확인하고, 직접 요청한 연결이면 60초 안에 승인합니다. 컴퓨터에 연결된 휴대폰의 Mighty Code 앱에도 같은 카드가 뜨니 거기서 허용하거나 거절해도 됩니다. 먼저 한 답만 적용됩니다. 일회용 웹 연결 정보로 연결한 브라우저는 컴퓨터에서만 허용할 수 있습니다. 브라우저 이름은 브라우저가 스스로 알린 것이라 다른 브라우저도 똑같이 붙일 수 있습니다. 허용 창은 한 번에 하나씩 뜨고, 새 브라우저마다 한 번씩 승인합니다.

매번 승인하지 않으려면 {{ui:settings.web.new}} 아래의 {{ui:settings.web.auto}} 스위치를 켭니다. 켜 두면 연결한 계정으로 로그인한 새 브라우저와 일회용 정보로 온 브라우저가 묻지 않고 연결되고, 고른 항목과 권한이 바로 적용됩니다. 연결될 때마다 시스템 알림이 뜨고 앱의 알림에도 남습니다. {{ui:settings.web.revoke}} 단추로 해제한 브라우저가 같은 계정으로 다시 오면 스위치가 켜져 있어도 묻습니다. 처음에는 꺼져 있습니다.

다른 컴퓨터의 브라우저에서 연결하거나 「컴퓨터 추가」에 이 컴퓨터가 보이지 않으면, 앱에서 {{ui:settings.web.codeFallback}}을 펼쳐 `XXXX-XXXX` 모양의 코드를 확인합니다. 웹의 「컴퓨터 추가」에서 코드로 연결을 누르고 5분 안에 입력하세요. 웹은 두 컴퓨터가 같은 네트워크에서 접속할 때만 코드 없이 찾아 줍니다.

한 탭에서만 연결하려면 앱의 {{ui:settings.web.otherWays}}을 펼쳐 {{ui:settings.web.copy}} 단추를 누릅니다. 5분 안에 웹의 일회용 연결 입력란에 붙여 넣고 앱에서 승인하세요. 새로고침하거나 탭을 닫으면 일회용 연결 정보가 사라집니다.

### 작업을 이어 가거나 접근을 끊으려면 {#web-reconnect}

- 요청을 보내기 전에 상단의 컴퓨터 이름과 OS를 확인하세요. 선택한 컴퓨터가 작업을 실행합니다. 탭을 닫아도 앱이 접수한 작업은 계속됩니다. 질문이나 승인이 필요하면 응답을 기다립니다.
- 컴퓨터가 잠들거나 앱이 종료되면 새 요청을 보낼 수 없습니다. 컴퓨터를 깨우고 앱을 연 뒤 웹의 「다시 연결」을 누르세요. 60초 안에 허용하지 못했을 때도 「다시 연결」을 누르고 컴퓨터 화면에 뜬 창이나 연결된 휴대폰에서 허용합니다. 전원에 연결된 컴퓨터는 에이전트가 일하는 동안 저절로 잠들지 않습니다. 뚜껑을 닫거나 배터리로 쓰거나 직접 잠재우면 잠듭니다([잠들지 않게 하기](settings.md#keep-awake)).
- 컴퓨터를 고르면 지난번에 받은 내용을 먼저 보이고, 연결되면 새 내용으로 바꿉니다. 그 전까지는 읽을 수만 있습니다. 이 내용은 브라우저에 암호화해 저장하고 로그아웃하면 지우니, 함께 쓰는 컴퓨터에서는 로그아웃하세요.
- 컴퓨터가 요청을 받았는지 확인되지 않으면 웹은 그 창의 보내기를 잠급니다. 위쪽 접수 줄의 「접수 결과 다시 확인」을 누르거나, 실행 이력에서 실행되지 않은 것을 확인했다면 「닫기」로 잠금을 푸세요. 쓰던 글은 남습니다.
- {{ui:web.client.inbox}} 메뉴를 열면 {{ui:myWork.title}}에서 이 브라우저로 답할 요청을 볼 수 있습니다. 창 하나에 질문 2건과 권한 요청 1건이 있으면 메뉴의 숫자는 3입니다. 컴퓨터에서 처리할 일과 봇 실행 승인, 검토할 결과는 따로 표시합니다.
- 창을 열어 읽어도 질문은 그대로 남습니다. 휴대폰이나 컴퓨터에서 답하면 그 요청만 사라집니다. 연결이 끊기면 건수 대신 {{ui:myWork.checking}} 표시가 뜹니다. 웹은 다시 연결한 뒤에 최신 요청을 확인하며, 답을 자동으로 다시 보내지 않습니다.
- 앱에서 브라우저별 공유 범위를 바꾸거나 {{ui:settings.web.revoke}} 단추로 한 기기의 접근을 끊습니다. {{ui:settings.web.toggle}} 스위치를 끄면 모든 웹 기기를 해제합니다. 실행 중인 작업을 멈추려면 앱에서 따로 중지하세요.
- 웹에서 창의 모델과 권한을 바꾸려면 앱에서 그 브라우저의 {{ui:settings.web.execute}}와 {{ui:settings.web.paneSettings}}를 함께 켜세요. 둘 다 기본으로 꺼져 있습니다. 공유한 워크스페이스에서는 봇 이름이 있는 일반 창과 자식 창 모두 바꿀 수 있습니다. 창이 일하는 동안에는 바꿀 수 없고, 바꾼 값은 다음 요청부터 적용됩니다.
- 웹에서는 전체 접근을 선택할 수 없습니다. 독립 봇이나 이미 전체 접근으로 설정된 창의 모델과 권한도 웹에서 바꿀 수 없습니다.
- 컴퓨터에 연결하면 앱과 같은 사이드바가 나옵니다. 사이드바 아래쪽의 테마 단추로 라이트와 다크를 바꾸고, 모니터 단추로 시스템 테마를 다시 따릅니다. 선택은 그 브라우저에만 남습니다. 웹의 언어는 브라우저 언어를 따릅니다(한국어·영어·일본어·중국어, 그 밖의 언어는 영어).
- 계정에서 컴퓨터를 빼려면 앱의 {{ui:settings.web.unlink}} 단추를 누릅니다. 브라우저를 잃어버렸다면 다른 기기로 로그인해 해당 기기를 해제하세요. 컴퓨터가 인증 서버에 닿지 않으면 기존 인증서는 발급 후 최대 12시간 유효합니다. 즉시 차단하려면 컴퓨터에서 웹 연결을 끄세요.

### 계정에 남는 정보 {#web-data}

인증 서버는 계정 식별자, Google 계정의 이메일과 이름, 로그인 상태와 기기 정보를 저장합니다. Google 로그인 전에 만든 계정에는 패스키 공개 정보와 복구 코드의 해시도 남아 있고, 새 계정에는 패스키와 복구 코드가 없습니다. 기기 정보에는 이름, OS, 식별자, 공개키와 마지막 확인 시각이 포함됩니다. 인증 기록은 30일 동안 보관합니다. 작업 본문은 웹과 컴퓨터 사이에서 암호화합니다.

웹에서 계정을 삭제하면 서버의 해당 계정과 기기, 세션과 인증 기록이 삭제됩니다. 백업은 최대 7일 뒤 폐기합니다. 컴퓨터의 작업 이력은 남습니다. 지원을 요청할 때는 웹 빌드, 앱과 브라우저 버전, 연결 단계와 오류 종류만 알려 주세요. 연결 정보, 복구 코드와 대화는 보내지 마세요.

## 준비 {#prepare}
- 두 컴퓨터에 Mighty Code를 설치합니다.
- 일을 맡길 컴퓨터(호스트)에 쓸 CLI를 설치하고 로그인합니다. 원격 실행은 호스트의 CLI와 계정을 씁니다.
- Tailscale로 연결하려면 두 컴퓨터에 Tailscale을 설치하고 같은 tailnet에 로그인합니다. 공유기 포트 포워딩, Tailscale Serve·Funnel은 필요하지 않습니다. tailnet 정책이 두 기기 사이의 연결을 막지 않는지만 확인하세요.

## 이 컴퓨터 공유 {#share}
호스트 컴퓨터에서:
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.remote.shareTitle}} 탭을 엽니다.
2. {{ui:settings.remote.pickWorkspaces}}에서 공유할 로컬 워크스페이스에 체크합니다.
3. 아래 {{ui:settings.remote.methodsTitle}}에서 쓸 방식을 준비합니다(아래 설명).
4. 위쪽 상태 줄 옆의 {{ui:settings.remote.startSharing}} 단추를 누릅니다. 공유하는 동안에는 그 자리에 {{ui:settings.remote.sharedListTitle}} 목록이 보입니다.

{{ui:settings.remote.methodsTitle}}에는 방식마다 한 줄이 있습니다.
- {{ui:settings.remote.viaPairing}}: {{ui:settings.remote.pairAccept}} 스위치와 릴레이 상태가 있고, 스위치를 켜면 {{ui:settings.remote.pairCopyLink}} 단추가 나옵니다. 링크에는 컴퓨터 전용 페어링 코드(휴대폰 QR과 다름)가 들어 있어 비밀로 복사되고, 1분 뒤 클립보드에서 지워집니다. 릴레이를 쓸 수 없는 실행에서는 스위치가 흐리게 보이고 그 이유가 나옵니다. [페어링으로 연결](#pair)을 보세요.
- {{ui:settings.remote.viaTailscale}}: 이 컴퓨터에 Tailscale 주소가 없으면 그렇다는 안내와 {{ui:settings.remote.tailscaleInstall}} 단추가 보이고, 누르면 {{ui:settings.nav.tools}} 탭이 열립니다. 공유하기 전에는 {{ui:settings.remote.portLabel}} 칸이 있습니다. 보통 그대로 둡니다(43137). 공유하는 동안에는 이 컴퓨터의 Tailscale 주소와 {{ui:settings.remote.keyLabel}}가 보입니다. 키는 보기 단추로 확인하고, {{ui:settings.remote.copyButton}} 단추로 복사해 연결할 쪽에 알려 줍니다.

Tailscale이 없어도 {{ui:settings.remote.pairAccept}}가 켜져 있으면 공유를 시작할 수 있습니다. 이때는 페어링한 컴퓨터만 릴레이로 연결합니다.

연결한 컴퓨터의 펫은 여기에 공유한 워크스페이스의 오늘 토큰 수를 모델별로 보여 줍니다. {{ui:settings.glance.computers}}를 켜면 계정 전체의 한도 사용률과 초기화 시각도 공유합니다. 한도에는 비공개 작업의 사용분도 포함될 수 있어 처음에는 꺼져 있습니다. 휴대폰은 {{ui:settings.remote.navTitle}}의 휴대폰 탭에서 {{ui:settings.glance.phones}}로 따로 설정합니다.

공유 중에는 {{ui:settings.remote.allowFullAccess}} 스위치가 보입니다. 꺼져 있으면(기본) 연결한 컴퓨터는 원격 명령 창을 쓸 수 없고, 에이전트를 전체 권한으로 실행할 수 없습니다. 그런 요청은 실행 전에 거절되고 그 창에 이유가 보입니다. 공유를 시작할 때마다 다시 꺼집니다.

이 스위치가 꺼져 있으면 연결한 컴퓨터는 공유하는 컴퓨터가 공유 폴더 안에 가둬 두지 못하는 에이전트 창도 쓸 수 없습니다(권한 모드와 상관없이). Mac에서 공유할 때는 Antigravity·pi·opencode·Hermes가 그렇고(이들에게는 가둬 두는 샌드박스가 없습니다), Windows에서 공유할 때는 Codex까지 Claude가 아닌 모든 에이전트가 그렇습니다(Windows는 Codex를 Mac에서처럼 샌드박스 안에 가두지 못합니다). Mac의 Codex는 자체 샌드박스 안에서 실행되고, Claude 창은 어느 쪽이든 꺼져 있어도 평소처럼 권한을 물어 가며 실행됩니다. 이런 창에는 보내기뿐 아니라 권한 허용, 질문 답, 계획 승인도 스위치가 켜져 있어야 합니다.

Tailscale 공유는 이 컴퓨터의 Tailscale 주소에서만 연결을 받습니다. 앱을 다시 열면 공유는 항상 꺼진 상태로 시작합니다. {{ui:settings.remote.stopSharing}} 단추를 누르면 원격 실행이 멈추고 연결 키는 폐기됩니다. 다시 공유하면 새 키를 알려 줘야 합니다.

> [!warning]
> 연결된 기기는 공유한 워크스페이스에서 작업과 명령을 실행할 수 있습니다. 권한 모드에 따라 호스트 사용자의 권한으로 폴더 밖에도 접근할 수 있습니다. Tailscale 연결 키를 가진 기기는 바로 연결되므로 키는 신뢰하는 기기에만 알려 주세요. 페어링 링크는 한 번만 쓰이고, 호스트에서 {{ui:settings.mobileRemote.approval.allow}}을 눌러야 연결됩니다.

## 다른 컴퓨터 연결 {#connect}
일을 시킬 컴퓨터에서:
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.remote.connectTitle}} 탭을 엽니다. {{ui:workspace.addPane}} 메뉴의 {{ui:remote.menu.connect}} 항목도 같은 곳을 엽니다.
2. 위의 두 갈래 스위치에서 {{ui:settings.remote.pairLinkField}} 또는 Tailscale 주소를 고릅니다.
   - {{ui:settings.remote.pairLinkField}}: 호스트에서 받은 링크를 붙여 넣고, 원하면 {{ui:settings.remote.nameField}}을 정합니다.
   - Tailscale 주소: {{ui:settings.remote.addressField}}(Tailscale IP 또는 MagicDNS 이름)와 {{ui:settings.remote.keyField}}를 넣고, 원하면 이름을 정합니다. 포트를 바꾸지 않았다면 주소만 넣으면 됩니다.
3. {{ui:settings.remote.connectButton}} 단추를 누릅니다.

아래 {{ui:settings.remote.connectionsTitle}} 목록에는 연결마다 한 줄이 있습니다. 줄에는 컴퓨터 이름, 방식 칩(페어링·Tailscale), 상태({{ui:settings.remote.status.connected}}, {{ui:settings.remote.status.disconnected}}, {{ui:settings.remote.status.saved}})와 {{ui:settings.remote.refreshButton}}, {{ui:settings.remote.disconnectButton}} 단추, 지우기 아이콘이 있습니다. 연결한 컴퓨터 아래에는 공유된 워크스페이스가 보입니다. 연결하면 그 컴퓨터의 공유 워크스페이스가 거기 열린 창과 함께 사이드바에 저절로 나타나고, {{ui:remote.mirror.view}} 단추는 그 워크스페이스로 바로 갑니다([그 컴퓨터의 창 그대로](#mirror)). 탭 맨 아래에 접힌 {{ui:settings.remote.scopeTitle}} 항목이 있습니다.

원격 워크스페이스는 사이드바에서 컴퓨터 아이콘과 호스트 이름으로 구분되고, 워크스페이스 머리글과 아래 상태 막대에 연결 상태가 보입니다. 앱을 다시 열면 연결은 저장된 상태로 남아 있다가, 원격 창에서 처음 보내거나 {{ui:settings.remote.refreshButton}} 단추를 누를 때 다시 연결합니다.

{{platform:mac}} 연결 키는 macOS Keychain에만 저장하고 워크스페이스 기록에는 넣지 않습니다. 다시 연결할 때 macOS가 Keychain 접근을 물으면 "항상 허용"을 고르세요. 앱이 같은 서명으로 배포되므로 이 선택은 업데이트 뒤에도 유지됩니다.

{{platform:windows}} Windows에서는 연결 키를 워크스페이스 기록에 넣지 않고, 이 Windows 사용자만 풀 수 있게 암호화해 앱의 데이터 폴더에 저장합니다. Tailscale로 공유하려면 방화벽 규칙이 하나 필요합니다([Windows 방화벽](#firewall)).

## 페어링으로 연결 (Tailscale 없이) {#pair}
두 컴퓨터에 Tailscale이 없어도, 휴대폰처럼 한 번 페어링하면 [휴대폰 원격](phone.md)과 같은 Mighty 릴레이를 거쳐 연결할 수 있습니다. 릴레이는 앱에 들어 있어 따로 준비할 필요가 없습니다. 연결은 종단 간 암호화되어 릴레이는 내용을 볼 수 없고, 연결한 컴퓨터는 [그 컴퓨터의 창 그대로](#mirror)를 씁니다.

호스트 컴퓨터에서:
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.remote.shareTitle}} 탭의 {{ui:settings.remote.methodsTitle}}에서 {{ui:settings.remote.viaPairing}} 줄의 {{ui:settings.remote.pairAccept}}를 켭니다.
2. 워크스페이스를 고르고 {{ui:settings.remote.startSharing}} 단추를 누릅니다. 공유하는 동안 이 컴퓨터가 릴레이에 연결하고, 그 상태가 같은 줄에 보입니다.
3. {{ui:settings.remote.pairCopyLink}} 단추로 링크를 복사해 연결할 컴퓨터에 전합니다. 이 링크는 컴퓨터 전용이고(휴대폰 QR로는 컴퓨터를 연결할 수 없고, 그 반대도 마찬가지입니다) 한 번만 쓸 수 있으며, 이 화면을 닫으면 10분 뒤 만료됩니다. 상대 컴퓨터가 연결하려 하면 이 컴퓨터에 "새 기기 연결 요청" 창과 알림이 뜨니, 맞으면 {{ui:settings.mobileRemote.approval.allow}}을 누릅니다(60초 안에 답이 없으면 거절됩니다).

연결할 컴퓨터에서:
1. {{ui:settings.remote.navTitle}} → {{ui:settings.remote.connectTitle}} 탭의 스위치에서 {{ui:settings.remote.pairLinkField}}를 고르고, 링크를 붙여 넣고, 원하면 이름을 정한 뒤 {{ui:settings.remote.connectButton}} 단추를 누릅니다. 호스트 컴퓨터에서 허용할 때까지 그곳에서 허용해 달라는 안내가 보입니다.
2. 연결되면 그 컴퓨터가 {{ui:settings.remote.connectionsTitle}} 목록에 페어링 칩과 함께, 사이드바에 "원격 · 이름"으로 나타납니다. 연결과 연결 끊기도 Tailscale 연결과 같습니다.

- 링크에는 이 컴퓨터 전용의 짧게 쓰는 페어링 코드가 들어 있습니다. 링크가 남에게 넘어가도 호스트에서 허용하지 않으면 연결되지 않습니다. 처음 연결할 때 호스트가 이 컴퓨터만의 기기 토큰을 주고, 그 뒤에는 그 토큰으로 연결하므로 허용을 다시 묻지 않습니다. 토큰은 연결 키처럼 macOS Keychain(Windows에서는 이 사용자만 풀 수 있게 암호화한 파일)에 두고 워크스페이스 기록에는 넣지 않습니다. 호스트에서 {{ui:settings.remote.pairAccept}}가 꺼져 있거나 공유 중이 아니면 새 컴퓨터는 연결되지 않습니다.
- 페어링한 컴퓨터는 호스트의 {{ui:settings.remote.phoneTab}} 탭 {{ui:settings.mobileRemote.connectedDevicesTitle}} 목록에 컴퓨터 아이콘과 함께 보입니다(휴대폰 연결 스위치가 꺼져 있어도, 앱을 다시 켜도 보입니다). 그 줄의 {{ui:settings.mobileRemote.revokeRowButton}} 단추는 그 컴퓨터만 해제하고, 다른 휴대폰과 컴퓨터는 그대로 연결됩니다. {{ui:settings.mobileRemote.regenerateKeyButton}}를 누르면 휴대폰과 컴퓨터가 모두 해제되고 호스트의 릴레이 ID와 암호 키가 새로 만들어지므로, 다시 쓰려면 새 링크로 연결해야 합니다.
- 공유한 워크스페이스만 보이고, {{ui:settings.remote.allowFullAccess}} 스위치와 가둬 둘 수 없는 에이전트의 규칙도 Tailscale 연결과 똑같이 적용됩니다.
- 휴대폰 설정은 바뀌지 않습니다. {{ui:settings.remote.phoneTab}} 탭에서 휴대폰 연결을 허용하지 않았다면 이 스위치가 켜져 있어도 휴대폰은 연결되지 않습니다.
- 릴레이는 한 번에 1 MB까지 보냅니다. 페어링 연결로 보내는 첨부 파일은 합계 약 750 KB까지이고(파일 내용이 base64로 늘어납니다), 더 크면 보내기 전에 알려 줍니다. 큰 파일은 Tailscale로 연결해 보내세요. 긴 대화는 최근 항목부터 1 MB 안에 드는 만큼 보입니다.
- 페어링 연결에서는 [그 컴퓨터의 창 그대로](#mirror)만 씁니다. 이 컴퓨터의 창을 그 컴퓨터에서 실행하는 원격 창({{ui:settings.remote.openButton}} 단추)은 Tailscale 연결에서만 됩니다.
- 호스트가 공유를 멈추거나 스위치를 끄면 연결한 컴퓨터에 공유를 멈췄다는 말이 보입니다. 호스트가 다시 공유하면 링크를 다시 받을 필요 없이 {{ui:settings.remote.refreshButton}} 단추로 다시 연결합니다.

## Windows 방화벽 {#firewall}
{{platform:windows}} Windows에서는 {{ui:settings.remote.shareTitle}}와 {{ui:settings.remote.phoneTab}} 탭 아래에 {{ui:settings.remote.firewallTitle}} 항목이 있습니다. Tailscale 대역에서 오는 연결에만 앱의 포트를 여는 규칙 하나를 관리하고, 지금 상태가 한 줄로 보입니다.
- {{ui:remote.windows.firewall.add}} 단추로 규칙을 추가합니다. 이때 Windows가 관리자 확인 창을 한 번 띄웁니다.
- 규칙이 이미 있으면 같은 자리에 {{ui:remote.windows.firewall.update}} 단추가 나와 지금 쓰는 포트에 맞춰 고칩니다. 규칙의 포트가 지금 쓰는 포트를 모두 담지 않으면 갱신이 필요하다고 표시합니다.
- {{ui:remote.windows.firewall.remove}} 단추로 규칙을 지웁니다.

이 규칙 하나가 워크스페이스 공유 포트와 휴대폰 [직접 연결](phone.md#direct) 포트를 함께 엽니다. 그래서 두 탭 어느 쪽에서 고쳐도 같은 규칙이 바뀌고, 규칙을 지우면 두 포트가 함께 닫힙니다. 페어링 연결은 릴레이를 거치므로 이 규칙이 필요 없습니다.

## 그 컴퓨터의 창 그대로 {#mirror}
다른 컴퓨터에 연결하면, 그 컴퓨터가 공유한 워크스페이스가 거기 열려 있는 에이전트 창 그대로 사이드바에 나타납니다. 대화, {{ui:graph.view.mighty}} 보기, 진행 상황과 상태가 실시간으로 따라오고, 여기서 보내기·멈추기와 승인·질문·계획 답을 할 수 있습니다. 창은 그 컴퓨터에서 그 컴퓨터의 CLI와 계정으로 실행되고, 보낸 글은 그 창의 다음 요청이 됩니다. 실행 중이면 그 컴퓨터의 대기열에 들어갑니다.

- 사이드바에는 이 컴퓨터의 워크스페이스 아래에 서버마다 "원격 · 서버 이름" 머리글이 생기고, 주소와 연결 상태가 보입니다. 점이 초록이면 연결됨, 주황이면 다시 연결하는 중, 회색이면 끊김입니다. 머리글의 … 메뉴에서 {{ui:remote.mirror.connect}}·{{ui:remote.mirror.disconnect}}를 고릅니다.
- 원격 창 위에는 {{ui:remote.mirror.paneBadge}} 띠가 붙어 어느 컴퓨터에서 실행 중인지와 연결 상태, 그 컴퓨터의 대기열에 있는 요청 수를 보여 줍니다. 아래 상태 막대도 "원격 · 그 컴퓨터에서 실행 중 · 연결됨"처럼 표시합니다.
- 입력창 위의 대기열은 그 컴퓨터 창의 대기열입니다. 그 컴퓨터에서 요청이 들어오거나, 실행이 다음 요청을 가져가거나, 지워지면 여기에도 바로 반영됩니다. ×로 지우거나, {{ui:queue.runNow}}으로 지금 실행하거나, {{ui:queue.edit}}로 글을 고치거나, ↑·↓로 순서를 바꾸면 그 컴퓨터에서 그 컴퓨터의 규칙대로 처리됩니다. 글이 길어 잘려 보이는 요청은 여기서 고칠 수 없습니다. 새 worktree에서 바로 실행하는 요청은 그 창의 에이전트로 실행합니다. 이 기능이 없는 이전 버전 컴퓨터의 대기열은 보이기만 합니다.
- {{ui:workspace.addPane}} 메뉴로 그 컴퓨터에 새 에이전트 창을 열 수 있고, 창을 닫으면 그 컴퓨터의 창도 닫힙니다.
- 연결을 끊으면 창은 마지막 모습으로 남고 보낼 수 없습니다. 연결을 지우면 그 서버의 워크스페이스가 사라집니다. 이 창들은 이 컴퓨터에 저장하지 않으므로, 앱을 다시 열면 연결해야 다시 보입니다.
- 대화는 최근 80개 항목까지 보이고 그림은 보이지 않습니다. 이름 바꾸기와 모델·권한 모드 바꾸기는 그 컴퓨터에서 합니다. 명령 창은 보이지 않고, [원격 창에서 쓸 수 없는 기능](#use)도 마찬가지입니다.
- 전체 권한으로 실행하는 창에 보내기와 "항상 허용"은 그 컴퓨터가 {{ui:settings.remote.allowFullAccess}}을 켰을 때만 됩니다. 그 컴퓨터가 가둬 두지 못하는 에이전트 창에 보내기와 답하기(권한 허용, 질문, 계획)도 이 스위치가 켜져 있어야 합니다. Mac이면 Antigravity·pi·opencode·Hermes, Windows이면 Claude가 아닌 모든 에이전트입니다.
- 그 컴퓨터의 [루프](loops.md#remote)는 이 컴퓨터의 {{ui:loop.ui.tab}} 탭에 컴퓨터마다 묶여 나오고, 여기서 멈추고 이어 가고 메모를 보내고 병합할 수 있습니다. 루프는 그 컴퓨터에서 돕니다. 그 컴퓨터의 봇은 이 컴퓨터의 다른 에이전트가 `@봇이름@컴퓨터이름`으로 부를 수 있습니다. 둘 다 그 컴퓨터가 {{ui:settings.remote.allowFullAccess}}을 켰을 때만 됩니다. [SSH 머신](#ssh)의 Mighty Code 서버는 스위치 없이 됩니다. 연결이 끊겨 답을 받지 못한 전송이나 봇 요청을 같은 내용으로 다시 보내면, 그 컴퓨터는 처음 받은 요청의 답을 돌려주고 다시 실행하지 않습니다(그 컴퓨터도 0.8.8 이상일 때).
- 그 컴퓨터의 Mighty Code가 이 기능을 지원하지 않는 이전 버전이면 창이 보이지 않고 머리글에 이유가 나옵니다. 그때는 {{ui:settings.remote.connectionsTitle}} 목록의 {{ui:settings.remote.openButton}} 단추로 그 워크스페이스를 이 컴퓨터의 원격 창으로 씁니다(Tailscale 연결).

## 원격 창 쓰기 {#use}
- 에이전트 창은 로컬 창처럼 쓰면 됩니다. 모델·권한·사고 강도·Fast 모드는 그대로 호스트로 전해지고, 호스트 CLI가 지원하지 않는 설정은 실행 전에 알려 줍니다.
- 승인·질문·계획 카드는 이 앱에 나타나고, 답하면 호스트의 실행으로 전해집니다. 실행 중에 보낸 요청은 로컬 창처럼 대기열에 들어가 지금 실행이 끝난 뒤 시작합니다.
- {{ui:graph.view.mighty}} 보기({{ui:graph.view.diagram}}·{{ui:graph.view.timeline}})가 로컬 실행과 똑같이 그려집니다.
- {{ui:remote.menu.newCommand}} 창은 명령마다 호스트의 공유 폴더에서 새 셸을 엽니다. 대화형 프로그램과 비밀번호 입력은 지원하지 않습니다.
- 원격 창은 상태 막대와 세션 정보에 실행 컴퓨터의 OS(macOS·Windows)를 보여 줍니다. {{ui:remote.menu.newCommand}} 창은 Mac 호스트에서는 로그인 셸, Windows 호스트에서는 PowerShell로 명령을 실행합니다.
- 파일을 첨부하면 내용 자체가 호스트로 갑니다. 한 번에 8개, 파일당 5 MiB, 합계 8 MiB까지입니다.

원격 워크스페이스에서는 다음을 쓸 수 없습니다. 모두 이 컴퓨터의 디스크나 네트워크를 읽기 때문입니다.
- [마이티 오케스트레이션](delegation.md)(자식 작업 트리)
- 파일 창
- 프로젝트 파일을 읽는 [스타일](styles.md), 상태 줄, 이전 세션 이어가기

pi, opencode, Hermes 창은 아직 원격 워크스페이스에서 열 수 없습니다. 원격 워크스페이스는 [휴대폰 원격](phone.md)에 보이지 않습니다.

## 연결이 끊겼을 때 {#disconnect}
- 네트워크가 끊기면 실행 중인 원격 창은 오류로 끝나고 {{ui:settings.remote.connectionsTitle}} 목록에 이유가 표시됩니다. 호스트는 확인이 끊긴 실행을 약 30초 안에 스스로 멈춥니다.
- {{ui:settings.remote.disconnectButton}} 단추는 그 연결의 실행을 멈추고 연결 정보는 남깁니다. 다시 쓰려면 {{ui:settings.remote.refreshButton}} 단추를 누르거나 원격 창에서 보냅니다. 연결 정보까지 지우려면 그 줄의 지우기 아이콘을 누릅니다.
- Tailscale 호스트가 공유를 다시 시작했다면 새 키가 필요합니다. 같은 주소로 새 키를 넣어 연결하면 저장된 연결의 키가 바뀝니다.
- 호스트 컴퓨터가 잠들거나 Mighty Code가 종료되면 새 작업을 보낼 수 없습니다. 이 컴퓨터에서 맡긴 작업이 도는 동안에는 전원에 연결된 호스트가 저절로 잠들지 않습니다([잠들지 않게 하기](settings.md#keep-awake)).

## SSH 머신 {#ssh}
상대 컴퓨터에 아무것도 설치하지 않고 페어링도 없이, SSH로 그 컴퓨터의 폴더에서 터미널과 에이전트를 실행합니다. 개발 서버나 클라우드 VM, Linux 전용 도구가 있는 머신에 맞습니다.

**준비**
- 이 컴퓨터에 OpenSSH 클라이언트가 있어야 합니다. Mac에는 기본으로 있고, Windows는 "OpenSSH 클라이언트" 기능을 켭니다.
- 로그인은 이 컴퓨터의 OpenSSH가 합니다. `~/.ssh/config`, ssh-agent, 키를 그대로 쓰고, 앱은 비밀번호나 키를 저장하지 않습니다. 비밀번호 없이 `ssh 호스트`로 들어갈 수 있게 해 두세요.
- 처음 접속하는 머신은 터미널에서 `ssh 호스트`로 한 번 접속해 호스트 키를 확인하고 받아 둡니다. 앱은 호스트 키를 대신 받지 않습니다.

**머신 추가**
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} 탭의 {{ui:ssh.settings.sectionTitle}} 상자로 갑니다.
2. {{ui:ssh.settings.fromConfig}} 메뉴에서 `~/.ssh/config`의 Host를 고르거나, `user@host:포트`를 입력하고 {{ui:ssh.settings.addButton}} 단추를 누릅니다. 와일드카드 Host와 `Match` 블록은 목록에 나오지 않습니다.
3. {{ui:ssh.settings.test}} 단추를 누르면 비밀번호를 묻지 않고 접속해 OS, 로그인 셸, tmux 여부를 확인합니다. 연결할 수 없음, 로그인 거부, 모르는 호스트 키를 따로 알려 줍니다.
4. 원격 폴더(`~/src/app`이나 `/srv/app`처럼 `~`나 `/`로 시작)를 입력하고 {{ui:ssh.settings.open}} 단추를 누르면 그 폴더가 워크스페이스로 열리고 터미널 창이 하나 생깁니다.

머신은 사이드바에 "SSH · 이름" 머리글로 보이고, 그 아래에 그 머신의 워크스페이스가 있습니다. 머리글의 … 메뉴에서 {{ui:ssh.menu.test}}를 할 수 있습니다.

**되는 것**
- 터미널 창: 그 머신의 로그인 셸이 그 폴더에서 열립니다.
- 에이전트 창: Claude, Codex, Antigravity, pi는 그 머신에 설치된 CLI가 그 머신의 계정으로 실행합니다. 승인·질문 카드는 이 앱에 나타납니다. CLI가 그 머신에 없으면 실행이 오류로 끝납니다.
- 그 머신의 로그인 셸이 bash·zsh가 아니라 fish·csh·tcsh여도 됩니다.
- 요청 변경 검토와 바뀐 부분별 받기·버리기: 에이전트 창의 요청이 그 머신에서 바꾼 파일을 이 컴퓨터의 창처럼 검토합니다. 요청 전후로 그 머신에서 그 폴더의 스냅숏을 만들어 두므로(git이 있어야 하고, 저장소는 건드리지 않습니다) Claude뿐 아니라 Codex·Antigravity·pi의 요청도 됩니다. 되돌리기는 그 머신의 파일에 한 번에 쓰고, 그사이 바뀐 파일은 덮어쓰지 않습니다. 요청이 만든 파일은 지우지 않고 그 머신의 Mighty Code 보관 폴더로 옮깁니다.
- 첨부: 끌어 놓은 파일은 그 머신의 임시 폴더(나만 읽을 수 있음)에 올라가고, 실행이 끝나면 지워집니다.
- 파일 창: 그 머신의 파일을 열어 고치고 저장할 수 있습니다(파일당 1 MiB까지). 저장은 그 머신에서 한 번에 바뀌고, 인코딩·줄 끝·권한은 그대로 둡니다. 연 뒤에 에이전트나 다른 사람이 그 파일을 바꿨으면 덮어쓰지 않고 알려 주며, 다시 불러오기나 덮어쓰기를 고릅니다.
- 같은 머신의 창들은 Mac에서 SSH 연결 하나를 함께 씁니다. Windows의 OpenSSH는 이를 지원하지 않아 창마다 따로 연결합니다.
- 로컬로 연결: 창의 출력에 `localhost:3000` 같은 개발 서버 주소가 나오면 창 위 SSH 띠에 로컬로 연결 단추가 생깁니다. 누르면 이 컴퓨터의 빈 포트로 이어 주고, 그 주소를 눌러 브라우저에서 엽니다. 창을 닫으면 연결도 끊깁니다.
- [백그라운드 작업](settings.md#general)을 켜 두면 앱을 닫아도 SSH 창의 작업이 이어집니다.
- 창마다 worktree: 에이전트 창이 [자기 worktree](delegation.md#pane-worktree)에서 일할 수 있습니다. worktree와 `mighty/<창 id>` 브랜치는 그 머신의 `~/.mightycode/worktrees/<창 id>`에 생기고, 병합·커밋하고 병합·병합 되돌리기·버리기·닫을 때 남기기·worktree 목록이 이 컴퓨터의 창과 같은 규칙으로 그 머신의 git에서 이루어집니다. 작업이 남았는지는 늘 그 머신에 물어보고, 물어볼 수 없으면(연결이 끊김) 지우지 않고 남깁니다. 복사할 파일, 공유 폴더, 승인한 `.mighty.yaml`의 준비·정리 명령도 그 머신에서 실행되고, 포트 범위는 그 머신에서 쓰지 않는 포트로 정합니다. 막대 메뉴의 localhost 열기는 그 포트를 이 컴퓨터로 이어 준 뒤 엽니다. 변경 보기와 바뀐 부분별 받기·버리기도 그 머신의 파일에 합니다.
- 비교 실행과 대화 갈라내기: SSH 창에서도 [비교 실행](delegation.md#compare)과 [갈라내기](delegation.md#fork)가 됩니다. 자식과 갈라낸 창의 worktree는 그 머신에 생기고, 병합·폐기·커밋 안 된 변경 옮기기도 그 머신에서 같은 규칙으로 합니다.
- 파일 창에서 보기·편집기에서 열기: worktree 막대의 {{ui:ssh.worktree.showFiles}}는 그 worktree를 앱의 파일 창으로 열어 보고 고칠 수 있게 합니다. 편집기에서 열기는 설정의 외부 편집기가 VS Code나 Cursor면 Remote-SSH 주소(`vscode://vscode-remote/ssh-remote+<머신><경로>`)로 그 머신의 폴더를 엽니다(그 편집기에 Remote - SSH 확장이 있어야 합니다). 다른 편집기면 파일 창으로 열고 이유를 알려 줍니다. 파일 창과 결과의 파일 링크에서 편집기로 여는 것도 같습니다.
- 작업 지도: 그 머신의 git 기록(버전 태그, 커밋, `VERSION`, 배포 상태)을 SSH로 읽습니다. 버전 요약은 이 컴퓨터의 Claude가 커밋 제목과 릴리스 노트의 글만 받아 만듭니다.

**연결이 끊기면**
- 터미널 창에 "SSH 연결이 끊겼습니다"와 {{ui:ssh.terminal.reconnect}} 단추가 나옵니다.
- 그 머신에 tmux가 있으면 {{ui:ssh.settings.tmux}} 스위치가 켜지고, 터미널 창은 tmux 세션 안에서 실행됩니다. 연결이 끊겨도 작업은 그 머신에서 계속되고, 다시 연결하면 같은 세션에 이어 붙습니다. 스위치는 머신마다 끌 수 있습니다.
- 에이전트 창의 실행은 그 머신에서 계속됩니다. 이 앱은 2·5·15·30·60·120초 간격(그 뒤로는 120초마다)으로 다시 연결해 끊긴 곳부터 이어 읽고, 기다리던 승인 카드도 그대로 남습니다. 연결이 끊긴 동안 한 답은 다시 연결되면 전해집니다. 30분 안에 돌아오지 않으면 이 앱에서는 오류로 끝나고, 그 머신에서는 끝날 때까지 계속될 수 있습니다.

**아직 안 되는 것**
- 원격 git 변경 보기, 마이티 오케스트레이션(위임 자식), opencode·Hermes 창.
- 이 컴퓨터의 Finder·파일 탐색기에서 보기(폴더가 그 머신에 있습니다). VS Code·Cursor가 아닌 편집기로 열기. 머지 전 점검의 pull request·CI·리뷰 스레드(git 상태는 됩니다).

**Mighty Code 서버 (원격 Mac)**
그 머신이 Mac이면 Mighty Code를 창 없이 실행해 두고, 그 Mac의 워크스페이스와 에이전트 창을 이 컴퓨터에서 [그 컴퓨터의 창 그대로](#mirror) 씁니다. Tailscale이나 페어링 링크 없이 이 머신의 SSH만 씁니다. Linux·Windows 머신에는 설치할 수 없고(Linux용 빌드가 없습니다) 위의 설치 없는 방식으로 씁니다.

1. 머신 아래의 {{ui:ssh.server.title}}에서 {{ui:ssh.server.detect}} 단추를 누르면 macOS 버전, 설치된 앱(`~/Applications`, 없으면 `/Applications`)과 버전, 서버가 실행 중인지 봅니다.
2. {{ui:ssh.server.install}} 단추: 이 앱이 업데이트 정보에서 이 앱과 같은 버전의 Mac 패키지를 내려받아(그 버전이 없으면 최신 버전을 쓰고 확인 창에 알립니다) 업데이트 서명을 확인하고, SSH로 그 Mac의 `~/Applications/MightyCode.app`에 설치한 뒤 창 없이 시작합니다. 그 Mac에서 다시 코드 서명을 확인하고, 관리자 권한(sudo)은 쓰지 않습니다.
3. 설치가 끝나면 바로 연결합니다. 사이드바에 "원격 · 이름"이 생기고 그 Mac의 워크스페이스가 나옵니다. 나중에는 {{ui:ssh.server.connect}} 단추나 사이드바의 연결로 다시 잇습니다.
- 그 Mac의 서버 버전이 이 앱과 다르면 {{ui:ssh.server.update}} 단추가 나옵니다. 실행 중인 서버를 멈추고 새 버전으로 바꾼 뒤 다시 시작합니다.
- 앱은 그 Mac의 화면에 같은 사용자가 로그인해 있어야 시작됩니다. 모니터 없는 Mac이면 그 Mac에서 자동 로그인을 켜 두세요.
- SSH 연결이 끊기면 서버는 그 Mac에서 계속 돌고, 이 앱이 몇 번 다시 연결합니다. SSH는 살아 있는데 그 Mac의 서버만 다시 시작됐을 때도 이 앱이 알아서 다시 페어링해 잇습니다.
- {{ui:ssh.server.remove}} 단추는 서버를 멈추고 `~/Applications/MightyCode.app`을 지웁니다(확인을 먼저 묻습니다). 그 Mac의 Mighty Code 데이터는 남고, `/Applications`의 앱은 건드리지 않습니다.
