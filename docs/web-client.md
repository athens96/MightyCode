# Mighty Code 웹 0.9 연결과 실행 계약

MC-378 · MC-379 · 검토 기준 0.8.4 (9dc06521). 웹은 기기에 연결하는 클라이언트다. 실행, 검사, 예약 시계, 작업 이력은 선택한 컴퓨터의 앱에 남는다. 탭을 닫거나 연결을 해제해도 호스트가 수락한 작업은 중지되지 않는다.

## 첫 출시 결정

- 전용 `web/` React 빌드에 데스크톱 표시 컴포넌트와 4개 로캘을 쓰고 모바일 m1 자료형과 릴레이 암호화를 재사용한다. 데스크톱 전체는 Tauri 브리지를 요구하고 Expo 전체는 기기 저장소, 파일, 푸시와 폰 전용 동작을 함께 싣는다. 웹에는 아래 표의 화면만 둔다.
- Mac과 Windows의 0.9 호스트 계약은 `ready.web=1`, 암호화된 `auth_ok.role=web`, `/m1/info`의 `protocol=1`과 `web=1`로 확인한다. 개발 빌드도 같은 기준이다. 숫자 버전만으로 허용하지 않는다. 기능이 없으면 업데이트를 안내하고 꺼진 루프는 앱에서 켜도록 안내한다. 에이전트가 없으면 새 창과 루프 시작을 막는다.
- 검증 대상은 macOS Safari·Chrome과 Windows Edge·Chrome의 배포 시점 최신 안정판이다. 360px부터 한 열로 전환한다. WebCrypto, IndexedDB의 CryptoKey 저장, WebAuthn을 요구한다. 호스트는 두 OS에 같은 Rust 구현을 쓴다. 데스크톱의 원격 실행 기준에 따라 Mac에서는 Claude와 Codex, Windows에서는 Claude를 허용한다. 설치 상태를 확인해 새 창과 루프에서 고를 수 있는 에이전트를 정한다. 전체 권한이 필요한 에이전트의 기존 창과 봇도 제외한다.
- 계정 서버는 `auth/`의 Node TypeScript + SQLite다. OCI에서 웹과 `/api`를 **하나의 HTTPS 출처**에 둔다. 운영자가 장기 소유한 전용 호스트명을 배포 때 고정하고 이 호스트명 자체가 패스키 RP ID다. 다른 서비스 하위 도메인과 쿠키를 공유하지 않는다. 출시 도메인이 지정되지 않은 빌드에서 알 수 없는 서버에 자동으로 계정을 연결하지 않는다.
- 로그인은 패스키와 일회용 복구 코드다. Secure·HttpOnly·SameSite=Strict 쿠키로 접근 15분, 회전 갱신 30일, 재사용 시 해당 세션 계열 전체를 폐기한다. 기기 인증서는 최대 12시간 유효하다. 컴퓨터는 계정 연결을 마칠 때 폐기된 기기와 세션 목록을 받고 이후 1분마다 다시 확인한다. 브라우저에는 추출 불가 P-256 서명 키를 두고 계정 ID와 기기를 묶는다. 새 키는 **컴퓨터마다 최초 한 번 앱에서 승인**한다. 계정만으로 자동 승인하지 않는다.
- 호스트 설정의 웹은 기본 꺼짐이다. 공개한 로컬 워크스페이스와 독립 봇, 조회·실행·응답을 브라우저별로 저장한다. 기본은 빈 범위와 조회만이다. 새 폴더·봇·예약 정의 편집, 미러, 터미널, 전체 권한 창, 임의 파일·명령, 병합과 앱 설정은 제외한다.

## 연결

기본 경로는 앱에서 계정 연결 코드를 받아 로그인한 브라우저에서 승인하고 컴퓨터 목록에서 선택하는 것이다. 서버는 호스트의 serverId·공개키와 지문·이름·OS·마지막 확인만 목록에 담는다. 앱은 계정과 인증서 서명 공개키를 고정한다. 키 교체는 양쪽에서 확인하고 다시 연결한다.

첫 연결과 복구를 위한 별도 경로는 앱이 발급한 일회용 웹 정보(5분)를 직접 붙여 넣는 것이다. 이 경로의 재연결 토큰은 탭 메모리에만 보관하며 최대 12시간이다. 앱의 승인은 60초 안에 받아야 한다. 거절·만료·재사용된 코드는 폐기한다. URL, 브라우저 기록, 로그에 코드나 토큰을 넣지 않는다.

허용된 Cloudflare 릴레이의 `/ws?serverId=…&role=client&connectionId=…&v=1`만 연다. 호스트당 동시 32개, 릴레이 인증 전 4개, 탭당 한 연결과 최대 8개 요청이다. [기존 암호화](relay.md)의 fs=1이 필수다. 정적 호스트 키가 다르면 인증 전에 닫는다. 암호화된 auth에서 `role:web`과 웹 정보 또는 인증서 및 핸드셰이크에 결합한 서명을 보낸다. 다른 역할로 재시도하지 않는다. 인증 서버나 릴레이에 평문 작업을 보내지 않는다.

## m1 허용표

모든 경로 앞에 `/m1/`이 붙는다. 각 행에 표시한 권한과 현재 공개 범위가 모두 필요하다. POST의 입력은 `{actionId, input}`에 넣는다. 봇 변경과 승인에는 별도의 `bot.paneId`도 보낸다. 지금 실행할 때는 `bot.jobKey`까지 보내서 앱에서 이름과 ID가 모두 같은지 확인한다. actionId는 웹에서 사용자 동작마다 발급한 UUID이며 프레임의 id와 구분한다. 응답 예시는 일부 필드다.

| 화면 | 메서드와 경로 | 권한과 입력 | 응답 예시 | 실패 |
|---|---|---|---|---|
| 컴퓨터 | GET info, state | 조회 | `{web:1, capabilities:["bots","loops","loopControl"], agents:["codex"]}`, `{revision:2, workspaces:[], sessions:[]}` | 403 해제, 426 미지원 |
| 새 창 | POST workspaces/{id}/sessions | 실행 · kind=claude, provider | `{sessionId:"s"}` | 400 에이전트, 404 비공개 |
| 대화 | GET sessions/{id}, sessions/{id}/entries?before=…&limit=50 | 조회 · 1~100건 | `{entries:[],hasMore:false}` | 404 사라짐, 413 크기 |
| 대화 | POST sessions/{id}/submit, stop | 실행 · text 또는 빈 객체 | `{accepted:"queued"}`, `{stopped:true}` | 409 대기열·상태 |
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

브라우저에서 확인 가능한 코드는 계정(account), 릴레이(relay), 암호화 협상(handshake), 승인(approval), 기능 조회(capabilities), 상태 조회(state), 연결 유지(session) 단계와 정해진 오류 종류뿐이다. 연결 정보, 인증서, 쿠키, 기기 ID와 본문은 지원 요청에 포함하지 않는다. 승인 철회 시 이미 대기 중이던 응답까지 전송 직전에 재검사한다. 호스트에서 범위를 줄이면 이전 연결을 끝내고 새 범위로 다시 연결한다.

## 동기화와 복구

클라이언트는 serverId와 연결 세대로 선택·입력·모달·구독을 격리한다. 변경 알림에서 상태와 바뀐 목록, 현재 열린 상세만 읽고 재연결·탭 복귀·리비전 역전 때 기준 상태를 다시 읽는다. 연결이 끊기면 마지막 확인 시각을 보이고 입력 전송을 중단한다. 다른 기기로 자동 전환하거나 오프라인 명령을 쌓지 않는다.

호스트는 기기, 동작 ID, 경로·입력 해시와 접수 상태를 실행 전에 기록한다. 같은 입력은 기록으로 답하고 내용이 달라지면 거부한다. 접수와 최종 실행 성공은 구분한다. 응답 유실 시 조회만 한다. 처리 중 재시작 등으로 결과를 모르면 앱의 이력을 확인하도록 안내한다. 보관 기간은 30일이다. 승인에는 원본 실행·요청 ID도 대조하며 이미 처리된 항목은 새로 읽는다.

[공통 예제](../native/contracts/fixtures/web-0.9.json)에 두 컴퓨터의 같은 이름과 ID, 빈 목록, 대기·실패·완료 상태가 있다.
