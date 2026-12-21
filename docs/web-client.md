# Mighty Code 웹 연결과 실행 계약 (앱 0.8.9)

MC-378 · MC-379 · MC-501 · 앱 0.8.9와 함께 출시한다. 공개 서비스 주소는 `https://mightycode.duckdns.org`다. 웹은 기기에 연결하는 클라이언트다. 실행, 검사, 예약 시계, 작업 이력은 선택한 컴퓨터의 앱에 남는다. 탭을 닫거나 연결을 해제해도 호스트가 수락한 작업은 중지되지 않는다.

## 첫 출시 결정

- 전용 `web/` React 빌드에 데스크톱 표시 컴포넌트와 4개 로캘을 쓰고 모바일 m1 자료형과 릴레이 암호화를 재사용한다. 데스크톱 전체는 Tauri 브리지를 요구하고 Expo 전체는 기기 저장소, 파일, 푸시와 폰 전용 동작을 함께 싣는다. 웹에는 아래 표의 화면만 둔다.
- Mac과 Windows 호스트의 웹 계약은 `ready.web=1`, 암호화된 `auth_ok.role=web`, `/m1/info`의 `protocol=1`과 `web=1`로 확인한다. 앱 0.8.6부터 이 표식을 보낸다. 개발 빌드도 같은 기준이다. 숫자 버전만으로 허용하지 않는다. 기능이 없으면 업데이트를 안내하고 꺼진 루프는 앱에서 켜도록 안내한다. 에이전트가 없으면 새 창과 루프 시작을 막는다.
- 검증 대상은 macOS Safari·Chrome과 Windows Edge·Chrome의 배포 시점 최신 안정판이다. 360px부터 한 열로 전환한다. WebCrypto, IndexedDB의 CryptoKey 저장, WebAuthn을 요구한다. 호스트는 두 OS에 같은 Rust 구현을 쓴다. 데스크톱의 원격 실행 기준에 따라 Mac에서는 Claude와 Codex, Windows에서는 Claude를 허용한다. 설치 상태를 확인해 새 창과 루프에서 고를 수 있는 에이전트를 정한다. 전체 권한이 필요한 에이전트의 기존 창과 봇도 제외한다.
- 계정 서버는 `auth/`의 Node TypeScript + SQLite다. 웹과 `/api`를 **하나의 HTTPS 출처**에 둔다. 공개 서비스는 `https://mightycode.duckdns.org`이며 [VM 배포 도구](../auth/deploy/vm)로 nginx 뒤에 둔다. 운영자가 장기 소유한 전용 호스트명을 배포 때 고정한다. 이 호스트명이 구글 로그인의 돌아오는 주소(`/api/google/callback`)이고, 예전 계정의 패스키 RP ID다. 다른 서비스 하위 도메인과 쿠키를 공유하지 않는다. 출시 도메인이 지정되지 않은 빌드에서 알 수 없는 서버에 자동으로 계정을 연결하지 않는다.
- 로그인은 구글 계정이다 (MC-509). 서버가 OAuth 코드 + PKCE(S256)·state·nonce로 구글에 로그인을 맡기고, 코드는 서버에서 바꿔 ID 토큰의 iss·aud·azp·exp·nonce와 확인된 이메일(`email_verified`)을 검사한다. 흐름 쿠키 `__Host-mc-google`(Lax, 10분)이 흐름을 시작한 브라우저에 묶는다. 돌아오는 주소는 `GET /api/google/callback`이고 결과는 `/#signin=ok|pending|closed|blocked|taken|cancelled|failed`로만 알린다. 주소와 기록에 코드·토큰을 남기지 않는다.
- 새 구글 계정은 가입 방식에 따라 정해진다. 기본은 **관리자 허락**(`approval`)이며 허락 전에는 `pending`으로 기다린다. `open`이면 바로 쓰고 `closed`면 새 가입을 받지 않는다. 막힌 계정(`blocked`)은 로그인할 수 없다.
- 관리자는 서버 전용 파일 `data/admins`에 적힌 확인된 구글 이메일이다. 저장소와 문서에는 실제 주소를 적지 않는다. 관리자는 웹의 관리 화면에서 계정 허락·막기·풀기·삭제, 가입 열기·허락제·닫기, 서비스 상태(빌드, 가동 시간, 계정·세션·컴퓨터 수, 마지막 백업, 24시간 로그인·거절 수)를 본다. 관리자 계정끼리는 서로 바꿀 수 없다. 서버 재시작과 배포는 웹에서 하지 않는다.
- 패스키로 새 계정을 만들거나 복구 코드로 되찾는 길은 닫혔다. 예전 패스키 계정은 패스키로 로그인한 뒤 구글을 연결하고, 연결한 다음부터는 구글로만 로그인한다. Secure·HttpOnly·SameSite=Strict 쿠키로 접근 15분, 회전 갱신 30일, 재사용 시 해당 세션 계열 전체를 폐기한다. 기기 인증서는 최대 12시간 유효하다. 컴퓨터는 계정 연결을 마칠 때 폐기된 기기와 세션 목록을 받고 이후 1분마다 다시 확인한다. 브라우저에는 추출 불가 P-256 서명 키를 두고 계정 ID와 기기를 묶는다. 새 키는 **컴퓨터마다 최초 한 번 앱에서 승인**한다. 계정만으로 자동 승인하지 않는다.
- 호스트 설정의 웹은 기본 꺼짐이다. 공개한 로컬 워크스페이스와 독립 봇, 조회·실행·응답을 브라우저별로 저장한다. 기본은 빈 범위와 조회만이다. 새 폴더·봇·예약 정의 편집, 미러, 터미널, 전체 권한 창, 임의 파일·명령, 병합과 앱 설정은 제외한다. 창의 모델·권한 바꾸기는 따로 허락하는 항목이며 기본 꺼짐이고 실행 허락도 있어야 한다. 전체 접근으로는 바꿀 수 없다 (MC-506).
- 웹의 테마는 시스템·라이트·다크 중에서 고른다. 선택은 그 브라우저의 IndexedDB에만 남고 localStorage·sessionStorage는 쓰지 않는다 (MC-506).

## 연결

기본 경로는 앱에서 계정 연결을 시작해 로그인한 브라우저의 「컴퓨터 추가」에서 그 컴퓨터를 추가하고, 컴퓨터에서 이 브라우저를 허용하는 것이다 (MC-510). 서버는 호스트의 serverId·공개키와 지문·이름·OS·마지막 확인만 목록에 담는다. 앱은 계정과 인증서 서명 공개키를 고정한다. 키 교체는 양쪽에서 확인하고 다시 연결한다.

호스트는 계정 서버에 연결할 때 자기 serverId의 소유를 증명한다. 앱은 `POST /api/host/challenge`(본문 `{}`)로 `{nonce, key}`를 받고 `host/begin`에 `nonce`와 `proof`를 함께 보낸다. `proof`는 컴퓨터의 신원 키와 서버가 준 `key`의 X25519 공유 비밀을 HKDF-SHA256으로 유도한 값이며 info는 `mighty-account-host-proof-v1\norigin\nserverId\npublicKey\nbearer hash\nnonce`다. nonce는 2분 동안, 요청한 bearer에게만 유효하다. 계정마다 같은 serverId의 항목을 따로 두고 컴퓨터는 자기가 고정한 계정만 따른다. 증명을 보내지 않는 0.8.6~0.8.8 호스트는 426을 받아 계정에 연결할 수 없고 아래의 일회용 웹 정보로만 연결한다. 호스트는 서버 목록에서 빠진 폐기 세션과 기기를 12시간 동안 계속 거절한다.

웹의 「컴퓨터 추가」 카드는 1 앱에서 시작 → 2 여기서 추가 → 3 컴퓨터에서 허용 단계를 보여 준다 (MC-510). 계정에 컴퓨터가 없을 때와 페이지가 `#add-computer`로 열렸을 때 펼쳐진다.

- **같은 컴퓨터(가까운 컴퓨터)**: 앱이 `host/begin`을 부른 뒤 기본 브라우저로 `{origin}/#add-computer`를 연다. 이 주소에는 코드도 토큰도 없고, 웹은 읽자마자 `history.replaceState`로 지운다. `host/begin`은 요청한 네트워크 클라이언트(속도 제한과 같은 `clientOf`: IPv4 주소, IPv6는 /64의 해시)와 요청마다 새 `ticket`을 기록한다. 카드가 열려 있고 계정이 활성이며 페이지가 보이는 동안 웹은 약 4초마다 `POST /api/link/nearby`(본문 `{}`)를 부른다. 답은 `{now, computers: [{ticket, name, platform, fingerprint, expires}]}`이며 `now`와 `expires`는 Unix 초다. 같은 클라이언트가 시작했고 아직 아무 계정도 가져가지 않았으며 만료되지 않은 요청만, 최신순으로 최대 3개 담는다. serverId·공개키·코드는 담지 않는다. 이 경로는 4초 폴링이라 로그인 묶음(분당 20회)이 아니라 일반 묶음(분당 240회)으로 센다. 사람이 양쪽 그림을 비교하고 「추가」를 누르면 웹은 `POST /api/link/claim` `{ticket, fingerprint}`를 보낸다. 서버는 그 ticket이 **같은 클라이언트**가 시작한 것일 때만 찾고(다르면 404), 지문 불일치·이 계정에 같은 serverId가 다른 키로 있는 경우(MC-469)·이미 처리된 요청은 409로 거절한다. 성공하면 `link/confirm`과 같이 계정을 기록하고 `{serverId, name, platform, publicKey, fingerprint}`를 돌려주며, 웹은 그 키를 고정한다. 두 경로 모두 승인 대기(`pending`) 계정에는 403이다. 같은 네트워크의 다른 사람도 목록을 볼 수 있으므로 그림 비교가 필요하고, 그 뒤에도 앱의 브라우저별 허용이 접근을 지킨다.
- **다른 컴퓨터의 브라우저(코드)**: 0.8.10 앱은 `host/begin`에 `short: true`를 보내 8자 Crockford base32 코드(`0123456789ABCDEFGHJKMNPQRSTVWXYZ`, 임의 40비트를 큰 자리부터 5비트씩)를 받아 `XXXX-XXXX`로 보여 준다. `short`가 없으면 예전처럼 16진수 12자리다. 서버는 두 형식을 모두 받고(`/^(?:[0-9A-F]{12}|[0-9A-HJKMNP-TV-Z]{8})$/`) 대문자·대시 없는 형태의 해시로 찾는다. 웹은 보이는 입력 칸에서 붙여 넣기를 받고 대문자로 바꾸고 대시와 공백을 빼며 O는 0, I와 L은 1로 읽은 뒤 `link/inspect` → 그림 비교 → `link/confirm`으로 잇는다.
- **그림 지문**: 지문(공개키 바이트의 SHA-256, base64url)의 앞 5바이트를 40비트 빅엔디언 값 v로 읽고, 그림 i(0..5)는 `pictures[(v >> (34 - 6i)) & 63]`이다. 64개 그림과 시험 벡터는 [link-pictures.json](../native/contracts/fixtures/link-pictures.json)에 있고 앱(Rust)과 웹(TS)이 같은 벡터로 검사한다. 웹은 그림과 함께 전체 지문 문자열을 작게 보여 준다.
- 추가한 컴퓨터가 프로필 목록에 나타나면 웹은 그 컴퓨터를 바로 열어 앱이 이 브라우저의 허용 창을 띄우게 하고, 허용될 때까지 「컴퓨터에서 허용을 기다립니다」를 보여 준다. 일회용 웹 정보 붙여 넣기는 카드 안의 「다른 방법」 접기로 옮겼다. 로그인하지 않은 화면에서는 따로 보인다.
- **브라우저 허용 (MC-513)**: 앱은 브라우저 허용을 한 번에 하나씩, 먼저 온 순서로 묻는다. 줄에서 기다린 시간도 `auth_pending`의 60초에 들어가며, 차례가 왔을 때 10초 미만이 남았으면 창을 띄우지 않고 `timeout`으로 답한다(다시 시도할 수 있다). 계정 인증서로 오는 브라우저의 허용 창에는 앱이 인증서의 키에서 직접 계산한 기기 ID(키의 SHA-256, base64url)를 위의 그림 지문 규칙으로 그린 6개 그림을 먼저 보여 주고, 브라우저가 스스로 붙인 이름은 「브라우저가 알린 이름」으로 따로 보인다. 웹은 승인 대기 화면에 자기 기기 ID로 같은 그림을 보여 준다. 이름은 다른 브라우저가 베낄 수 있지만 그림은 키를 가진 브라우저만 맞출 수 있다. 같은 키의 다른 탭이 줄에 있다가 먼저 탭이 허용되면 다시 묻지 않고 들어온다. 일회용 웹 정보에는 키가 없어 그림이 없다. 0.8.9 앱은 그림 없이 예전 허용 창을 보이고, 예전 웹에서도 새 앱은 그림을 보인다.
- `linking` 표의 `client`·`ticket` 열은 0.8.10에서 더했다. 예전 데이터베이스는 열 때 `ALTER TABLE`로 두 열과 `linking_ticket` 고유 색인을 더한다. `host/poll`·`host/sync`·`host/unlink`·`link/inspect`·`link/confirm`은 그대로여서 0.8.9 앱은 12자리 코드로 계속 연결한다.

첫 연결과 복구를 위한 별도 경로는 앱이 발급한 일회용 웹 정보(5분)를 직접 붙여 넣는 것이다. 이 경로의 재연결 토큰은 탭 메모리에만 보관하며 최대 12시간이다. 앱의 승인은 60초 안에 받아야 한다. 거절·만료·재사용된 코드와 철회된 토큰은 폐기한다. 요청이나 승인이 시간을 넘긴 것만으로는 폐기하지 않고 다시 시도하면 같은 정보로 연결한다. URL, 브라우저 기록, 로그에 코드나 토큰을 넣지 않는다.

허용된 Cloudflare 릴레이의 `/ws?serverId=…&role=client&connectionId=…&v=1`만 연다. 기본 릴레이는 `wss://mighty-relay.athens96.workers.dev`다. 빌드할 때 `VITE_MIGHTY_RELAY`에 다른 `wss://` 출처(경로·쿼리 없음)를 지정할 수 있으며 형식이 다르면 빌드가 실패한다. 이때 사이트 CSP의 `connect-src`와 호스트가 발급하는 웹 정보의 `relay`도 같은 주소여야 한다. 호스트당 동시 32개, 릴레이 인증 전 4개, 탭당 한 연결과 최대 8개 요청이다. [기존 암호화](relay.md)의 fs=1이 필수다. 정적 호스트 키가 다르면 인증 전에 닫는다. 암호화된 auth에서 `role:web`과 웹 정보 또는 인증서 및 핸드셰이크에 결합한 서명을 보낸다. 다른 역할로 재시도하지 않는다. 인증 서버나 릴레이에 평문 작업을 보내지 않는다.

## m1 허용표

모든 경로 앞에 `/m1/`이 붙는다. 각 행에 표시한 권한과 현재 공개 범위가 모두 필요하다. POST의 입력은 `{actionId, input}`에 넣는다. 봇 변경과 승인에는 별도의 `bot.paneId`도 보낸다. 지금 실행할 때는 `bot.jobKey`까지 보내서 앱에서 이름과 ID가 모두 같은지 확인한다. actionId는 웹에서 사용자 동작마다 발급한 UUID이며 프레임의 id와 구분한다. 응답 예시는 일부 필드다.

| 화면 | 메서드와 경로 | 권한과 입력 | 응답 예시 | 실패 |
|---|---|---|---|---|
| 컴퓨터 | GET info, state | 조회 | `{web:1, capabilities:["bots","loops","loopControl","flow"], agents:["codex"]}`, `{revision:2, workspaces:[], sessions:[]}` | 403 해제, 426 미지원 |
| 새 창 | POST workspaces/{id}/sessions | 실행 · kind=claude, provider | `{sessionId:"s"}` | 400 에이전트, 404 비공개 |
| 대화 | GET sessions/{id}, sessions/{id}/entries?before=…&limit=50 | 조회 · 1~100건 | `{entries:[],hasMore:false}` | 404 사라짐, 413 크기 |
| 흐름 | GET sessions/{id}/mighty | 조회 · info에 `flow`가 있을 때, 에이전트 창만. 데스크톱 다이어그램과 같은 모델(창 필드·graphRuns·MightyPane)을 900,000바이트 안으로 줄여 보냄(오래된 요청부터, `trimmed`에 개수). 초안·로그·작업 폴더는 보내지 않음. 브라우저는 읽기만 하고 크기·접기는 탭 안에만 남김 (MC-503) | `{revision:3, session:{graphRuns:[]}, mighty:{blocks:{},inputs:null,older:[],timeline:null}, trimmed:0}` | 404 비공개·에이전트 아님 |
| 대화 | POST sessions/{id}/submit, stop | 실행 · text 또는 빈 객체 | `{accepted:"queued"}`, `{stopped:true}` | 409 대기열·상태 |
| 창 설정 | POST sessions/{id}/settings | 실행 + 모델·권한 허락(info의 `access.settings`) · model 또는 permissionMode 문자열만. 상세 응답의 `settings`에 현재 값과 고를 수 있는 목록이 있고 fullAccess는 목록에서 빠짐. 앱 창의 보기 방식은 그대로 둠 (MC-506) | `{ok:true}` | 403 허락 없음·fullAccess, 400 옵션 밖 값, 409 실행 중 |
| 봇 | GET bots | 조회 | `{bots:[],reports:[],approvals:[]}` | 404 미지원 |
| 봇 | POST bots/{handle}/run, sleep, wake, enable, disable | 실행 · run은 예약명과 대상 키, enable·disable은 예약 키, 나머지는 빈 객체. 대화는 해당 창 submit | `{ok:true}` | 404 대상, 409 예약 |
| 봇 보고 | GET sessions/{id}/runs/{runId} | 조회 · 공개된 창의 실행 ID만 | `{id,sessionId,input,status,result}` | 404 이력 없음 |
| 봇 승인 | POST bot-approvals/{id}/approve, skip | 응답 · 빈 객체 | `{ok:true}` | 404/409 처리됨 |
| 루프 | GET loops, loops/{id}/rounds | 조회 · loops | `{enabled:true,loops:[]}` | 404 미지원 |
| 루프 | POST loops/draft, start | 실행 · loopControl, workspaceId, goal. 시작에 agent, draftId, 검사 ID 배열 criteria와 limits. 초안은 연결당 하나, 10분 유효하며 한 번만 사용. 앱의 최신 제안과 대조하고 한도를 늘릴 수 없음 | `{id:"l",criteria:[],limits:{}}` | 400 기준·한도, 409 꺼짐 |
| 루프 | POST loops/{id}/note, pause, resume, stop | 실행 · note만 text | `{id:"l",state:"paused"}` | 409 종료, 429 메모 제한 |
| 응답 | POST sessions/{id}/permission, answers, plan | 응답 · requestId, runId, allow 또는 answers 또는 decision과 feedback | `{ok:true}` | 403 앱 전용, 409 처리됨 |
| 접수 | GET requests/{actionId} | 원래 기기·대상·권한 재검사 | `{state:"accepted",status:202,runId:"r"}` | 404 미확인, 409 입력 충돌 |

목록·직접 조회·알림·대상 재검사에 같은 범위를 적용한다. 기기별 해제는 그 연결만, 웹 전체 끄기는 모든 웹 연결과 발급한 등록 정보를 무효화한다. 응답이나 승인에 쓰이는 ID를 이름으로 대체하지 않는다. OS 권한과 로그인은 해당 컴퓨터에서 처리한다.

## 연결 진단

브라우저에서 확인 가능한 코드는 계정(account), 릴레이(relay), 암호화 협상(handshake), 승인(approval), 기능 조회(capabilities), 상태 조회(state), 연결 유지(session) 단계와 정해진 오류 종류뿐이다. 승인 대기가 끝난 것은 `timeout`, 요청 하나가 30초 안에 답을 받지 못한 것은 `slow`다. 둘 다 다시 시도할 수 있다. 연결 정보, 인증서, 쿠키, 기기 ID와 본문은 지원 요청에 포함하지 않는다. 승인 철회 시 이미 대기 중이던 응답까지 전송 직전에 재검사한다. 호스트에서 범위를 줄이면 이전 연결을 끝내고 새 범위로 다시 연결한다.

## 동기화와 복구

클라이언트는 serverId와 연결 세대로 선택·입력·모달·구독을 격리한다. 변경 알림에서 상태와 바뀐 목록, 현재 열린 상세만 읽고 재연결·탭 복귀·리비전 역전 때 기준 상태를 다시 읽는다. 연결이 끊기면 마지막 확인 시각을 보이고 입력 전송을 중단한다. 다른 기기로 자동 전환하거나 오프라인 명령을 쌓지 않는다. 작성 중인 글과 열린 화면은 탭 메모리에 컴퓨터별로 남아 같은 컴퓨터에 다시 연결하면 돌아온다. 계정에서 로그아웃하면 지운다.

호스트는 기기, 동작 ID, 경로·입력 해시와 접수 상태를 실행 전에 기록한다. 같은 입력은 기록으로 답하고 내용이 달라지면 거부한다. 접수와 최종 실행 성공은 구분한다. 응답 유실 시 조회만 한다. 웹은 응답을 잃은 보내기와 새 창 양식을 그 동작 ID의 접수 결과가 나올 때까지 잠근다. 다시 보내면 새 동작 ID가 생겨 중복을 막을 수 없기 때문이다. 접수되면 입력을 비우고, 거부되거나 사용자가 접수 확인을 닫으면 입력을 남긴 채 잠금을 푼다. 처리 중 재시작 등으로 결과를 모르면 앱의 이력을 확인하도록 안내한다. 보관 기간은 30일이다. 브라우저마다 기록은 4096개까지이며, 가득 차면 그 브라우저의 가장 오래된 완료(접수·거부) 기록부터 지우고 새 동작을 받는다 (MC-513). 처리 중이거나 결과를 모르는 기록으로만 가득 찼을 때만 429로 거절한다. 지운 기록의 결정 해시는 앱이 끝날 때까지 메모리에 남는다. 승인에는 원본 실행·요청 ID도 대조하며 이미 처리된 항목은 새로 읽는다.

[공통 예제](../native/contracts/fixtures/web-0.9.json)에 두 컴퓨터의 같은 이름과 ID, 빈 목록, 대기·실패·완료 상태가 있다.
