# 모바일 리모트 (iOS · Android)

PC에서 실행 중인 Mighty Code에 휴대폰으로 접속해 워크스페이스와 에이전트(실행 창)를 보고, 요청을 보내고, 권한·질문에 답하는 기능이다. 모바일 앱은 `mobile/`의 Expo(React Native) 프로젝트이고, 호스트는 데스크톱 앱 안에 있다. Mac과 휴대폰이 각각 **릴레이 서버**에 바깥으로 접속해 연결되며, 모든 내용은 종단 간 암호화된다(상세: [relay.md](relay.md)). 포트 개방이나 VPN이 필요 없다. 휴대폰과 Mac이 같은 Tailscale 네트워크에 있으면 휴대폰은 릴레이를 거치지 않고 Mac에 **직접** 붙는다(같은 암호화, 아래 "Tailscale 직접 연결"). Mac과 Windows 호스트가 직접 연결을 연다.

## 동작 개요

1. 릴레이 서버를 하나 띄운다(`relay/`, Docker 이미지 제공). 집·회사 어디서든 접속하려면 공개 주소(`wss://…`)가 있어야 하고, 같은 Wi‑Fi에서만 쓸 때는 Mac에서 `npm start`로 띄운 `ws://<Mac IP>:8787`로 충분하다.
2. Mac의 **설정 → 원격 연결 → 휴대폰**에 릴레이 주소(고급)를 넣고 스위치를 켠다. 앱이 릴레이에 접속하면 QR 코드가 나타난다. QR에는 호스트 ID, 호스트 공개키, 릴레이 주소, 페어링 키가 들어 있다. 스위치 상태·릴레이 주소·키는 저장되어 앱을 다시 켜도 유지되며, 릴레이가 끊기면 자동으로 재접속한다.
3. 휴대폰 앱에서 QR을 스캔하거나 페어링 링크를 붙여 넣는다. 앱은 릴레이를 통해 Mac과 X25519 키 교환을 하고, 페어링 키로 인증한 뒤 키를 보안 저장소에 남긴다.
4. 이후 앱은 암호화된 채널로 `/m1/*` 요청을 보내고, Mac은 변화가 있을 때 `notify`를 보내 즉시 갱신하게 한다.
5. 요청 전송은 데스크톱의 입력창과 같은 규칙을 따른다. 실행 중인 창에 보낸 글은 언제나 그 창의 대기열에 들어가 다음 요청이 되고, 진행 중인 턴에 끼어들지 않는다. 중지, 권한 허용·거부, 질문 답변, 새 실행 창 만들기도 가능하다.
6. 앱의 탭은 현황·알림·호스트 세 개다(2026-11-13, 세션 탭을 현황에 합쳤다). 현황은 페어링한 모든 컴퓨터를 한 번에 보인다: 맨 위에 모든 컴퓨터의 실행 중·응답 대기·완료 개수를 더한 타일, 그 아래 컴퓨터마다 이름과 연결 점(누르면 그 호스트 화면), 복구·오류 띠, 워크스페이스와 세션 카드(`app/(tabs)/index.tsx`, `sumStats`). 당겨서 새로고침은 모든 컴퓨터를 다시 읽는다.

## Tailscale 직접 연결

릴레이 대신 휴대폰이 호스트(Mac·Windows PC)에 바로 WebSocket을 여는 길이다. 바뀌는 것은 소켓을 어디에 여는가뿐이고, 그 위의 `hello`/`ready` 핸드셰이크·ChaCha20-Poly1305 프레임·인증(페어링 키·기기 토큰)·m1 터널은 릴레이 경로와 한 글자도 다르지 않다. 와이어와 제한은 [relay.md](relay.md)의 "Tailscale 직접 연결" 절.

- **Mac**: **설정 → 원격 연결 → 휴대폰**의 "Tailscale로 직접 연결" 스위치(기본 켜짐)와 포트(기본 `43139`, 1024–65535). 모바일 리모트가 켜져 있고 이 스위치도 켜져 있을 때만, Mac의 Tailscale 주소에서만 연결을 받는다. Tailscale 인터페이스는 fd7a:115c:a1e0::/48 주소를 가진 `utun`이고(그래야 같은 100.64.0.0/10을 쓰는 WARP 같은 VPN이 빠진다), 그 인터페이스의 두 범위 주소에만 그 인터페이스로 고정해 연다. 0.0.0.0·LAN·공인 주소에는 열지 않고, 상대 주소가 두 범위 밖이면 받지 않는다. 주소는 네트워크가 바뀔 때와 15초마다 다시 읽는다. 스위치 아래 줄은 대기 중인 `주소:포트` 목록, "Tailscale을 찾지 못함", 또는 열지 못한 이유를 보여 준다. 릴레이가 끊겨 있어도 직접 연결이 열려 있으면 QR이 나온다. 연결 수·상대 주소별 한도와 인증 실패 제한은 relay.md에 있다.
- **Windows**: 같은 스위치(기본 켜짐)·포트(기본 `43139`)·상태 줄에 **방화벽 규칙** 줄이 더 있다. Tailscale 어댑터는 fd7a:115c:a1e0::/48 주소를 가진 어댑터이고(이름은 보지 않는다), 그 어댑터의 두 범위 주소에만 주소마다 하나씩 `TcpListener`로 연다. 한도·거절·끝점 알리기는 Mac과 같고, MagicDNS 이름은 싣지 않는다. Windows 방화벽은 줄의 "규칙 추가" 버튼을 누를 때 UAC 확인을 거쳐 규칙 하나(이 앱만, 모든 프로필, TCP, 이 포트, 상대와 닿는 로컬 주소 둘 다 Tailscale 범위)를 더하고(이미 있으면 그 자리에서 고친다), "규칙 지우기" 버튼이나 규칙이 있는 채 원격·직접 연결을 끄는 클릭이 지운다. 규칙의 상태를 읽지 못하면 버튼이 "다시 확인"이 되어 권한을 묻지 않고 다시 읽는다. 자세한 규칙은 [relay.md](relay.md)의 "Windows 리스너".
- **페어링**: QR에 선택 파라미터 `direct=`(쉼표로 구분한 `host:port`, 퍼센트 인코딩)가 붙는다. Tailscale CLI가 있으면 `tailscale status --json`의 MagicDNS 이름(`….ts.net`)도 함께 싣는다. 이 파라미터를 모르는 구버전 앱은 무시하고 릴레이로 붙는다.
- **이미 페어링한 휴대폰**: 호스트는 `"direct"` 기능을 광고하고, `auth_ok`와 `GET /m1/info`에 지금의 끝점 목록 `direct: string[]`을 싣는다(직접 연결이 꺼져 있거나 Tailscale이 없으면 빈 배열). 휴대폰은 `"direct"` 기능을 광고한 호스트의 목록만 받아 저장된 목록을 바꾼다. 그래서 QR 없이도 접속할 때마다 최신 주소를 알고, Mac이 직접 연결을 끄면 시도를 멈춘다.
- **휴대폰**: 접속할 때마다 저장된 끝점 가운데 **주소만** `ws://<끝점>/ws?v=1`(서버 id·연결 id 없음)로 **모두 동시에** 열어 1.8초 안에 먼저 열린 것을 쓰고, 하나도 열리지 않거나 모두 바로 거절되면 그 즉시 릴레이로 간다. MagicDNS 이름은 저장만 하고 열지 않는다(휴대폰에 Tailscale 경로가 없으면 공개 DNS에 묻게 되므로). 열린 직접 소켓이 3초 안에 `auth_ok`까지 가지 못하면 — 다른 기기가 그 주소를 써서 공개키가 다름, 핸드셰이크 지연, Mac이 받지 않음, Mac의 일반 거절(`unauthorized`) — 페어링을 지우지 않고 곧바로 릴레이로 가서, 해제·키 교체 같은 진짜 이유는 릴레이에서 듣는다. 직접 연결이 끊기면 평소의 재접속 간격(1.5초부터 2배씩 최대 30초)을 지키며 같은 순서로 다시 붙는다. 호스트 카드에는 연결된 경로가 "Tailscale 직접" 또는 "릴레이" 배지로 보인다.
- 휴대폰은 Tailscale 범위(100.64.0.0/10, fd7a:115c:a1e0::/48, `*.ts.net`) 밖의 끝점은 QR에서든 호스트에서든 받지 않는다.

### 휴대폰의 평문 `ws://`

직접 연결은 `ws://100.x.y.z:43139/ws?v=1`처럼 TLS 없는 WebSocket이다. 내용은 종단 간 암호화되어 있고 공개키 확인으로 상대가 페어링한 Mac임을 확인하므로 TLS가 더하는 것은 없다. 플랫폼이 이 평문 소켓을 막는지는 이렇게 확인했다. `app.json`은 바꾸지 않았다.

- **Android(릴리스 빌드)**: React Native의 WebSocket은 OkHttp이고, OkHttp는 `ws://`를 평문 HTTP로 보고 `NetworkSecurityPolicy.isCleartextTrafficPermitted(host)`를 따른다. Expo 템플릿의 `main/AndroidManifest.xml`에는 `usesCleartextTraffic`이 없어(디버그 매니페스트에만 `true`) 릴리스에서는 기본값(대상 SDK 28 이상이면 거부)이 되지만, 이 앱은 `expo-build-properties`의 `android.usesCleartextTraffic: true`로 **메인** 매니페스트의 `<application>`에 `android:usesCleartextTraffic="true"`를 쓴다(플러그인 `withAndroidCleartextTraffic`, 로컬 prebuild의 `android/app/src/main/AndroidManifest.xml`에서도 확인). 어떤 플러그인도 `android:networkSecurityConfig`를 넣지 않으므로 이 값이 모든 호스트에 그대로 적용되고, 릴리스 빌드도 100.x 주소로의 `ws://`를 허용한다. 더 좁힐 수는 없다: 네트워크 보안 설정의 `domain-config`는 이름과 단일 IP만 받고 100.64.0.0/10 같은 범위는 받지 않으며, 같은 Wi‑Fi의 `ws://` 릴레이도 이 허용에 기대고 있다. 기기에서 직접 확인한 것은 아니다.
- **iOS**: `NSAllowsLocalNetworking`만 그대로 둔다. React Native의 iOS WebSocket은 SocketRocket(`SRWebSocket`, React-Core의 의존성)이고, SocketRocket은 URLSession이 아니라 CFStream/NSStream 소켓으로 연결한다. ATS는 URLSession과 그 위에 놓인 API에만 걸리므로 이 소켓은 ATS의 대상이 아닐 가능성이 높다. 하지만 기기에서 확인하지 못했으므로 확실하다고 할 수 없다. 앞서 넣었던 `NSExceptionDomains`(100.64.0.0/10, fd7a:115c:a1e0::/48, `ts.net`)는 뺐다: CIDR 키는 URLSession에만 의미가 있어 여기서는 효과가 없고, `ts.net`은 앱 전체의 평문을 넓힌다. 지금 배포하는 휴대폰 앱은 Android뿐이다. iOS 빌드를 내기 전에 기기에서 100.x 주소로 직접 연결되는지 확인해야 한다.

## 프로토콜 m1

요청은 릴레이 암호화 채널 위에서 `{id, method, path, body}` → `{id, status, body}`로 오간다(relay.md). `path`는 아래 라우트와 질의를 그대로 담는다. 성공 응답 본문에는 `"protocol": 1`이 있고, 오류는 `{ "protocol": 1, "error": "..." }`와 상태(400·404·409·413·429·503)다.

| 메서드 | 경로 | 요청 | 응답 |
|---|---|---|---|
| GET | `/m1/info` | | `{ protocol, hostId, hostName, appVersion, platform }` |
| GET | `/m1/state?since=<rev>&wait=<0..10>` | | `MobileState` — `revision`이 `since`보다 커질 때까지 최대 `wait`초 기다렸다가 응답. 시간 안에 변화가 없으면 같은 `revision`으로 현재 상태를 돌려준다 |
| GET | `/m1/sessions/{id}?since=<rev>&wait=<0..10>[&bodySince=<창 revision>]` | | `MobileSessionDetail` — 세션 단위 `revision`으로 같은 방식. `bodySince`는 `"bodyDelta"`가 있는 호스트에만(아래 "기록 증분" 절) |
| POST | `/m1/sessions/{id}/submit` | `{ text }` | 202 `{ protocol, accepted: "started" \| "queued", outcome?, entryId?, runId? }`(`/submit`과 `/guided`에서 `"steered"`는 구버전 호스트만 보낸다. 새 호스트는 바로 실행(`/queue/{itemId}/run-now`, 옛 폰은 `/queue/run-next`, 답은 따로)으로만 실행 중인 턴에 넣는다. 새 필드는 아래 "라우트" 표) · 실행할 수 없으면 409 |
| POST | `/m1/sessions/{id}/stop` | | `{ protocol, stopped }` — 실행 중인 요청이 없어 멈출 것이 없었으면 `stopped: false` |
| POST | `/m1/sessions/{id}/permission` | `{ requestId, runId, allow, always? }` | `{ protocol, ok: true }` — `always`는 Antigravity 권한 카드에만(아래 "Antigravity 권한 카드" 절) |
| POST | `/m1/sessions/{id}/answers` | `{ requestId, runId, answers: { "<질문 문장>": { selectedOptions, customText? } } }` | `{ protocol, ok: true }` |
| POST | `/m1/sessions/{id}/plan` | `{ requestId, runId, decision: "approveAutoEdit" \| "approveConfirmEach" \| "revise" \| "cancel", feedback? }` | `{ protocol, ok: true }` — Claude 계획(ExitPlanMode) 카드의 네 답. `feedback`은 `revise`에만 쓰며 앞뒤 공백을 뺀 뒤 비어 있거나 16 KiB를 넘으면 400(`plan.error.emptyFeedback` / `plan.error.feedbackTooLong` 문구). 모르는 `decision` 400(`plan.error.invalidDecision`), 형식이 틀린 `requestId`·`runId` 400(`plan.error.invalidRequest`), 이미 끝났거나 계획이 아닌 요청 409 |
| POST | `/m1/workspaces/{id}/sessions` | `{ kind: "claude" \| "shell", provider?: "claude" \| "codex" \| "gemini" }` | 201 `{ protocol, sessionId, worktree?, notice? }` — `worktree: true`면 새 창이 자기 worktree에서 일한다, `notice`는 휴대폰이 보일 한 줄(아래 "창마다 worktree") |

```
MobileState {
  protocol: 1, revision: number, hostName: string,
  workspaces: [{ id, name, path }],
  sessions: [MobileSessionSummary]
}
MobileSessionSummary {
  id, workspaceId, title, kind: "claude" | "shell" | "browser" | "agent-terminal" | "agent-browser",
  provider: "claude" | "codex" | "gemini", model,
  status: "idle" | "running" | "completed" | "error" | "stopped",
  revision: number, updatedAt: ISO-8601,
  preview?: { kind, text },            // 마지막 기록 항목 (200자)
  pendingPermissions: number, pendingQuestions: number, queued: number,
  waiting?: { agents: number, commands: number, others: number, total: number },
                                      // MC-374 목록·상세 공통. 백그라운드 작업만 남았을 때 종류별 개수를 싣고 status는 running 유지.
                                      // 승인·질문이 있거나 대기가 끝나면 생략. 구버전 호스트에서 빠져도 실행 중인 창으로 처리.
  resumeId?: string, terminal: boolean, // terminal: 앱 안 로컬 터미널 창이라 모바일에서 명령 불가
  titleMode?: "auto" | "fixed",        // "auto"=요청 따름, "fixed"=직접 지정; 없으면 "auto"로 처리
  resolvedModel?: string,              // model이 지금 가리키는 전체 id(opus → claude-opus-5-5); 모르면 없음
  canSteer?: boolean,                  // 0.4.35부터 언제나 false(구버전 휴대폰용으로 남김). 구버전 호스트에서는 Claude 에이전트 창만 true
  parentSessionId?: string,            // 마이티 오케스트레이션 자식 창의 부모 창 id(Mac 호스트가 싣는다. Windows 호스트는 아직 싣지 않는다); 자식이 아니면 없음
  childState?: string,                 // 그 자식의 상태(Mac 사이드바 자식 행과 같은 ChildState 값); parentSessionId와 함께만
  worktree?: MobilePaneWorktree,       // 창이 자기 git worktree에서 일함(Swift Mac 0.4.61+, Rust 호스트 Mac·Windows 0.6.0+, 아래 "창마다 worktree"); 다른 창과 구버전 호스트는 없음
  attention?: { kind, text, at },      // MC-26: 데스크톱이 표시한 창의 최근 알림(아래 "창 표시")
  forkedFrom?: { paneId, requestId?, title? },   // MC-28: 갈라낸 창의 원본
  compareRuns?: [MobileCompareRun],    // MC-29: 이 창이 시작한 비교 실행(아래 "비교 실행")
  compareId?: string,                  // MC-29: 이 창이 자식으로 속한 비교 실행
  sandboxed?: true                     // MC-34: 이 창의 에이전트가 OS 샌드박스에서 실행됨
}
```

`canSteer`(선택)는 예전에 호스트가 그 창에서 조정(실행 중인 턴에 글을 합류시키기)을 할 수 있는지를 창마다 알려 주던 필드다. 0.4.35부터 데스크톱 입력창이 사람이 보낸 글을 실행 중인 턴에 넣지 않으므로(바쁜 창의 Enter는 언제나 대기열, ⌘Enter·Ctrl+Enter는 새 worktree 자식 아니면 대기열), 호스트는 모든 창에 `canSteer: false`를 싣는다. 필드는 구버전 휴대폰이 "바로 전달" 버튼을 숨기도록 남겨 둔다. 지금 휴대폰은 이 필드를 읽지 않고, 바쁜 창에는 "대기열에 추가"만 보이며 언제나 `mode: "queue"`를 보낸다. 구버전 호스트(0.4.34 이하)는 Claude 에이전트 창(`kind: "claude"`, `provider: "claude"`)에만 `true`를 싣고 `mode: "steer"`를 받으면 조정해 `steered`로 답했다. 휴대폰은 그때를 위해 `steered` 라벨을 계속 그린다.

### 창마다 worktree (Swift Mac 0.4.61+, Rust 호스트 0.6.0+)

자기 git worktree에서 일하는 워크스페이스 창(`PaneWorktree`, docs/devtool-features.md §12)은 요약에 `worktree`를 싣는다(Swift Mac `MobileRemoteSupport.paneWorktree`, Rust 호스트 `pane_worktree::phone_bar`):

```
MobilePaneWorktree {
  branch: string,      // mighty/<창 id>, 200자까지
  base: string,        // 병합해 들어갈 브랜치, 200자까지
  port: number,        // 창의 실행이 받는 PORT
  ahead?: number,      // base에 없는 커밋 수 ┐ Mac이 git으로 읽은 뒤에만(실행이 끝날 때, Mac 막대가 보이면 20초마다,
  behind?: number,     // base가 앞서간 커밋 수 │ 휴대폰의 refresh 때). 0…99,999
  changed?: number,    // 커밋 안 한 변경 파일 수(새 파일 포함) ┘
  setup?: "running" | "done" | "failed",   // 워크스페이스 준비 명령; 없으면 없음
  canUndo?: true,      // 마지막 병합을 되돌릴 기록이 있음(Mac이 조건을 다시 확인한다)
  conflict?: true,     // 마지막 병합이 충돌로 거절됨: resolveConflict를 보일 때
  busy?: true,         // 병합·되돌리기·버리기가 진행 중
  children?: number,   // 그 창 브랜치에서 갈라진 열린 자식 수: 0보다 크면 Mac이 버리기를 거절한다
  portBase?: number,   // MC-25(Rust 호스트): worktree의 포트 블록 첫 포트(MIGHTY_PORT)와 ┐ 둘 다 있거나 둘 다 없다
  portCount?: number,  //                     블록의 포트 수(MIGHTY_PORT_COUNT)          ┘
  actions?: [{ name, url?, privateUrl? }]   // MC-25(Rust 호스트): 그 worktree에서 실행 중인 실행 동작(.mighty.yaml run:)과 출력에서 찾은 개발 서버 주소(http·https만); 없으면 없음. privateUrl은 MC-44(아래 "실행 동작 시작·멈춤")
  runActions?: string[]        // MC-44("runActions"): 승인된 .mighty.yaml의 실행 동작 이름(휴대폰이 시작할 수 있는 것, 20개·80자까지); 승인 전·SSH·원격 워크스페이스에는 없음
}
```

경로(worktree 폴더, 저장소 폴더)와 커밋 id는 싣지 않는다. `worktree`가 바뀌면(개수, busy, conflict, 실행 동작의 시작·주소·끝) 요약이 바뀌어 상태와 세션 리비전이 오른다. Rust 호스트의 개수(`ahead`·`behind`·`changed`)는 데스크톱 막대나 휴대폰의 `refresh`가 마지막으로 읽은 값이고 그 전에는 없다(요약을 만들 때 git을 부르지 않는다).

`POST /m1/sessions/{id}/worktree`는 Mac 막대의 동작을 그대로 한다(`AppStore.mobilePaneWorktree`, 막대와 같은 `runPaneWorktreeMerge`·`runPaneWorktreeUndo`·`runPaneConflictRequest`·`runPaneWorktreeDiscard`): `refresh`는 개수를 다시 읽기만 하고 `{ done: true }`, `merge`·`commitMerge`·`undo`는 결과를 창 기록에 쓰고 같은 글을 `message`로 돌려준다(거절·실패는 `done: false`), `resolveConflict`는 창의 에이전트에게 충돌 해결 요청을 다음 실행으로 보내고 시작되면 `{ done: true }`, 창이 지금 실행을 받을 수 없으면 이유와 함께 `done: false`, `discard`는 휴대폰이 먼저 확인을 받은 뒤 부르며 Mac은 확인 창 없이 자식이 남았으면 거절하고(`message`가 이유) 아니면 실행을 멈추고 worktree와 브랜치를 지운 뒤 창을 닫는다. 목록에 없는 동작은 400, 없는 창은 404, worktree가 없는 창과 같은 창의 다른 동작이 진행 중이면 409, Mac에 막는 창이 떠 있으면 409(`remote.error.closeMacWindow`). 글은 모두 Mac의 언어다.

Rust 호스트(Mac·Windows 0.6.0+)도 같은 라우트를 같은 규칙으로 받는다(`pane_worktree::phone_action`, 데스크톱 막대와 같은 병합·되돌리기·충돌 해결 요청·버리기를 확인 창 없이). 다른 점: 같은 창의 다른 동작이 진행 중이면 409(`phone.worktree.busy`), 데스크톱에 확인 창이 떠 있으면 409(`phone.worktree.dialogOpen`), worktree가 없는 창은 409(`phone.worktree.none`). **병합 전 점검(MC-27)**: `merge`·`commitMerge`에 `confirmed: true`가 없고 데스크톱의 병합 전 점검(`merge_checks::merge_warnings`, 1분 안의 읽기면 그것, 아니면 새로 읽음)에 경고가 남아 있으면 병합하지 않고 `{ done: false, message, confirm: { warnings: [{ code, count }] } }`로 답한다. `code`는 `uncommitted`·`draft`·`conflicts`·`changesRequested`·`checksFailed`·`checksPending`·`threads`·`checklist`(`commitMerge`에는 `uncommitted`가 없다)이고, `message`는 같은 경고를 데스크톱 언어로 적은 글이다(이 필드를 모르는 휴대폰은 그것을 토스트로 보이고 병합은 데스크톱에서 한다). 새 휴대폰은 `git.checks.merge.title` 확인 창에 경고를 휴대폰 언어(`git.checks.warn.*`)로 한 줄씩 보이고, "그래도 병합"을 누르면 같은 동작을 `confirmed: true`로 다시 보낸다. 막지는 않는다(데스크톱의 "한 번 더 묻기"와 같다). Swift Mac 호스트는 `confirmed`를 무시하고 `confirm`을 보내지 않으므로 그 흐름은 예전과 같다.

휴대폰 막대는 `portBase`·`portCount`가 있으면 PORT 옆에 블록(`:41010–41019`)을, `actions`가 있으면 그 아래에 실행 동작 칩(▶ 이름과 주소)을 보인다. 주소는 컴퓨터의 `localhost`라 휴대폰에서 열지 않고, 누르면 복사한다(`phone.worktree.addressCopied`). 호스트가 `"runActions"`를 알리면 실행 동작을 휴대폰에서 시작·멈추고, 사설망 주소가 있는 개발 서버는 연다(아래 "실행 동작 시작·멈춤"). 호스트가 `"mergeChecks"`를 알리면 막대에 **점검** 단추가 생긴다(아래 "병합 전 점검").

휴대폰은 창 목록 행에 브랜치 표시와 `mighty/… → base` 한 줄을 더하고(`SessionRow`, 읽기 이름에 `paneWorktree.marker`), 창 화면 맨 위에 막대를 둔다(`PaneWorktreeBar`): 브랜치 → base, PORT, 개수와 준비 상태, 주 단추(변경이 있으면 커밋하고 병합, 아니면 병합; 충돌로 거절된 뒤에는 충돌 해결 요청이 앞에), ⋯ 메뉴(다른 병합, 되돌릴 수 있을 때 되돌리기, 버리기 — 자식이 있으면 이유와 함께 흐리게). 결과는 Mac이 준 `message`를 토스트로 보이고, 버리기가 되면 창을 떠난다. 창을 열 때와 실행이 끝날 때 `refresh`를 한 번 보낸다. 휴대폰에서 연 새 창은 워크스페이스 설정(`decideWithoutAsking`, 묻기는 폴더)을 따르고, 만들기 응답의 `notice`(worktree에서 열었음과 그 브랜치·PORT, 또는 설정이 고른 worktree를 못 만들어 폴더에서 연 이유)를 토스트로 보인다. 문구는 모두 기존 `paneWorktree.*` 키다. 0.6.0 이전의 Windows·Rust 호스트는 `worktree`를 싣지 않고 이 경로가 없다(`routeNotFound`).

마이티 오케스트레이션 자식 창은 Mac 호스트에서는 Mac의 위임 파일이 자식으로 적어 둔 창만 `parentSessionId`·`childState`를 싣는다(`MobileRemoteSupport.childLink`). `childState`는 사이드바 자식 행이 보이는 그대로다(`creating`·`running`·`waiting`·`reported`·`merged`·`ended`·`interrupted`·`failed`·`closed`·`discarded`, 사람이 답해야 하는 요청을 기다리는 실행 중 자식은 `waiting`). 휴대폰은 같은 워크스페이스 목록에 부모 창이 있고 그 부모가 자식이 아니면 자식 행을 부모 바로 아래 한 단 들여 그리고 오른쪽에 상태 낱말을 보인다(`groupSessionsByWorkspace`·`childStateLabel`). 부모가 닫혔거나 목록에 없으면 보통 창처럼 둔다. 병합·버리기·되돌리기는 휴대폰에 없고 데스크톱 앱의 자식 카드에서만 한다. 지금 이 두 필드는 Mac 호스트만 싣는다: Windows 호스트의 `MobileDesktopRouter`는 아직 `parentSessionId`·`childState`를 보내지 않아서, Windows 호스트의 자식 창은 휴대폰 목록에서 평범한 창으로 보인다. 구버전 휴대폰은 두 필드를 무시하고, 구버전 Mac에서는 필드가 없어 목록이 지금처럼 평평하다.

모델 이름은 양쪽이 같은 규칙으로 버전까지 붙여 보여 준다(`claude-opus-5-5` → `Opus 5.5`, `gpt-5.2-codex` → `GPT-5.2 Codex`, `gemini-3-pro-preview` → `Gemini 3 Pro`). 규칙은 `MightyCore/ModelLabel.swift`와 `mobile/src/lib/model-label.ts`가 함께 지키고, 둘 다 `native/contracts/fixtures/model-labels.json`으로 검사한다. `resolvedModel`(선택)은 별칭(`opus`)에 버전을 붙일 근거다: 설치된 CLI 모델 목록의 `resolvedModel`, 목록에 없으면 같은 계열 별칭에 한해, 그 별칭이 지금처럼 선택돼 있던 동안 그 창이 보고한 모델. Mac(`MobileRemoteSupport.resolvedModel`)과 Windows(`ModelLabel.Resolution`) 호스트가 같은 규칙을 쓰므로 `default`의 Antigravity 창에는 이 필드가 없어 휴대폰은 `Antigravity 설정 따름`만 보이고, 지금 선택이 아닌 모델을 위해 보고된 모델은 보내지 않는다. `default`·`opusplan` 같은 다른 별칭은 제 이름 뒤에 ` · Opus 5.5`처럼 붙인다(휴대폰의 `default` 이름은 `provider.fallback.defaultLabel`, 예: `Claude 설정 따름`). 근거가 없으면 보내지 않고, 휴대폰은 버전 없이 `Opus`로 보여 준다(버전을 지어내지 않는다). 휴대폰은 이 값을 표시에만 쓰고, 설정 변경으로 보내는 값은 언제나 `model`·옵션 `id` 그대로다. 구버전 휴대폰은 이 필드를 무시하고, 구버전 호스트에서는 필드가 없으므로 `model`만으로 라벨을 만든다. 모델 선택지(`options.models[].label`)는 Mac이 같은 규칙으로 만든 라벨이다. `provider: "gemini"`는 전송·저장 id 그대로이고, 이 창에서 Google의 Antigravity CLI(`agy`)를 돌리는 호스트(`/m1/info`의 `platform`·`appVersion`으로 Mac `darwin` 0.4.23 이상, Windows `win32` 0.4.28 이상, 버전을 모르거나 읽을 수 없으면 이쪽으로 본다)면 휴대폰도 이름을 "Antigravity"(베타 배지, Gemini 마크 유지)로, 그보다 오래된 호스트면 "Gemini"로 보인다(`hostRunsAntigravity`). Antigravity를 돌리는 호스트의 창에서 agy 모델 이름은 Mac 모델 목록과 같게 읽는다: `gemini-4-argon-medium` → `Gemini 4 Argon (Medium)`, `claude-opus-5-5-high` → `Claude Opus 5.5 (High)`, `gpt-oss-120b-medium` → `GPT-OSS 120B (Medium)`(`antigravityModelLabel`; 클라이언트마다 따로 검사하고 공유 픽스처에는 없다).

에이전트 창이 소유한 전용 터미널 창(`kind: "agent-terminal"`, id `agent-terminal:<에이전트 창 id>`)도
같은 목록에 실린다. `terminal: true`로 실려서 휴대폰은 목록에만 올리고 명령은 보내지 않는다(내용 렌더링은 범위 밖).
에이전트 창이 닫히면 그 창도 목록에서 사라진다. 0.4의 에이전트 브라우저 창(`kind: "agent-browser"`)은 0.5.1에서
앱 안 브라우저와 함께 없어졌고(에이전트가 여는 링크는 기본 브라우저로 간다), 0.4 상태 파일의 그 창은 읽을 때 버린다.
Mac의 읽기 전용 파일 창(`kind: "files"`, id `files:<워크스페이스 id>`)은 목록에 싣지 않으며, 그 id로 온 요청은
찾을 수 없는 창으로 처리한다([file-pane.md](file-pane.md)).

```
MobileSessionDetail {
  protocol: 1, revision: number, session: MobileSessionSummary,
  entries: [LogEntry],                 // 최근 80개. id는 안정적이며 스트리밍 중 같은 id의 text가 갱신된다
  permissions: [MobilePermission],     // pending 상태만
  queued: [{ id, text, runNow?, runNowReason? }],   // 아래 "대기열 행의 바로 실행"
  usage?: { model?, contextUsedTokens?, contextWindowTokens?, contextPercent?, totalTokens?, costUSD? },
  elapsedSeconds?: number
}
LogEntry { id, kind: "user" | "assistant" | "system" | "output" | "error", text, timestamp, provider?,
           activity?: { id, kind, state, summary, toolName?, output? } }
MobilePermission {
  id, runId, toolName, title, headline?, fields: [{ label, value }], summary, canAllow,
  questionnaire?: { questions: [{ header, question, multiSelect, options: [{ label, description }] }] },
  plan?: string,        // Claude 계획 승인(ExitPlanMode)의 Markdown. 있으면 title은 "계획", fields는 같은 계획 하나({ label: "계획", value: plan } — plan을 모르는 옛 폰용); 답은 POST …/plan
  receivedAt?: string,  // 계획 승인과 Antigravity 카드에만, 호스트가 요청을 받은(턴이 끝난) ISO 8601 시각
  antigravity?: { actions: [MobileAntigravityAction] }   // Antigravity 권한 카드에만(아래 절); 답은 POST …/permission
}
```

페어링 문자열(QR 내용)은 relay.md의 v2 형식이다(선택 파라미터 `direct=` 포함).

제한: 요청 본문 64 KiB, `text` 32 KiB, 요청 경로(질의 포함) 16 KiB, 세션당 대기열 16개, 롱폴 `wait` 최대 10초, 연결당 동시 요청 8개, 호스트당 휴대폰 32대. 경로가 16 KiB를 넘는 요청은 버리지 않고 414 `{ protocol: 1, error, code: "badPath" }`로 답한다(휴대폰이 제한 시간까지 기다리지 않도록). 16 KiB는 파일 라우트의 4,096바이트 경로를 퍼센트 인코딩한 최대 길이(3배)에 라우트를 더하고도 남는다.

### 창 표시 (MC-26, MC-28, MC-34)

요약의 `attention { kind, text, at }`은 창에 새 알림이 있다는 표시다. `kind`는 터미널의 OSC 9·777·99 알림(`notify`), 벨(`bell`), 승인(`approval`), 질문(`question`), 작업 환경 설정 실패(`setupFailed`) 등을 나타내는 열린 문자열이다. `at`은 RFC 3339 시각이다. 휴대폰은 창 제목 옆에 주황색 점을 찍고, 오른쪽에 질문·권한 수나 자식 상태가 없으면 알림 종류(`attention.kind.*`)를 표시한다.

현황 탭의 **내가 할 일**을 누르면 알림 탭이 열리고, 요청 행을 누르면 해당 컴퓨터의 원래 창으로 이동한다. 답할 요청이 없는 창에 알림 표시가 있으면 **새 알림이 있는 창 n개**(`attention.dashboard`)에 따로 센다. 이 줄을 누르면 그중 `at`이 가장 최근인 창을 연다. 두 목록 모두 현재 연결이 확인된 컴퓨터의 창만 세며 에이전트 전용 터미널은 제외한다. 데스크톱에서 창을 보면 알림 표시가 지워지지만, 질문과 권한 요청은 호스트에서 처리될 때까지 **내가 할 일**에 남는다.

`forkedFrom { paneId, requestId?, title? }`가 있는 창(MC-28로 갈라낸 창)은 창 화면 막대 아래에 "갈라낸 곳: {제목}"(`phone.session.forkedFrom`)을 보인다. 원본이 목록에 있으면 그 제목을 쓰고 누르면 원본 창을 열며, 없으면 갈라낼 때의 제목과 "닫힌 창"(`fork.strip.closed`)을 쓴다.

`sandboxed: true`인 창(워크스페이스의 샌드박스가 켜져 있고 이 컴퓨터가 지원하는 Mac)은 같은 자리에 "샌드박스" 배지를, 상세의 `sandboxBlocked`가 있으면 마지막 거절 한 줄(네트워크 `sandbox.network.blocked`, 심사 에이전트의 거부 `sandbox.review.denied`)을 보인다.

### 병합 전 점검 (MC-27, `"mergeChecks"`)

`GET /m1/sessions/{id}/checks`는 데스크톱 Git 작업대 **점검** 탭과 같은 읽기(`merge_checks::phone`)를 돌려준다. 각 부분은 따로 실패한다.

```
MergeChecks {
  protocol: 1,
  git:       { ok: true, value: { head, base?, uncommitted, conflicted, ahead, behind } } | Unknown,
  pr:        { ok: true, value: { hosting, number, url, state: "open"|"merged"|"closed", title, isDraft,
                                  mergeable: "mergeable"|"conflicting"|"unknown", reviewDecision } } | Unknown,
  checks:    { ok: true, value: [{ name, state: "passed"|"failed"|"pending"|"skipped", url }] } | Unknown,
  threads:   { ok: true, value: [{ id, path, line, outdated, author, body, url, replies }] } | Unknown,   // body는 가린 뒤 300자
  checklist: { ok: true, value: { total, remaining: [string] } } | Unknown,
  warnings:  [{ code, count }]
}
Unknown { ok: false, reason: "noRemote"|"cliMissing"|"notLoggedIn"|"noPr"|"failed", cli?, detail? }
```

휴대폰은 호스트가 이 기능을 알릴 때 worktree 막대에 **점검** 단추를 두고, 누르면 시트(`phone.checks.title`)에서 다섯 부분(로컬 변경과 base 기준 ↑↓, PR 상태·초안·충돌·리뷰 결정, CI 검사 수와 실패한 검사 이름, 해결 안 된 리뷰 스레드 수와 앞 다섯 개, 남은 할 일)을 읽기 전용으로 보인다. 시트를 열 때와 "다시 읽기"에만 읽는다. 읽을 수 없는 부분은 "확인할 수 없음 · 이유"다. 스레드를 입력창에 넣는 일은 데스크톱에서 한다.

### 비교 실행 (MC-29, `"compare"`)

요약의 `compareRuns`는 그 창이 시작한 비교 실행이다.

```
MobileCompareRun { id, request /* 400자 */, baseCommit, test?, createdAt?,
                   children: [{ id, provider, model?, failure?, costUsd?, testState? }] }
CompareView      { protocol, gone?: true, id, request, baseCommit, baseShort, baseBranch?, test?, testName?, createdAt?,
                   children: [{ id, agent, agentLabel, model?, phase: "starting"|"running"|"reported"|"ended"|"failed"|"merged"|"discarded",
                                failure?, files?, added?, removed?, elapsed?, running, costUsd?, portBase?, portCount?,
                                test?: { state, exitCode?, output? /* 끝 600자 */ }, canOpen, canDiff, canMerge, canDiscard }] }
```

휴대폰은 부모 창 화면 막대 아래에 최근 비교 실행 세 개를 카드로 보인다("비교 실행 · n개", 요청 첫 줄, 자식 창의 사이드바 상태로 센 실행 중·보고·실패·병합·폐기). 카드를 누르면 비교 결과 패널이 열리고, 호스트가 `"compare"`를 알리면 `GET …/compare/{compareId}`로 자식마다 에이전트·모델, 상태, 바꾼 파일과 줄 수, 걸린 시간, 비용, 테스트 결과를 읽어 보인다. 단추는 **창 보기**(휴대폰 목록에 있는 자식 창을 연다), **병합**(보고를 마친 자식만; 아니면 흐리게, 누르면 `compare.action.mergeHelp`), **폐기**(먼저 묻는다)다.

`POST …/compare/{compareId}`(`compare::phone_action`)는 데스크톱 비교 보기의 동작을 확인 창 없이 한다(휴대폰이 먼저 물었다):

- `merge` + `childId`: 보고를 마친 자식이 아니면 `{ done: false, message }`. `confirmed`가 없고 그 자식 worktree의 병합 전 점검에 경고가 있으면 `{ done: false, message, confirm: { warnings } }`(위 worktree와 같다). 아니면 자식 카드의 병합을 한다(기다려야 하면 카드처럼 대기열에 넣고 그 문구를 `message`로, `done: false`). 병합되면 `{ done: true, message?, rest: [{ id, label }] }` — `rest`는 아직 열린 나머지 자식이다. 휴대폰은 `rest`가 있으면 "나머지 폐기"(`compare.rest.*`) 확인 창을 띄우고, 폐기를 고르면 `discardRest`를 보낸다.
- `discard` + `childId`, `discardRest` + `ids`: 고른 자식을 카드의 폐기처럼 지운다. 그 그룹의 자식이 아니거나 이미 병합·폐기된 id는 뺀다. 자식 안에 다른 worktree가 있거나(`phone.compare.nested`) 그것을 나열할 수 없으면 지우지 않고 그 이유를 `message`로(`done: false`) 돌려준다. 그런 자식은 데스크톱에서 확인을 받고 지운다.
- 카드가 바쁘면 `phone.worktree.busy`, 데스크톱에 확인 창이 떠 있으면 `phone.worktree.dialogOpen`, 상태 쓰기가 허용되지 않은 빌드면 검증 모드 문구로 `done: false`.

`"compare"`가 없는 호스트에서는 패널이 요약만으로 자식을 그리고(git 수치는 "—"), 병합·폐기는 데스크톱에서 하라고 적는다(`phone.compare.desktopOnly`).

### 내가 할 일의 집계와 동기화 (MC-556, MC-559)

목록에서 `pendingQuestions`와 `pendingPermissions`를 더하면 답할 요청 수가 된다. 두 값 중 하나라도 양수인 창을 컴퓨터 ID와 창 ID의 쌍으로 한 번씩 센다. 봇 실행 승인, 백그라운드 작업(`waiting`), 검토할 결과는 별도로 집계한다. 알림을 읽어도 실제 답변이 접수되기 전에는 건수가 줄지 않는다.

호스트는 대기 중인 카드의 식별자와 순서를 내부에서 비교한다. 카드 수가 그대로여도 질문이 바뀌면 상태와 창의 리비전이 함께 올라간다. 목록에 질문 ID를 추가로 싣지 않는다. 상세 응답의 카드와 건수는 대기 목록을 한 번 읽어서 만든다. 저장된 화면에는 답할 건수를 복원하지 않는다.

## m1 확장 (capabilities)

기존 라우트와 필드는 그대로다. 아래는 모두 **추가**이며, 새 필드는 전부 선택(optional)이다. 업데이트하지 않은 휴대폰 앱은 모르는 필드를 무시하고 지금처럼 동작한다. 휴대폰은 `/m1/info`의 `capabilities`에 이름이 있을 때만 해당 기능을 보여 준다(없으면 구버전 호스트).

`MobileInfo.capabilities: string[]` — 허용 값: `"submit-mode"`, `"queue"`, `"pane"`, `"history"`, `"settings"`, `"commands"`, `"mighty"`, `"status"`, `"attachments"`, `"style"`, `"files"`, `"screenShare"`, `"direct"`, `"push"`, `"fileChanges"`, `"workMap"`, `"appUpdate"`, `"pi"`, `"opencode"`, `"hermes"`, `"roles"`, `"savedPrompts"`, `"mergeChecks"`, `"compare"`, `"queueEdit"`(MC-49, 아래 "대기열 행 고치기와 순서"), `"bodyDelta"`(MC-53, 아래 "기록 증분"), `"runActions"`(MC-44, 아래 "실행 동작 시작·멈춤"), `"bots"`(MC-107, 아래 "봇"), `"webApproval"`(MC-393, 아래 "새 브라우저 허용").

`"mergeChecks"`와 `"compare"`는 Rust 호스트(Mac·Windows 0.6.0+)가 `GET /m1/sessions/{id}/checks`와 `GET`·`POST /m1/sessions/{id}/compare/{compareId}`를 안다는 뜻이다(아래 "병합 전 점검", "비교 실행"). 이 이름이 없는 호스트에는 휴대폰이 점검 단추를 보이지 않고, 비교 실행 카드는 요약만으로 그리며 병합·폐기는 데스크톱에서 하라고 적는다.

`"roles"`는 호스트가 세션 상세의 `roles=1`을 알고, 그렇게 물은 휴대폰에게 마이티 페이로드의 역할 보기(블록의 `role`·`card`·`delegate`, 실행의 `returning`·`advisor`, 페이로드의 `fanOut`·`log`)를 보낸다는 뜻이다(Mac·Windows). 이 이름이 없는 호스트에 `roles`를 보내면 400이다. 아래 "역할 보기".

`"pi"`, `"opencode"`, `"hermes"`는 호스트가 그 에이전트를 돌린다는 뜻이다(Mac·Windows, `ProviderOptions.ids`). 휴대폰은 새 창 시트의 에이전트 칩에 Claude·Codex·Antigravity를 늘 내보이고, 이 세 이름은 호스트가 알릴 때만 그 뒤에 데스크톱의 순서로 더한다(`newPaneProviders`). `POST /m1/workspaces/{id}/sessions`의 `provider`가 그 id다. 셋은 그 컴퓨터에서만 도는 에이전트(`ProviderOptions.isLocalOnly`)인데, 호스트는 휴대폰에 자기 작업 공간과 그 창만 알리므로(`RemoteWorkspacePhone`) 휴대폰이 원격 작업 공간에 만들 일이 없다. 이름·브랜드 색·마크·베타 배지는 데스크톱의 `ProviderMark`와 같다(`mobile/src/theme`, `mobile/src/lib/provider-marks.ts`). 권한 모드와 사고 강도의 이름은 호스트가 보내는 `settings.options`의 이름 그대로이고(Hermes는 계획 모드가 없다), 이 에이전트들의 질문도 `MobilePermission.questionnaire`로 같은 질문 카드가 된다. 휴대폰은 모르는 provider 문자열도 이름을 그대로, 마크 없이 중립 색으로 그린다.

`"fileChanges"`는 호스트의 `GET /m1/workspaces/{id}/file`이 `changes=1`(과 `session`·`run`)을 받아 미리보기에 `changes`를 붙인다는 뜻이다(Mac·Windows, 아래 "파일"). 이 이름이 없는 호스트에 `changes=1`을 보내면 400이다.

`"workMap"`은 호스트가 `GET /m1/workspaces/{id}/workmap`과 `POST /m1/workspaces/{id}/workmap/summarize`를 안다는 뜻이다(Mac·Windows). 모델과 규칙은 [work-map.md](work-map.md)의 "휴대폰", 휴대폰 화면은 `app/host/[hostId]/workspace/[workspaceId]/workmap.tsx`다.

`"direct"`는 호스트가 Tailscale 직접 연결을 아는 빌드라는 뜻이다(Mac·Windows). 이 이름이 있으면 `MobileInfo.direct`와 `auth_ok.direct`가 그 순간의 끝점 목록이다(위 "Tailscale 직접 연결").

`"push"`는 호스트가 아래 "푸시 알림"의 세 라우트(`/m1/push/*`)를 알고 휴대폰에 푸시를 보낸다는 뜻이다(Mac·Windows). 이 이름이 없으면 휴대폰은 핸들을 만들지도 주지도 않는다.

`"screenShare"`는 BETA 화면 보기·조작 기능의 문이다. 세션 요청 라우트와 E2EE 시그널링 메시지 규약은 `docs/relay.md`의 "화면 공유 시그널링"에 있다.

**지금은 Mac과 Windows에서 멈춰 있다**(`native/tauri/crates/mighty-remote/src/screen/mod.rs`의 `ENABLED`, 0.4의 Swift·C# `ScreenShareAvailability`와 같은 규칙). 릴레이가 TURN 서버가 없는 Cloudflare Workers로 옮겨 가므로, 이 값이 `false`인 동안 엔진·메뉴 막대 항목을 만들지 않고 화면 기록 권한도 묻지 않는다. 그래서 `"screenShare"`를 알리지 않고 `/m1/screen-share/*`는 503이며, 휴대폰은 이 기능을 내보이지 않는다. 설정의 화면 보기·조작 칸에는 멈췄다는 한 줄만 보인다. 코드는 모두 남아 있고 이 값을 `true`로 되돌리면 돌아온다.

공통 오류: 알 수 없는 실행 창·항목 404, 형식 오류·허용 값 밖의 문자열·필수 필드 누락 400, 지금 상태에서 할 수 없음 409, 크기 초과 413. 허용 값 밖의 값을 조용히 기본값으로 바꾸지 않는다.

### 고정 문자열 값

| 필드 | 허용 값 |
|---|---|
| `status` | `idle` `running` `completed` `error` `stopped` |
| `LogEntry.kind` | `user` `assistant` `system` `output` `error` |
| `activity.state` | `running` `waiting` `completed` `error` `stopped` |
| `permissionMode` | 호스트가 `settings.options.permissionModes`로 알려 주는 id (프로바이더마다 다름) |
| `agentViewMode` | `plain` `mighty` — 호스트는 에이전트 창에 늘 `mighty`를 보내고, 구버전 폰이 `plain`을 요청해도 받아들이되 창은 마이티에 머문다 |
| `mightyStyle` | `cli` `ouroboros` — 둘 고정(v6까지는 `paperthin`도 있었고 v7에서 그 스타일과 함께 뺐다). `ouroboros`가 아닌 스타일(번들 클러드 플랜 포함)에는 언제나 `cli`가 실린다(진짜 값은 `styleId`, 아래 "스타일" 절) |
| 블록 `kind` | `main` `agent` `task` `steer` `compact` `question` |
| 블록 `status` | `running` `waiting` `completed` `error` `stopped` |
| `accepted` | `started` `queued`(`/submit`·`/guided`에서 `steered`는 구버전 호스트만 보낸다. 새 호스트는 바로 실행(`/queue/{itemId}/run-now`, 옛 폰은 `/queue/run-next`)으로만 넣고, 그 답은 그 라우트의 것이다) |
| `mode` | `steer` `queue`(둘 다 받지만 실행 중이면 둘 다 대기열) |
| 명령 `source` | `app` `builtin` `project` `user` `plugin` |
| 명령 `action` | `model` `permission` `clear` `usage` `help` `rename` |

### 라우트

| 메서드 | 경로 | 요청 | 응답 |
|---|---|---|---|
| POST | `/m1/sessions/{id}/submit` | `{ text, mode?, attachments?: [uploadId] }` | 202 `{ protocol, accepted }` — `accepted`는 **실제로 일어난 일**이다. 실행 중이면 `mode`와 상관없이(`"queue"`, `"steer"`, 생략 모두) 대기열에 넣고 `queued`를 돌려준다. `mode: "steer"`도 400이 아니라 대기열이다(구버전 휴대폰 호환). 실행 중인 턴에는 넣지 않는다. 실행 중이 아니면 `mode`와 상관없이 바로 시작하고 `started`를 돌려준다. 대기열이 가득 차면 409. 새 호스트는 `{ protocol, accepted, outcome, entryId?, runId? }`를 돌려준다: `outcome`은 `accepted`와 같은 낱말이고(`accepted`는 옛 휴대폰을 위해 그대로 둔다), 바로 시작한 요청에는 그 요청의 사용자 항목 id `entryId`와 그래프 실행 id `runId`가 붙는다(Mac은 둘이 같은 id이고 Windows는 서로 다른 id다. 그래프가 없는 창이면 `runId`가 없다). 대기열에 들어간 요청은 아직 블록이 없으므로 id가 없고, 위임으로 잡아 둔 항목과 함께 풀려 시작한 요청도 그 사이 다른 실행이 시작됐을 수 있어 id 없이 답한다. 휴대폰은 `entryId`로 먼저 그려 둔 요청 블록을 실제 항목에 맞추고, id가 없는 옛 응답이면 글과 시각으로 맞춘다. 읽는 규칙과 사례는 [interaction.md](interaction.md) "보내기 응답"과 `native/contracts/fixtures/pending.json` `submitResponses`. `guided`의 202도 같은 모양이다 |
| POST | `/m1/sessions/{id}/queue/{itemId}/remove` | | `{ protocol, ok }` · 없는 항목 404 |
| POST | `/m1/sessions/{id}/queue/{itemId}/run-now` | | `{ protocol, ok: true, ran: "worktree" \| "here" }` — 그 행의 바로 실행. 호스트는 누른 순간의 상태로 다시 판단한다. 없는 행 404 `remote.error.queueItemNotFound` · 지금 바로 실행할 수 없는 행(흐린 행이나 단추 없는 행. 폰은 부르지 않으므로 그 사이 상태가 바뀐 때만 온다) 409 `queue.runNowRefused` · 실행할 수 없는 창 409와 그 이유 · 시작 실패 409 `remote.error.startFailed` |
| POST | `/m1/sessions/{id}/queue/{itemId}/edit` | `{ text }` | `{ protocol, ok }` — MC-49 `"queueEdit"`. 그 행의 글을 바꾼다(첨부·모드·자리 유지). 보류된 행 409 `queue.editRefused` · 허용한 카드의 이어가기 행 409 `queue.editRefused` · 글 없음 409 · 없는 행 404 · NUL이나 잘못된 본문 400 |
| POST | `/m1/sessions/{id}/run-actions` | `{ name, action: "start" \| "stop" }` | `{ protocol, done, message }` — MC-44 `"runActions"`. 그 창 worktree의 실행 동작을 시작하거나 멈춘다. 본문은 두 키만(다른 키·빈 이름·81자 이상·제어 문자·모르는 `action`은 400, 호스트에 묻지 않음). 승인되지 않은 설정 403 `phone.runAction.notApproved` · 승인된 설정에 없는 이름 404 `phone.runAction.unknown` · 이미 실행 중 409 · 실행 중이 아닌 것 멈추기 409 · worktree 없는 창, SSH·원격 워크스페이스 409. 아래 "실행 동작 시작·멈춤" |
| GET | `/m1/bots` | | `{ protocol, bots, reports, approvals, unread }` — MC-107 `"bots"`. 아래 "봇". 질의 인자 400 |
| POST | `/m1/bots/{handle}/run` · `/sleep` · `/wake` | `run`만 `{ job? }` | `{ protocol, ok }` — 지금 실행(그 봇의 예약·트리거 이름, 하나뿐이면 생략) · 재우기 · 깨우기. 휴대폰이 보지 않는 봇 404 `remote.error.botNotFound` · 일 없음 409 `remote.error.botNoJob` · 여럿인데 이름 없음 409 `remote.error.botWhichJob` · 다른 본문 키 400 |
| POST | `/m1/bot-reports/{id}/read` · `/rerun` | | `{ protocol, ok }` — 읽음 · 다시 실행. 없는(보지 않는) 리포트 404 `remote.error.reportNotFound` · 실행 기록 없는 리포트의 다시 실행 409 `automation.retry.gone` |
| POST | `/m1/bot-approvals/{id}/approve` · `/skip` | | `{ protocol, ok, note? }` — 승인 대기의 실행 · 건너뛰기(데스크톱의 `automationApprovalDecide`). 없거나 보지 않는 승인 404 `automation.policy.approvalGone` |
| GET | `/m1/web-approvals` | | `{ protocol, computer, approvals }` — `"webApproval"` 기능. 허용을 기다리는 새 브라우저(없으면 빈 배열, 많아야 하나). 아래 "새 브라우저 허용" |
| POST | `/m1/web-approvals/{id}/allow` · `/deny` | `{}` | `{ protocol, ok }` — 허용 · 거절. 본문에 어떤 키든 있으면 400 · 이미 처리됐거나 시간이 지났거나 모르는 id 404 `gone` · 그사이 조건이 바뀌어 허용하지 못함 409(`code`는 거절 이유) |
| POST | `/m1/sessions/{id}/queue/{itemId}/move` | `{ to }` 또는 `{ before }` | `{ protocol, ok }` — MC-49 `"queueEdit"`. `to`는 0(맨 앞, 다음에 실행)부터 1000까지의 자리(끝을 넘으면 끝), `before`는 다른 대기 행 id(그 바로 앞으로). 둘 중 하나만. 보류된 행 409 · 없는 행(또는 `before`) 404 · 그 밖 400 |
| POST | `/m1/sessions/{id}/queue/run-next` | | `{ protocol, ok }` · 실행 중이거나 대기열이 비면 409. 옛 폰용. 새 폰은 부르지 않는다 |
| POST | `/m1/sessions/{id}/rename` | `{ title }` (앞뒤 공백 제거 후 1~80자) 또는 `{ title: "", titleMode: "auto" }` | `{ protocol, ok }` — `titleMode: "auto"`이면 `title`을 무시하고 제목을 자동 모드로 되돌린다; 오래된 폰이 `title`만 보내면 고정 이름으로 처리 |
| POST | `/m1/sessions/{id}/close` | | `{ protocol, ok }` — 실행 중이면 Mac에서 닫을 때와 같이 중지 후 닫는다 |
| GET | `/m1/sessions/{id}/entries?before=<entryId>&limit=<1..100>` | | `{ protocol, entries: [LogEntry], hasMore }` — `before`보다 오래된 항목을 시간순으로. `before`가 호스트 기록에 없으면(밀려남) 가장 오래된 쪽부터가 아니라 **빈 배열과 `hasMore: false`** |
| POST | `/m1/sessions/{id}/settings` | `{ model?, permissionMode?, effort?, agentViewMode?, mightyStyle?, styleId? }` (하나 이상) | `{ protocol, ok }` · 실행 중이면 409 · 옵션에 없는 값 400 · `styleId`가 있으면 `mightyStyle`은 무시한다(아래 "스타일" 절) |
| POST | `/m1/sessions/{id}/setAskTarget` | `{ target: string \| null }` | `{ protocol, ok }` — 이 창의 보낼 대상. 세부 정보의 `askTargets`에 있는 id이거나 Claude를 뜻하는 `null`(`target`을 빼도 Claude)이다. 그 창이 내놓지 않는 id, 문자열도 `null`도 아닌 `target`, 객체가 아닌 본문은 400(`remote.error.badBody`). 알 수 없는 창은 404, Mac은 셸·로컬 터미널 창에도 409. 아래 "보낼 대상" 절 |
| GET | `/m1/sessions/{id}/commands` | | `{ protocol, commands: [MobileCommand] }` |
| POST | `/m1/sessions/{id}/command` | `{ action }` (`clear` `usage` `help`만) | `{ protocol, ok, message? }` — `usage`·`help`는 `message`에 본문 |
| POST | `/m1/sessions/{id}/worktree` | `{ action, confirmed? }` (`refresh` `merge` `commitMerge` `undo` `resolveConflict` `discard`만) | `{ protocol, done, message?, confirm? }` — 창의 `worktree`가 있을 때만. `confirm`은 Rust 호스트가 병합 전 점검 경고를 되묻는 답. 위 "창마다 worktree" |
| GET | `/m1/sessions/{id}/checks` | | `MergeChecks` — `"mergeChecks"` 기능. 그 창 worktree(자기 worktree 창 또는 위임 자식)의 병합 전 점검을 지금 읽는다. worktree가 없는 창 409(`phone.worktree.none`), 질의가 있으면 400. 아래 "병합 전 점검" |
| GET | `/m1/sessions/{id}/compare/{compareId}` | | `CompareView` — `"compare"` 기능. 그 창이 시작한 비교 실행 하나를 지금 읽는다. 이미 없으면 `{ protocol, gone: true }`, id 형식이 아니면 404. 아래 "비교 실행" |
| POST | `/m1/sessions/{id}/compare/{compareId}` | `{ action: "merge" \| "discard" \| "discardRest", childId?, ids?, confirmed? }` | `{ protocol, done, message?, confirm?, rest? }` — `"compare"` 기능. `merge`·`discard`는 `childId`가, `discardRest`는 `ids`(1~16개)가 있어야 한다(없거나 id 형식이 아니면 400). 아래 "비교 실행" |
| POST | `/m1/sessions/{id}/guided` | 새 형식 `{ styleId, actionId, text? }` · 레거시 `{ style: "ouroboros", skill, text? }` | 202 `{ protocol, accepted }` — 호스트가 Mac과 같은 함수로 프롬프트를 만든다(`/ouroboros:seed`, `/re0 docs/spec.md`). 스타일을 모르거나 승인되지 않음 400, 이 창이 그 스타일이 아님 409, 행동(스킬)을 모름 400. 자세한 값은 아래 "스타일" 절 |
| POST | `/m1/sessions/{id}/uploads` | `{ name, size, mimeType? }` | 201 `{ protocol, uploadId, chunkSize }` · 크기·개수 한도 초과 413 · 열어 둔 업로드가 너무 많으면 429(실행 창당 16개, 호스트 전체 64개) |
| POST | `/m1/uploads/{uploadId}/chunks/{index}` | `{ dataBase64 }` | `{ protocol, ok, received }` — 순서대로 0부터. 이 라우트만 본문 한도 300 KiB |
| POST | `/m1/uploads/{uploadId}/complete` | | `{ protocol, attachment: { id, name, size } }` · 크기가 선언과 다르면 400 |
| POST | `/m1/uploads/{uploadId}/cancel` | | `{ protocol, ok }` |
| GET | `/m1/workspaces/{id}/files?path=<상대 경로>` | | `MobileFileListing` — 폴더 하나(`path` 없거나 빈 값이면 워크스페이스 루트). 아래 "파일" 절 |
| GET | `/m1/workspaces/{id}/file?path=<상대 경로>` | | `MobileFilePreview` — 파일 하나의 미리보기. 아래 "파일" 절 |
| POST | `/m1/push/register` | `{ handle, kinds: [string] }` | `{ protocol, ok }` — `handle`은 43자 base64url이 아니면 400(`remote.error.badPushHandle`), `kinds`가 없거나 배열이 아니면 400. 이 호스트가 모르는 종류 이름은 거절하지 않고 뺀다. 기기 토큰이 없는 기기(구버전 앱 묶음, 레거시 기기 줄)는 409(`remote.error.pushNeedsToken`). 기기 목록을 저장하지 못하면 503(`mobileRemote.device.saveFailed`). 기기는 본문이 아니라 인증된 연결로 정한다 — `push` 기능 |
| POST | `/m1/push/unregister` | `{}` | `{ protocol, ok }` — 그 기기의 핸들과 보고 있는 세션을 지운다. 저장하지 못하면 503 |
| POST | `/m1/push/viewing` | `{ sessionId: string \| null }` | `{ protocol, ok }` — 형식이 틀린 id는 404(`remote.error.paneNotFound`). `null`이거나 `sessionId`를 빼면 지운다(Mac·Windows 같음). 본문이 아예 없으면 Mac은 400(`remote.error.bodyRequired`), Windows는 지운다. 45초 동안 유효 |

`POST /m1/workspaces/{id}/sessions`는 **로컬** 워크스페이스에서 `kind: "shell"`을 409로 거절한다(휴대폰에서 쓸 수 없는 창이 되기 때문).

첨부 한도는 Mac과 같다: 요청당 파일 8개, 개당 5 MB, 합계 8 MB. `chunkSize`는 196 608바이트(192 KiB). 끝내지 않은 업로드는 10분 뒤 지운다. `submit`의 `attachments`는 `complete`를 마친, **같은 실행 창·같은 기기**의 `uploadId`만 받고(아니면 400), 한 번 쓰면 사라진다. 같은 업로드를 두 요청이 동시에 쓰면 하나만 성공한다. 전송이 실패하면 업로드는 그대로 남으므로 휴대폰이 `cancel`로 정리한다. 다른 기기의 `uploadId`로 `chunks`·`complete`·`cancel`을 부르면 404다. 실행 창을 닫거나 기기를 해제하면 그 업로드는 바로 지운다. 파일 이름은 경로·앞쪽 점·제어 문자·보이지 않는 방향 제어 문자를 없앤 120자 이내의 이름만 남긴다. 첨부가 있든 없든 실행 중인 창에 보낸 요청은 대기열로 간다.

### 추가 필드

```
MobileInfo            { …, capabilities?: string[], direct?: string[] }   // direct: "direct" 기능과 함께, `host:port` 목록
MobileState           { …, waits?: { at: number, keys: string[] } }       // MC-582, 답을 기다리는 알림의 key. "푸시 알림" 11번
MobileSessionSummary  { …, agentViewMode?: "plain" | "mighty", mightyStyle?: "cli" | "ouroboros",
                        styleId?: string }
MobileSessionDetail   { …, sandboxBlocked?: [{ kind: "network" | "tool", what, reason, at }],   // MC-34, 오래된 것부터
                        hasOlder?: boolean,
                        settings?: MobileSettings, mighty?: MobileMighty,
                        statusLine?: { lines: [[{ text, fg?: "#RRGGBB", bold?: boolean }]] },   // 최대 6줄
                        rateLimits?: [{ label, usedPercent, resetsAt?: ISO-8601 }],
                        askTargets?: [{ id, label }], askTarget?: string,    // 아래 "보낼 대상" 절
                        backgroundWork?: [MobileBackgroundWork],             // 아래 "백그라운드 작업과 알림 실행" 절
                        backgroundDone?: number }                            // 0 이상의 정수, 같은 절
MobileSettings {
  editable: boolean,                         // 실행 중이면 false
  model, permissionMode, effort?, agentViewMode, mightyStyle, styleId,
  options: { models: [Option], permissionModes: [Option], efforts: [Option], mightyStyles: [Option], styles: [StyleOption] }
}                                            // Option { id, label }. mightyStyles는 예전처럼 cli·ouroboros 중 적격한 것만.
                                             // styles는 이 창이 실제로 고를 수 있는 것(cli + 승인·번들 스타일) — 아래 "스타일" 절
MobileCommand { name, description, source, argumentHint?, action? }
                                             // action이 있으면 휴대폰이 직접 처리: model·permission → 설정 선택, rename → 이름 변경,
                                             // clear·usage·help → /command. action이 없으면 입력창에 "/name "을 넣는다.
                                             // Mac 화면을 여는 명령(/plugin, /config)은 목록에 넣지 않는다.
MobileMighty {
  style: "cli" | "ouroboros",
  styleId: string,                                                       // 아래 "스타일" 절
  runs: [{ id, input, title?, status, blocks: [MobileBlock], result?, noticeRun?: true, backgroundWaiting?: number,
           resultFiles?: [{ path, line?: number }], resultFolder?: string, resultEntryId?: string,
           returning?, advisor? }],                                         // 최근 20개 실행, 시간순. returning·advisor는 아래 "역할 보기"(roles=1로 물었을 때만)
                                             // noticeRun(선택, 추가 필드)은 끝난 백그라운드 작업에 Claude가 답한 실행(알림 실행)에만 실리는 `true`.
                                             //   요청이 아니므로 요청 번호를 세지 않는다. 아래 "백그라운드 작업과 알림 실행" 절
                                             // title은 요청에서는 스타일이 붙인 이름이고, 알림 실행에서는 그 실행의 제목("백그라운드 작업 완료 · lint")이다.
                                             //   main 블록의 title도 같은 제목이다. 제목이 없던 예전 저장은 일반 제목 "백그라운드 작업 완료"를 싣는다.
                                             // backgroundWaiting(선택, 추가 필드, 양의 정수)은 요청이 시작한 백그라운드 작업 중 그 턴이 끝난 뒤에도
                                             //   아직 도는 것의 수다(알림 실행은 그 요청의 수를 싣는다). 0이면 싣지 않는다. awaitingNotice가 없는 실행
                                             //   (알림 실행, awaitingNotice를 모르는 예전 휴대폰)은 이 동안 결과 카드를
                                             //   "현재까지의 결과 · 백그라운드 작업 {count}개 기다리는 중"(`graph.block.resultSoFar`)으로 보인다.
                                             // awaitingNotice(선택, 추가 필드)는 요청이 백그라운드 작업의 알림을 기다리는 동안의 알림 대기 블록이다:
                                             //   {delivered, total, tasks: [{title, status}]}(tasks는 16개까지, status는 버킷된 상태). 아래 "백그라운드 작업과 알림 실행" 절
                                             // result(선택, 추가 필드)는 그 요청의 최종 결과(run.finalOutput)를 블록 output과 같은 규칙으로
                                             //   정리해 20 000자까지 담는다. 창의 **가장 최근 요청 하나와 그 뒤의 알림 실행**이 끝났을 때(completed·error·stopped)만,
                                             //   결과가 비어 있지 않을 때만 실린다 — 롱 폴 페이로드를 작게 두려는 것이다. 그 밖의 요청은
                                             //   main 블록의 output(2 000자)을 쓴다. 롱 폴을 깨우는 mighty 요약값에는 이 요청이 끝난 뒤
                                             //   결과 길이도 들어가므로 상태가 바뀐 뒤 늦게 도착한 결과도 휴대폰을 깨운다.
                                             //   구버전 휴대폰은 무시하고, 신버전 휴대폰은 없으면 main 블록 output으로 "최종 결과" 카드를 그린다.
                                             // resultFiles(선택)는 데스크톱 ‘결과에 나온 파일’ 패널처럼 호스트가 원래 실행의 워크스페이스에서 확인한 파일 목록이다.
                                             //   Mac·Windows 모두 `mighty_graph::view::mobile::run_result_files`가 데스크톱과 같은 `result_files::files_in`으로 찾는다.
                                             //   completed 상태이고 화면에 표시할 블록도 모두 끝난 실행에 한해, 줄이기 전의 최종 답변에서 찾는다.
                                             //   폴더 안의 실제 일반 파일만 원문에 나온 순서대로 싣고 같은 파일은 첫 번째 줄 번호만 남긴다. 원격·SSH 워크스페이스,
                                             //   웹 주소, 폴더 밖의 파일과 없는 파일은 제외한다. 빈 목록이면 필드를 생략한다.
                                             //   가장 최근 요청과 이어진 알림 실행은 `result`마다 최대 50개를 싣는다. MC-428부터는 main 블록의 짧은 출력으로
                                             //   결과 카드를 그리는 이전 실행에도 목록이 남는다. 이전 실행은 최근 20개 실행 범위에서 최신순으로 합계 50개까지다.
                                             //   path는 실행 폴더 기준으로 "/"로 이은 상대 경로다. 워크트리 창은 목록과 미리보기 모두 해당 워크트리를 쓴다.
                                             //   아래 "파일" 절의 `GET /m1/workspaces/{id}/file?path=`에 넘길 때 `changes=1`과 원래 창·실행 id를 붙인다.
                                             // resultFolder(선택, MC-429)는 목록을 확인한 폴더(그 창의 실행 폴더)의 표식이다. 경로의 SHA-256 앞 8바이트를
                                             //   16자리 소문자 16진수로 쓴 것(`mighty_graph::view::mobile::folder_mark`)이며 resultFiles가 있을 때만 싣는다.
                                             //   결과 링크를 열 때 `folder`로 되돌려 보내면, 그사이 창이 다른 폴더로 옮겨 갔을 때(워크트리 병합 뒤 등)
                                             //   호스트가 그 폴더의 같은 이름 파일을 열지 않고 404 notFound로 답한다.
                                             //   line은 답변의 `경로:3` 또는 `경로#L3`과 같은 표기에서 읽은 양의 정수 줄 번호다. 파일명 자체가 일치하면 파일명을 우선한다.
                                             //   호스트는 실행 창마다 `ResultFilesMemo`로 실행 id별 결과를 보관한다. 작업 폴더·결과 항목·최종 답변이 그대로면
                                             //   다음 조회에서 디스크를 다시 읽지 않는다. 조회 대상에서 빠진 실행은 캐시에서도 빠진다. 롱 폴 요약값을 계산할 때는
                                             //   파일을 조회하지 않으므로 답변은 그대로인데 파일만 바뀌면 목록은 바로 갱신되지 않는다.
                                             //   휴대폰은 `parseResultFiles`로 미리보기 경로 규칙에 맞는 항목만 읽는다. 결과 아래에는 처음 5개를 보여 주며
                                             //   더 보기를 누르면 나머지가 보인다. 행을 누르면 원래 실행의 파일 미리보기가 열린다.
                                             // resultEntryId(선택)는 파일 목록에 대응하는 대화 기록의 assistant 항목 id다. 최종 답변 원문이 일치할 때만 보낸다.
                                             //   진행 메시지·부분 답변·그래프 전용 결과는 제외한다. 구버전 호스트는 이 필드와 이전 실행의 파일 목록을 보내지 않는다.
                                             //   세션 응답이 992 KiB를 넘으면 이전 실행의 파일 목록(과 resultFolder)을 생략하고, 최신 요청과 후속 알림까지
                                             //   모든 실행의 resultEntryId를 생략한다. 최신 요청과 후속 알림의 파일 목록과 resultFolder는
                                             //   유지한다. 그래도 한도를 넘으면 기존과 같이 413을 반환한다.
  panel?: MobileStylePanel,                                              // 아래 "스타일" 절
  ouroboros?: { phase, ready: boolean, takesText: [skill], next: [{ skill, title, help }], all: [{ skill, title, help }] },
  fanOut?: true, log?: { status, rows }                                   // 아래 "역할 보기" 절 — roles=1로 물었을 때만, Claude 창에만
}
MobileBlock { id, kind, title, status, summary?, output?, durationMs?, nodeModelLabel?, activity?: [string],
              background?: true, outputTail?: [string], noticeReply?: string,
              role?, card?, delegate? }                // 셋은 아래 "역할 보기" 절 — roles=1로 물었을 때만
                                             // output은 2 000자까지. durationMs는 끝난 블록만(첫 기록~마지막 기록)
                                             // summary는 그 블록이 받은 지시를 한 줄로 편 것(1 000바이트까지): 하위 블록은 프롬프트, main 블록은 요청 자체
                                             // activity(선택, 추가 필드)는 running·waiting 블록에만 실리는 최근 단계 최대 8줄, 오래된 것부터.
                                             //   Mac 대화 기록과 같은 문구: 도구 호출은 그 요약(없으면 도구 이름), 답변·오류는 첫 줄. 실행 자체의
                                             //   "turn" 행과 질문의 원문(JSON)은 빠진다. 줄마다 summary처럼 한 줄로 펴고 1 000바이트에서 자른다.
                                             //   끝난 블록에는 없다. 이 필드를 모르는 구버전 휴대폰은 무시한다.
                                             // background(선택, 추가 필드)는 백그라운드 하위 에이전트와 모든 task 블록에만 실리는 `true`. 이 블록은 알림 실행(`noticeRun`)에만 실린다.
                                             //   휴대폰은 이것으로 "하위 에이전트 · …" / "백그라운드 실행 · …" 종류 줄을 그린다(steer 블록은 제외).
                                             // outputTail(선택, 추가 필드)은 task 블록에만: 백그라운드 실행의 출력 파일 끝 줄 최대 6줄(줄당 200 글자, 넘으면 "…"),
                                             //   오래된 것부터. 한도와 자르는 규칙은 공유 픽스처 native/contracts/fixtures/background-output.json이 정한다
                                             //   (휴대폰 테스트가 maxLines를 거기서 읽는다). 출력 파일의 경로·내용 전체는 보내지 않는다: `outputFile`은 어떤 필드로도 실리지 않는다.
                                             // noticeReply(선택, 추가 필드)는 예전 호스트가 그 작업 알림 하나에 Claude가 한 답으로 채운 값. 블록 output과 같은 규칙으로 2 000자에서 자른다.
                                             //   알림 실행(아래 "백그라운드 작업과 알림 실행" 절)이 생긴 뒤의 호스트는 더 채우지 않는다. 휴대폰은 있으면 그대로 읽는다.
                                             //   세 필드 모두 없으면(구버전 호스트) 휴대폰은 지금까지처럼 그리고, 이 필드를 모르는 구버전 휴대폰은 무시한다.
                                             // 롱 폴을 깨우는 mighty 요약값은 블록 id·상태와 함께 run.rootEntries·agent.entries의 개수와
                                             // 마지막 기록 id를 해시한다 — 새 단계가 휴대폰을 깨운다. 스트리밍 중인 글자는 여전히 해시하지 않는다.
                                             // 호스트는 요청당 블록 수를 제한하지 않는다. 휴대폰은 최근 200개만 그리고 나머지는 "이전 블록 N개 생략"으로 표시한다.
```

`activity.durationMs`와 `activity.provider`는 이미 전송되고 있다(도구 소요 시간 표시에 쓴다).

#### 구조 보기 (`mighty.structure`, 0.6.5에서 없앰)

0.6.5(MC-113)부터 데스크톱 앱(Tauri)은 `"structure"` 기능을 알리지 않고, 세션 상세에 `structure`·`structureTag`를 넣지 않습니다. 옛 휴대폰이 보내는 `structure=` 질의는 받아들이고 무시합니다. 휴대폰 앱도 파이프라인 보기를 없앴고, 옛 데스크톱이 보내는 `structure` 필드는 무시합니다.

#### 백그라운드 작업과 알림 실행 (`backgroundWork`, `backgroundDone`, `noticeRun`)

백그라운드 작업(`run_in_background` 명령, 백그라운드 하위 에이전트)은 **도는 동안은 띠에, 끝나면 알림 실행에** 산다. 호스트는 둘 다 같은 규칙으로 보낸다(Mac `MobileRemoteModels.swift`의 `MobileBackgroundWork`, Windows `MightyCode.Core`의 같은 모델).

```
MobileBackgroundWork { id, kind: "agent" | "run", title, status: "running", startedAt: ISO-8601,
                       command?, outputTail?: [string] }
```

- **`backgroundWork`**는 세부 정보에 **지금 도는 작업만** 실린다(`status`는 언제나 `running`). 하나도 없으면 필드 자체가 없다. `kind`는 백그라운드 하위 에이전트(`agent`)나 백그라운드 명령(`run`), `command`는 명령(하위 에이전트는 프롬프트의 첫 줄), `outputTail`은 `run`의 출력 끝 줄 최대 6줄이다. 출력 파일의 경로는 어떤 필드로도 보내지 않는다. 끝난 작업은 여기 없고 알림 실행의 도해에 있다. 휴대폰은 `parseBackgroundWork`로 읽고(도는 것만 남긴다), Mighty 보기(흐름·파이프라인) 위에 접힌 **백그라운드 작업 · 끝남 N개 · 작업 중 N개** 띠(`plan.background.title`, `plan.background.doneCount`, `plan.background.runningCount`; `backgroundCounts`)로 보인다. 작업 중 수는 받은 `backgroundWork` 행의 수다. 띠를 열면 작업마다 종류·이름·경과 시간·마지막 출력 줄이 보이고, 한 줄을 열면 명령과 출력 끝 줄이 보인다.
- **`backgroundDone`**은 0 이상의 정수로, 호스트 띠의 끝남 수(그 띠가 든 작업 중 `running`이 아닌 것의 수)다. 호스트는 Mighty 보기의 띠가 보일 때(`showsBackgroundStrip(work, mighty: true, styleDrawsTasks: false)`, Mac `PlanCardSupport.mobileBackgroundDone`, Windows `PlanCardSupport.MobileBackgroundDone`) **0을 포함해 언제나** 싣고, 아니면 뺀다. 0도 싣는 것은 필드가 있으면 새 호스트임을 알게 하기 위해서다("끝남 0개"와 "모름"을 가린다). 이 수는 롱 폴을 깨우는 요약값에도 들어가 바뀌면 휴대폰이 깬다. 휴대폰은 `parseBackgroundDone`으로 읽는다(0 이상의 정수만, 그 밖에는 없는 것으로 본다). `backgroundDone`도 새 호스트의 증거다(`hostFiltersBackground`, 아래). 휴대폰은 끝난 행을 받지 않으므로, 모든 작업이 끝나면 띠는 머리("끝남 N개 · 작업 중 0개")만 남고 열리지 않는다. `backgroundWork`가 비고 `backgroundDone`도 없거나 0이면 띠가 없다.
- **띠의 수: 호스트와 휴대폰 버전이 어긋날 때**

  | 호스트 | 휴대폰 | 띠 |
  | --- | --- | --- |
  | 새 | 새 | "끝남 N개 · 작업 중 N개". 모두 끝나면 머리만 남는다. |
  | 새 | 예전 | `backgroundDone`을 모른다. 예전처럼 "백그라운드 작업 N개"를 보이고, 도는 것이 없으면 띠가 없다. |
  | 예전 | 새 | `backgroundDone`이 없다. "백그라운드 작업 · 작업 중 N개"만 보인다. |

  휴대폰의 작업 중 수는 `other` 종류(하위 에이전트도 명령도 아닌 CLI 작업)를 세지 않는다. 그런 행은 원래 보내지 않는다. Mac 머리는 센다. 드물어서 맞추지 않는다.
- **알림 실행**은 루트에서 `<task-notification>`(또는 백그라운드 하위 에이전트의 최종 보고)이 Claude 턴을 열 때 생기는 실행이다. 일반 `MobileMightyRun`과 구조 `Item`으로 가고, 다른 점은 `noticeRun: true`와 `title`이다. 이 실행은 요청이 아니다. 휴대폰은 `title`(그 실행을 연 작업의 이름이 붙은 제목, 예: "백그라운드 작업 완료 · 코드 검토 에이전트", "하위 에이전트 메시지 · scout")을 앞뒤 공백을 지우고 제목으로 보이며, 없거나 비어 있으면 **백그라운드 작업 완료**(`graph.background.noticeRun`)를 보인다(Mac의 `BackgroundNoticeRuns.heading(title:)`, 휴대폰의 `noticeHeading`). 요청 번호를 세지 않으며(알림 실행은 앞 요청의 번호를 따른다), 파이프라인 보드도 "요청 n"으로 세지 않는다. main 블록의 `summary`는 끝난 작업(`<제목> · 완료|실패|중단됨` 줄들)이고 `output`이 Claude의 답이다. 나머지 블록은 끝난 백그라운드 블록의 사본(`background: true`, `outputTail`, `noticeReply`)이다.
- **기다리는 결과.** 요청의 턴이 끝났는데 그 요청이 시작한 백그라운드 작업이 아직 돌면, 호스트는 그 수를 실행과 구조 `Item`의 `backgroundWaiting`에 싣는다(롱 폴을 깨우는 mighty 요약값에도 이 수와 알림 실행의 제목이 들어간다). 휴대폰은 `resultTitle(status, backgroundWaiting, awaiting)`로 결과 제목을 고른다: error면 "요청 실패", stopped면 "요청 중단", 알림 대기면 "알림 대기 중"(`graph.block.awaitingNotice`), 알림 대기 없이 수만 오면(그 요청의 알림 실행, 또는 예전 호스트) "현재까지의 결과 · 백그라운드 작업 {count}개 기다리는 중"(`graph.block.resultSoFar`), 아니면 "최종 결과". 흐름의 결과 카드는 기다리는 동안 "✓"를 붙이지 않는다. 작업이 다 끝나면 필드가 빠지고 "✓ 최종 결과"로 돌아온다. 휴대폰은 양의 정수만 읽는다(0, 음수, 소수, 문자열은 없는 것으로 본다).
- **알림 대기.** 요청이 끝났는데 그 요청의 백그라운드 작업이 아직 돌거나, 끝났지만 알림 턴이 아직 답하지 않았으면 호스트는 실행에 `awaitingNotice`(`{delivered, total, tasks}`)를, 구조 `Item`에 `awaitingNotice: true`를 싣는다(규칙은 `docs/mighty-mode.md`). 휴대폰의 결과 카드는 대기 색 띠의 "알림 대기 중"이고, 지금까지의 답 아래에 작업마다 이름과 상태말(끝나면 알림, 알림 전달됨, 실패, 중단됨)과 "알림 {delivered}/{total}"을 보인다(`parseAwaitingNotice`, `awaitedTaskWord`, `awaitingProgress`). 파이프라인 답 제목도 대기 색의 "알림 대기 중"이다. delivered가 total보다 크거나 total이 0이면 없는 것으로 본다. 알림 실행의 상태가 바뀌면 이미 다이제스트가 바뀌므로 롱 폴이 깬다.
- **호스트와 휴대폰 버전이 어긋날 때**

  | 호스트 | 휴대폰 | 결과 카드 | 알림 실행 제목 |
  | --- | --- | --- | --- |
  | 새 | 새 | 기다리는 동안 알림 대기 블록("알림 대기 중")을 보인다. | 이름 붙은 제목을 보인다. |
  | 새 | 예전 | `backgroundWaiting`을 모른다. 0.4.46처럼 "최종 결과"다. | `noticeRun`을 먼저 보고 "백그라운드 작업 완료"를 쓴다. `title`은 무시한다. `main` 블록 제목에는 새 제목이 보인다. |
  | 예전 | 새 | 필드가 없으니 "최종 결과"다. | `title`이 없으니 "백그라운드 작업 완료"다. |

  예전 호스트에서는 "알림 이후" 절이 여전히 결과 안에 있고, 휴대폰은 그 글을 그대로 보인다.
- **요청의 실행에는 백그라운드 블록이 없다.** 호스트는 `background: true` 블록을 알림 실행에만 싣는다. 휴대폰도 같은 규칙으로 `noticeRun`이 아닌 실행의 `background` 블록·노드(와 그 아래 노드)를 그리지 않되, **새 호스트라는 증거가 있을 때만** 그렇다: 세부 정보에 `backgroundWork`나 `backgroundDone`이 있거나 페이로드의 어느 실행이 `noticeRun: true`일 때(`hostFiltersBackground`, `shownBlocks`·`shownNodes`). 모두 없으면 알림 실행이 생기기 전의 호스트이므로, 그 호스트가 요청에 그대로 둔 백그라운드 블록을 휴대폰이 숨기지 않는다(숨기면 볼 곳이 없다). 역할 보기를 물은 휴대폰(`roles=1`)이 받는 Claude 창의 페이로드만 예외다: `fanOut: true`인 페이로드의 요청은 자기 백그라운드 블록을 압축 행으로 싣고, 휴대폰은 그것을 숨기지 않는다(아래 "역할 보기").
- **조용한 알림 실행**(상태가 completed이고 답이 빈 것: 다른 요청의 턴 안에서 받은 알림)은 결과 카드가 없고 따라가지 않는다. 다시 열려 도는 알림 실행은 도는 동안 앞의 답을 그대로 보인다. 화면이 따라가는 가장 최근 실행은 가장 최근 **요청**이거나, 그 뒤의 조용하지 않은 알림 실행이다.
- 알림 실행은 사용자 요청이 아니다: 요청 번호·펫·"내가 보낸 것" 판정에 들지 않는다(휴대폰은 보낸 글의 실행을 찾을 때 알림 실행을 건너뛴다).
- 구버전 호스트는 `backgroundWork`와 `noticeRun`을 보내지 않는다. 신버전 휴대폰은 띠를 그리지 않고 요청의 백그라운드 블록을 숨기지도 않으며(위), 구버전 휴대폰은 두 필드를 무시한다. 그래서 **이번 릴리스 전의 휴대폰이 새 호스트에 붙으면** 도는 백그라운드 작업이 어디에도 보이지 않는다: 호스트가 요청의 실행에서 그 블록을 빼고, 휴대폰은 띠를 그리지 못하므로 작업이 끝나 알림 실행이 올 때까지 기다려야 한다. 또 알림 실행을 일반 요청으로 보아 "요청 n"으로 번호를 매기거나 흐름·파이프라인이 그 실행을 따라갈 수 있다. 이런 휴대폰은 앱을 업데이트해야 한다. 공유 픽스처는 `native/contracts/fixtures/background-output.json`이다.

#### 역할 보기 (`roles`)

데스크톱 흐름의 역할 보기([mighty-mode.md](mighty-mode.md) "역할 보기 (맥·Windows)")를 휴대폰 목록에 맞게 보낸다. **폰은 얇은 렌더러다**: 낱말과 모델 이름은 호스트가 데스크톱과 같은 함수로 짓고(맥 `FlowRoles`·`FlowCard`·`FlowDelegation`·`FlowReturn`·`FlowSteps`·`FlowLog`, Windows Core의 같은 이름), 폰은 목록에 놓고, 잉크를 자기 팔레트로 옮기고, 압축 행의 경과 시간을 자기 시계로 1초마다 읽는다. 입구는 맥 `MightyCore/Remote/MobileFlow.swift`, Windows `MightyCode.Core/Remote/MobileFlow.cs`이고 필드 이름과 모양은 같다.

**묻는 폰에게만.** `capabilities`에 `"roles"`가 있는 호스트(이번 맥·Windows 앱)만 안다. 휴대폰은 그 호스트에만 세션 상세를 `GET /m1/sessions/{id}?since=…&wait=…&roles=1`로 묻는다. `roles`는 숫자이고 1 이상이면 묻는 것, 0이면 묻지 않는 것이다. 다른 라우트(`/m1/state` 등)에서 이 이름과 숫자가 아닌 값은 400이다(구버전 호스트는 모르는 이름을 400으로 거절하므로 폰은 capability를 보고서만 붙인다). 묻지 않는 폰(이번 릴리스 전의 폰)은 지금까지와 같은 페이로드를 받는다.

**무엇이 오나.** 모두 선택 필드이고, 없는 값은 싣지 않는다. 잉크는 디자인 토큰 이름(`taskText` 메인, `agentText` 하위 에이전트, `ink2` 작업, `steerText` 조언자, 직접 만든 에이전트의 색이면 `errText`·`accent`·`doneText`·`waitText`·`agentText`·`questionText`·`steerText`·`taskText`), 시각은 1970년부터의 밀리초다.

```
MobileMighty     { …, fanOut?: true,                       // runs가 역할 보기의 펼침을 싣는다(Claude 창): 요청이 자기 백그라운드 블록을 띄운 순서대로 가진다
                   log?: { status: [{ text, ink }],        // 세션 로그의 상태 줄 부분들("Sonnet 5.5 실행 중", "작업 2개 실행 중", "조언자 대기")
                           rows: [{ id, at, who, ink, what }] } }   // 가장 새 활동의 마지막 다섯 줄, 오래된 것부터
MobileMightyRun  { …, returning?: { text, waiting },       // 결과가 올 자리의 복귀 줄, 결과가 생기기 전까지(FlowReturn)
                   progress?: { title, heading, request, stateWord, status, count?,   // 진행 상황(FlowSteps.progress): 요청 실행에만, 알림 실행에는 없다
                                rows: [{ index, text, state: "done" | "current" | "pending" | "stopped" | "failed", startedAt?, endedAt? }],
                                hidden, more?, running } }
MobileBlock      { …, role?: { name: "lead" | "subagent" | "task", ink, identity?, marks?: ["background" | "fork" | "worktree"], summary },
                   card?: { activity?, before: [string], after: [string], startedAt?, endedAt?, nested?, copy?: { runId, blockId },
                            step? },                         // step: 요청의 단계에서 띄웠으면 그 단계("2. 노트 작성", FlowSteps.stepLabel)
                   delegate?: { head, parts?: [{ text, ink }], model?, progress?, text } }
```

- **`role`**은 모든 에이전트 창의 블록에 간다: main 블록은 메인(`identity`는 마지막으로 답한 모델과 창의 사고 강도, `Sonnet 5.5 · 사고 강도 · High`, `FlowLog.leadName`), 하위 에이전트는 종류 · 모델(`FlowCard.identityLine`, `Explore · Haiku 5.5`)과 표시, 백그라운드 명령은 Claude 창에서만 `작업 · <명령>`. `summary`는 화면 낭독기가 읽는 한 문장(`FlowIdentity.summary`)이다.
- **`progress`**(2026-11-12)는 Claude 창의 요청 실행마다 간다: 데스크톱의 진행 상황 패널과 같은 함수로 지은 글(`요청 27`, 요청의 첫 줄, 상태, 끝난 수/전체 수, 단계마다 글과 상태와 시각, 보이지 않는 단계 수와 `외 N개`). 폰은 마이티 보기 위에 고정 패널로 그린다: 새 요청이 생기면 그 요청을, 사용자가 목록을 직접 끌면 보이는 목록의 위 1/3에 걸린 요청을(알림 실행은 앞 요청의 것으로) 보인다. 요청 줄을 누르면 그 요청으로 스크롤한다. 끝난 단계는 걸린 시간, 진행 중인 단계는 폰의 시계로 흐르는 시간이다. 조언자는 앱에서 뺐다: 호스트는 `advisor`와 상태 줄의 조언자 부분을 보내지 않는다.
- **`fanOut`**은 Claude 창에만 붙는다. 그때 요청의 실행은 `shownAgents`가 덜어 내던 백그라운드 하위 에이전트·명령과 그 아래 블록을 기록된 순서(띄운 순서) 그대로 싣고, 휴대폰은 그 실행의 `background` 블록을 숨기지 않는다(`hostFiltersBackground`보다 앞선다). 다른 에이전트 창과 묻지 않는 폰에는 지금의 규칙(알림 실행에만 백그라운드 블록) 그대로다.
- **`card`**는 압축 행이 되는 블록에만 붙는다(`FlowCard.foldsToCard`): 요청의 백그라운드 하위 에이전트와 백그라운드 명령은 늘, 포그라운드 하위 에이전트는 도는 동안. `before`·`after`는 마지막 줄의 시간 앞뒤 낱말(`FlowCard.figureParts`: `실행 중`, 끝난 명령의 `종료 코드 0`; `도구 3`, `토큰 12K`)이고, 폰은 그 사이에 시간을 넣는다: 도는 동안 `startedAt`부터 지금까지, 끝나면 `startedAt`부터 `endedAt`까지(`45초`, `3분 12초`, 데스크톱의 `FlowCard.elapsed`와 같은 낱말 `styles.state.elapsed*`). `activity`는 지금 하는 일(끝나면 답의 첫 줄, 명령은 마지막 출력 줄), `nested`는 그 아래 하위 에이전트 수 `(+N)`, `copy`는 끝난 백그라운드 블록의 사본이 있는 알림 실행(이 페이로드의 실행 가운데)이다.
- **`delegate`**는 일을 맡긴 블록(main 블록이나 하위 에이전트)에 붙는 줄이다(`FlowDelegation`): `하위 에이전트 3개에 위임 · Haiku 5.5 · 2/3 실행 중`, 명령만이면 `작업 2개 실행 · …`, 섞이면 `3개 병렬 · 하위 에이전트 1 · 작업 2 · …`.
- **`returning`**은 결과가 아직 없는 요청에만 있다(`MightyGraphLayout.hasResult`가 거짓이고 `FlowReturn.state`가 있을 때). 답을 기다리는 계획이 그 자리에 있어도 보낸다(폰은 계획을 카드로 따로 그린다). 알림 실행에는 없다.
- **`advisor`**는 조언자가 켜진 채 시작했거나 스트림에서 조언자가 보인 실행에 있다(`FlowAdvisor.shows`). `seconds`는 답까지 걸린 초를 버림한 정수다.
- **`log`**는 창의 모든 실행(보내는 20개가 아니라)에서 짓는다(`FlowLog.status`·`rows`를 `shownRuns`로). 요청이 없는 창에는 없다.
- **직접 만든 에이전트**(`AgentDefinitions`)의 색과 모델은 호스트가 휴대폰 몫으로 따로, 메인 스레드 밖에서 읽는다(맥 `AppStore.mobileFlowDefinitions`, Windows WinUI `MobileFlowDefinitions`: 폴더와 블록이 말한 종류가 바뀔 때만). 다 읽으면 그 창의 리비전이 올라 폰이 다시 받는다. 원격 워크스페이스는 읽지 않는다(폰에는 원래 오지 않는다).
- **롱 폴.** mighty 요약값은 이제 실행의 모든 블록(요청의 백그라운드 블록 포함)과 그 수치(`figures.toolCalls`·`endedAt`, 토큰, CLI가 정한 모델), 조언자의 호출 수·상태·토큰을 센다. 압축 행의 경과 시간은 폰이 재므로 요약값에 들지 않는다. 예전 폰은 그 블록을 그리지 않지만 한 번 더 깰 뿐이다.

**폰이 그리는 것**(`mobile/src/lib/flow-roles.ts`, `mobile/src/components/flow-roles.tsx`, `mighty-blocks.tsx`): 블록 카드 왼쪽 끝에 `role.ink`의 띠와 제목 아래 한 줄(`identity`와 표시의 낱말 `graph.identity.word.*`). `card`가 있는 블록은 요지 대신 압축 행의 줄(이름과 `(+N)`, 종류 · 모델이나 명령, 지금 하는 일, 상태 · 시간 · 수치)을 보이고, 누르면 그 자리에서 펼치되 끝난 백그라운드 행은 목록이 `copy`의 알림 실행으로 가서 사본을 연다(목록에 그 실행이 없으면 그 자리에서 펼친다). `delegate`는 그 블록 바로 아래의 작은 줄(`↳`, 부분마다 그 잉크, 모델은 하위 에이전트 잉크, 진행은 실행 파랑), `returning`은 목록 끝 결과가 올 자리의 행(도는 동안 실행 파랑 테두리), `advisor`는 단계 아래 결과 카드 위의 요약 카드(가장 새 호출 셋과 `이전 호출 N개`, 암호화 안내, 합계), `log`는 블록 보기 맨 위 백그라운드 작업 줄 아래의 상태 줄이고 누르면 마지막 줄들(시각은 폰의 시계)이 펼쳐진다. 끝난 요청의 단계가 접혀 있어도 도는 압축 행은 그 아래에 남는다. 모르는 잉크는 중립 잉크, 모르는 표시는 빼고, 형식이 틀린 필드는 버린다(화면을 깨뜨리지 않는다).

**버전이 어긋날 때**

| 호스트 | 휴대폰 | 보이는 것 |
| --- | --- | --- |
| 새 | 새 | `roles=1`로 묻고 역할 보기를 그린다. |
| 새 | 예전 | 묻지 않으니 페이로드가 지금과 같다. 요청의 백그라운드 블록은 알림 실행이 올 때까지 띠에만 있다. 롱 폴은 백그라운드 블록의 진행에도 깬다. |
| 예전 | 새 | `capabilities`에 `"roles"`가 없으니 묻지 않고 지금처럼 그린다. |

공유 픽스처 `native/contracts/fixtures/mobile-roles.json`: 같은 저장 실행(Claude 요청 둘과 알림 실행 하나, Codex 요청 하나)에서 맥(`MobileFlowTests`)과 Windows Core(`MobileFlowVerification`)가 같은 JSON을 만들어 내고, 폰(`flow-roles.test.ts`)이 그것을 읽어 그린다.

### 스타일 (style)

하드코딩되어 있던 Ouroboros·Paperthin(Paperthin은 v7에서 지웠다)이 선언적 JSON 매니페스트로 구동되는 범용 엔진으로 바뀌면서(계약: [mighty-styles.md](mighty-styles.md)) 휴대폰도 스타일 id를 닫힌 두 값으로 알던 것을 멈추고 범용 패널 하나를 그리는 렌더러가 된다. 이 절은 `mighty-style-engine-v1` 태그에서 스키마·규칙 어휘와 함께 고정된다.

**`styleId`와 `mightyStyle`이 함께 실리는 이유.** `capabilities`는 호스트가 광고하고 휴대폰은 읽기만 하므로, "휴대폰이 새 스타일 이름을 아는가"를 호스트는 알 수 없다. 그래서 두 필드를 **언제나 함께** 보낸다.

- `mightyStyle`은 고정값 `cli`·`ouroboros` 안에서만 움직인다(v6까지는 `paperthin`도 있었고 v7에서 뺐다). `ouroboros`가 아닌 스타일(번들 클러드 플랜 포함)이 실제로 돌고 있어도 이 필드에는 언제나 `cli`가 실린다. v7에서 지운 `paperthin`으로 저장된 실행 창도 `cli`로 나가고, 옛 휴대폰이 `mightyStyle: "paperthin"`을 보내면 선택지 밖이라 400이다.
- `styleId`(신규, 선택)는 열린 문자열이다. 진짜 값은 언제나 여기 있다. **이 실행 창이 실제로 그 스타일로 돌고 있을 때만** 실제 id를 싣는다 — 미승인·취소·미등록·해시 불일치(마이티 스타일 계약 §3.4)는 모두 `"cli"`다. 저장된 값을 그대로 보내지 않는다: 미승인 스타일은 세션 요약 필드 하나로도 새어 나가지 않는다.
- 구버전 휴대폰은 `styleId`를 모르고 무시하므로 그 실행 창을 그냥 일반 CLI로 본다.
- 어긋날 때의 규칙은 하나뿐이다: **`styleId`가 있으면 `mightyStyle`은 무시한다.** `styleId`가 없고 `mightyStyle`만 있으면 그 값을 쓴다. 이 값이 붙는 자리는 `MobileSessionSummary.styleId?`, `MobileSettings.styleId`, `MobileMighty.styleId`다.

`MobileSettings.options.styles: [{ id, label, source? }]`는 `cli` + 이 실행 창이 **실제로 고를 수 있는(승인되었거나 번들인)** 스타일만 담는다. `source`는 `"bundled"` `"user"` `"workspace"`이고 `cli`에는 없다. 기존 `options.mightyStyles`는 그대로 `cli`와 내장 둘 중 적격한 것만 담은 채 계속 전송된다.

#### `mighty.panel`

승인·번들 스타일이 **실제로 그 실행 창을 돌리고 있을 때만**(`styleId != "cli"`일 때만) 붙는다. 그 밖에는 필드 자체가 없다. Swift 쪽 정의는 `StylePanelProjection.swift`(`StylePanel`)이고, JSON 인코딩은 UTF-8·키 사전순·들여쓰기 2칸·`\/` 이스케이프 없음으로 고정된다(골든 직렬화 규칙, mighty-styles.md §8.2).

```
MobileStylePanel {
  style: { id: string, name: string, source: "bundled" | "user" | "workspace",
           icon?: string, tint?: PaletteName },
  phase?: { id: string, title: string, index: number, count: number },   // index는 0부터
  groups: [{ id: string, title: string, axis?: string, question?: string,
             selected: boolean, actions: [actionId] }],
  actions: [{ id: string, title: string, icon?: string, glyph?: string, help: string, scope?: string,
              takesText: boolean, requiresText: boolean,
              flags: ("userInvoked" | "readOnly")[],
              prominent: boolean }],
  next: [actionId],                       // 순서대로, 첫 번째가 prominent
  recommended?: actionId,
  attachments: [{ id: string, title: string, detail?: string, readOnly: boolean }],
  setup: { ready: boolean, missing: [string], hint?: string, installCommand?: string },
  guidance?: string,                      // {phase}가 이미 실제 단계 title로 치환된 문자열
  presentation: { headerTitle: string, source: "bundled" | "user" | "workspace",
                  icon?: string, tint?: PaletteName }
}
```

`PaletteName`은 9개 고정값(`accent`·`purple`·`teal`·`indigo`·`mint`·`orange`·`green`·`red`·`secondary`), `icon`은 33개 고정값 중 하나다(마이티 스타일 계약 §1.10). **휴대폰은 SF Symbol 렌더러가 없으므로 `icon`은 파싱 단계에서 아예 버린다** — 타입에도 두지 않는다. 모르는 팔레트 이름은 accent로 그린다.

- `style.source`·`presentation.source`가 `"bundled"`가 아니면, `name`이 나오는 자리(선택기 이름, 패널 머리글)에 이름 옆으로 출처 배지가 붙는다. 이름 위조를 막는 것은 휴대폰에서도 이 배지다.
- `actions`는 **카탈로그 전체**(≤100)다. 화면에 무엇이 뜨는지는 `groups`와 `next`가 정한다.
- `requiresText`는 **UI 힌트**다. 입력이 비어 있으면 그 칩을 비활성으로 그리되, `/guided` 라우트는 이 값을 강제하지 않는다.
- `attachments`는 v7부터 언제나 빈 배열이다(첨부를 내던 내장 기능 `paperthin.casebook`을 v7에서 지웠다). 필드는 남는다 — v7 이전의 휴대폰이 읽기 때문이다. 휴대폰에는 파일을 여는 길이 없으므로 경로는 그전에도 싣지 않았다.
- `setup.installCommand`는 보여 주기 위한 것뿐이다. 휴대폰에서 그 명령을 실행하는 라우트는 없다.

**실행 중의 규칙.** 단계로 진행하는(`NextRule.byPhase`) 스타일은 실행 중일 때 `next`가 **빈 배열**이고 `guidance`는 실행 중 안내 문구다 — 다음 단계로 넘어갈 버튼이 없기 때문이다. 그룹으로 고르는(`byGroup`) 스타일은 실행 중에도 `next`와 칩이 평소와 같다 — 누른 것이 다음 요청으로 대기열에 줄을 선다. 같은 실행 창을 Mac에서 볼 때와 같은 규칙이다.

#### 레거시 페이로드

번들 Ouroboros에 한해 `mighty.ouroboros`는 **계속 나간다**. 필드 모양은 이전과 같고, 값은 이제 매니페스트 엔진에서 만들어진다(레거시 어댑터가 맡는다). 구버전 휴대폰은 이 필드만 읽으므로 아무것도 바뀐 것을 모른다. Ouroboros가 아닌 스타일에는 이 필드가 붙지 않는다 — 새 `panel` 하나만 붙는다. v6까지는 번들 Paperthin의 `mighty.paperthin`도 나갔고 v7에서 그 스타일과 함께 지웠다.

#### `/guided`의 새·옛 형식

```
POST /m1/sessions/{id}/guided
새 형식: { styleId, actionId, text? }
레거시:  { style: "ouroboros", skill, text? }
```

둘 다 올 수 있으면 **새 형식이 이긴다**. `style` capability를 모르는 구버전 호스트에는 새 형식이 400으로 거절되므로, 그 capability가 없는 호스트를 상대할 때는 휴대폰이 처음부터 레거시 형식을 보낸다(패널을 고른 것과 같은 capability 판정이 본문도 고른다). 오류는 오늘 문자열 그대로다.

- 스타일을 모르거나 **승인되지 않았다** → **400** `"알 수 없는 스타일입니다."` — 미등록과 미승인은 같은 문자열, 같은 즉시 응답이다. 어느 쪽도 디스크를 읽지 않으므로 타이밍으로도 구별되지 않는다. `POST …/settings`의 `styleId` 거절도 같은 문자열이다.
- 이 실행 창이 그 스타일이 아니다 → **409** `"이 실행 창은 <스타일 id> 스타일이 아닙니다."`(id를 끼워 넣는다. 이름이 아니다.)
- 행동(스킬)을 모른다 → **400** `"이 스타일에 없는 스킬입니다."`
- `actionId`(레거시의 `skill`)는 `^[A-Za-z0-9][A-Za-z0-9_.:-]{0,63}$`, 64바이트 이하.
- `text`는 지금처럼 32 KiB까지이고, 줄바꿈은 매니페스트의 `foldText` 규칙대로 접는다(`oneLine`은 공백으로 접어 한 줄).
- `requiresText`는 **검사하지 않는다** — UI 힌트일 뿐이다.

#### 구버전 휴대폰 ↔ 신버전 호스트, 신버전 휴대폰 ↔ 구버전 호스트

- **구버전 휴대폰이 신버전 호스트를 볼 때**: `capabilities`에서 `"style"`을 모르므로 `styleId`·`panel`·`options.styles`를 전부 무시한다. `mightyStyle`은 여전히 `cli`·`ouroboros` 중 하나이므로 Ouroboros는 그대로 보이고, 그 밖의 스타일이 도는 실행 창은 `cli`로 보인다(일반 CLI 화면). Ouroboros의 레거시 페이로드는 그대로 나가므로 오늘과 똑같이 동작한다.
- **신버전 휴대폰이 구버전 호스트를 볼 때**: `capabilities`에 `"style"`이 없으므로 `mighty.panel`도 `options.styles`도 오지 않고, 새 렌더러는 `mighty.ouroboros`(있는 경우)만으로 패널을 그린다. `/guided`는 레거시 본문 `{style, skill}`을 보내고, `/settings`는 `mightyStyle`만 보낸다.

**휴대폰은 스타일을 등록·승인·취소·재스캔할 수 없다.** 그 넷은 데스크톱 앱(Mac·Windows)에서만 한다(마이티 스타일 계약 §4.5). 휴대폰의 승인 여부는 오직 `styleId`·`options.styles`의 결과로만 드러난다.

### 파일 (files)

Mac 파일 창([file-pane.md](file-pane.md))을 휴대폰에서 **읽기 전용**으로 보는 두 라우트다. 아무것도 쓰지 않고, 편집·첨부·이름 바꾸기 라우트는 없다.

```
GET /m1/workspaces/{id}/files?path=<상대 경로>
MobileFileListing {
  protocol: 1, workspaceId, path,                      // path: 요청한 폴더("" = 루트)
  entries: [{ name, relativePath,                      // relativePath: 루트 아래 "/"로 이은 경로. 그대로 path=에 되돌려 보낸다
              kind: "folder" | "file" | "symlink-folder" | "symlink-file",
              size?: number,                           // 바이트, 파일만(링크는 대상 파일의 크기)
              modified?: ISO-8601,
              noise: boolean }],                       // .git·node_modules 같은 잡음 폴더(Mac처럼 흐리게)
  truncated: boolean                                   // 항목이 더 있었다
}

GET /m1/workspaces/{id}/file?path=<상대 경로>
MobileFilePreview {
  protocol: 1, workspaceId, path, name, size, modified?,
  type: "source" | "markdown" | "image" | "unsupported",
  // source·markdown
  language?: string,        // source만: Mac 강조기의 언어(swift, javascript, …, 강조 없는 텍스트는 plain)
  encoding?: string,        // "UTF-8" "UTF-8 BOM" "UTF-16 LE" "UTF-16 BE" "UTF-32 LE" "UTF-32 BE" "CP949 (EUC-KR)"
  text?: string, truncated?: boolean, lineCount?: number,
  // image
  mime?: "image/jpeg" | "image/png",                   // 썸네일 자체의 형식
  width?, height?,                                     // 원본 크기: 비트맵은 픽셀(회전 반영), svg·pdf는 포인트
  thumbnailWidth?, thumbnailHeight?, data?: base64,
  // unsupported
  reason?: "binary" | "notRegularFile" | "tooLarge" | "undecodable",
  // source·markdown, changes=1일 때만 ("fileChanges")
  changes?: FileChanges
}

GET /m1/workspaces/{id}/file?path=<상대 경로>&changes=1[&session=<창 id>&run=<실행 id>[&folder=<resultFolder>]]
FileChanges {
  base: "run" | "head",     // run: 그 실행이 파일을 처음 바꾸기 전 원본, head: git HEAD
  runId?: string,           // base가 run일 때 그 실행
  headSha?: string,         // base가 head일 때 HEAD 커밋 7자리(커밋이 없는 저장소면 없음)
  created?: true,           // 실행이 만든 파일, 또는 HEAD에 없는 파일: 전부 추가
  hunks: [{ oldStart, oldLines, newStart, newLines,
            lines: [{ op: " " | "+" | "-", text, noNewline?: true }] }],
  added: number, removed: number,                      // 잘려도 전체 수
  truncated: boolean,                                  // 덩어리 줄 5,000줄(또는 응답 한도)에서 잘렸다
  unchanged: boolean                                   // 기준과 같다(CRLF/LF 차이만 있어도)
}
```

- 정렬·잡음 폴더·분류·인코딩은 Mac 파일 창과 같은 함수(`WorkspaceFiles`, `FilePreviewClassifier`)가 정한다: 폴더 먼저, 대소문자 무시·자연 정렬, 숨김 파일 포함. 텍스트는 BOM → UTF-8 → CP949 순서로 풀어 **UTF-8 문자열**로 보내고 `encoding`에 무엇으로 풀었는지 적는다. Markdown은 원문 그대로 보내고 휴대폰이 렌더링한다(131,072바이트가 넘으면 원본으로).
- 이미지: 비트맵은 ImageIO로 긴 변 2,048픽셀 이하 썸네일을 만든다. 투명한 이미지는 PNG, 아니면(또는 PNG가 크면 흰 배경에 얹어) JPEG(품질 0.8)이고, 인코딩한 크기가 512 KiB를 넘으면 긴 변을 1,600 → 1,280 → 1,024 → 768 → 512 → 256으로 줄여 가며 다시 만든다. pdf는 첫 쪽을 흰 배경에, svg는 앱이 AppKit으로 그린 그림을(포인트 크기의 2배, 최대 2,048픽셀) 같은 규칙으로 보낸다. 50 MB보다 큰 이미지는 읽지 않고, 헤더의 가로×세로가 1억 픽셀(`FilePreviewClassifier.maximumFullPixels`)을 넘는 비트맵은 썸네일로도 풀지 않는다(둘 다 `unsupported`·`tooLarge`). 풀 수 없으면 `undecodable`. svg·pdf의 포인트 크기가 유한하지 않거나 0 이하이거나 한 변이 10,000,000포인트를 넘으면 그리지 않고 `undecodable`이다 — 정수로 바꾸기 전에 거른다.
- **svg 규칙.** CoreSVG(`NSImage`)는 `<image href>`의 `file:` URL·절대 경로·맨 상대 경로(앱 프로세스의 작업 폴더 기준)를 따라가 읽으므로, 그리기 전에 파일 바이트를 보고 조금이라도 바깥을 부를 수 있으면 그리지 않고 `undecodable`로 답한다(`FilePreviewClassifier.svgLoadsExternalContent`). 텍스트로 풀고(BOM → UTF-8 → CP949, 풀리지 않으면 거부) 숫자 문자 참조(`&#…;`)와 기본 엔티티를 풀고 대소문자를 무시한 뒤, 다음 중 하나라도 있으면 거부한다: `#`으로 시작하지 않고 svg·xml·html이 아닌 `data:`도 아닌 `href`·`xlink:href`(접두어 무관)·`src`·`srcset` 값(따옴표 유무·`=` 앞뒤 공백 무관, 빈 값 포함), 같은 조건의 CSS `url(`, `@import`, `image-set(`, `xml:base`, `<!ENTITY`, 식별자(`SYSTEM`/`PUBLIC`)나 내부 부분집합(`[`)이 있는 DOCTYPE, CSS 역슬래시 이스케이프, ASCII로 읽을 수 없는 XML 선언 인코딩(UTF-7 등). 링크(`<a href="https://…">`)나 W3C DTD를 적은 svg도 거부되는 보수적 규칙이다.
- 폴더·FIFO·소켓·장치 파일은 열어도 읽지 않고 `unsupported`·`notRegularFile`(크기·수정일만), 바이너리는 `binary`.

**한도.** 폴더당 항목 2,000개(넘으면 `truncated: true`), 텍스트는 파일 앞 512 KiB. 응답 본문(JSON) 전체를 768 KiB 이하로 맞춘다 — 릴레이는 1 MiB가 넘는 프레임에서 연결을 끊고([relay.md](relay.md)) 내려받기에는 청크 방식이 없기 때문이다. 이스케이프로 커지는 텍스트(제어 문자 등)는 4분의 1씩 더 잘라 `truncated: true`로, 긴 경로로 커지는 목록은 뒤 항목을 덜어 `truncated: true`로 보낸다. 썸네일은 인코딩 전 512 KiB(base64 약 683 KiB). 폴더는 디스크에서 이름을 20,000개(`WorkspaceFiles.maximumEnumeratedNames`)까지만 읽고 그 너머는 읽지 않은 채 `truncated: true`로 답하므로, 수십만 개짜리 폴더를 거듭 요청해도 Mac이 전부 확인·정렬하지 않는다. **미리보기 자리.** 이미지(비트맵·pdf·svg)를 풀 때만 미리보기 전용 자리 하나(`concurrentImagePreviews`)를 잡는다. 텍스트 미리보기와 목록은 자리를 잡지 않고, 첨부가 있는 `submit`은 자기 자리 둘을 따로 쓰므로 업로드·첨부 보내기가 미리보기 뒤에서 기다리는 일은 없다. 자리를 기다리는 동안 같은 기기의 새 미리보기가 오면 먼저 기다리던 것은 풀지 않고 409 `superseded`로 끝낸다(휴대폰은 이미 다른 파일로 넘어갔다). 자리를 잡은 뒤와 썸네일 단계(읽기, 크기 사다리의 각 단계) 사이마다 요청이 취소됐는지 보고, 취소됐으면 더 풀지 않는다. 읽기는 모두 메인 스레드와 라우팅 액터 밖에서 한다.

**보안 규칙.** 루트는 Mac의 파일 창과 같은 워크스페이스 폴더(`MobileState.workspaces[].path`)이고, Mac에 있는 워크스페이스만 된다. 경로 검사는 새로 만들지 않고 파일 창의 것을 그대로 쓴다: 목록은 `WorkspaceFiles.list`(심볼릭 링크를 풀어 실제 경로가 루트 밖이면 목록에서 뺀다), 파일은 `WorkspaceFiles.openFile`(`O_NOFOLLOW|O_NONBLOCK`으로 열고, 일반 파일인지 `fstat`로, 열린 파일의 실제 경로를 `F_GETPATH`로 다시 확인한 뒤 그 디스크립터로만 읽음). 그 앞에서 휴대폰의 `path`를 먼저 거른다: 절대 경로와 `..` 요소는 `outsideWorkspace`, NUL·4,096바이트 초과·빈 요소(`a//b`)·`.` 요소는 `badPath`. `path` 말고 다른 질의나 `path`가 두 번 오면 400.

**오류.** 본문은 `{ protocol: 1, error, code }`다. `code`는 휴대폰이 자기 말로 바꿔 보여 주는 값이고 `error`는 한국어 문장이다.

| 상태 | `code` | 뜻 |
|---|---|---|
| 404 | `workspaceNotFound` | Mac에 그런 워크스페이스가 없다 |
| 404 | `notFound` | 그 경로에 아무것도 없다 |
| 403 | `outsideWorkspace` | 절대 경로·`..`, 또는 루트 안 폴더에 바로 있는 링크인데 실제 경로가 루트 밖(끊어진 링크 포함) |
| 403 | `notReadable` | 권한이 없는 등 읽을 수 없다 |
| 400 | `notDirectory` | `files`에 파일 경로를 줬다 |
| 400 | `badPath` | 형식이 틀린 경로, 또는 `file`에 빈 경로 |
| 414 | `badPath` | 요청 경로(질의 포함)가 16 KiB를 넘는다(터널이 답한다) |
| 409 | `superseded` | 같은 기기의 새 미리보기가 와서, 자리를 기다리던 이 요청은 건너뛰었다 |

**존재 여부를 흘리지 않는다.** 루트 밖으로 나가는 링크 **아래**의 경로(`outdir/secret.txt`처럼 부모 폴더가 루트 안으로 풀리지 않는 경로)는 거기에 무엇이 있든 없든 똑같이 404 `notFound`다. `outsideWorkspace`는 루트 안으로 풀리는 폴더에 바로 들어 있는 항목(그 링크 자체)에만 쓴다 — 그 폴더의 목록으로 이미 보이는 것이다.

`files` capability가 없는 호스트에는 두 라우트가 없으므로(404) 휴대폰은 `파일` 버튼을 보이지 않는다.

**변경사항 (`fileChanges`).** `capabilities`에 `"fileChanges"`가 있는 호스트(Mac·Windows)만 `file`에 `changes=1`을 받는다. 그때 `source`·`markdown` 미리보기에 `changes`가 붙고(diff가 없으면 — 저장소 밖, 바이너리, 한도 초과 — 붙지 않는다), 이미지·`unsupported`에는 붙지 않는다. `session`(창 id)과 `run`(그 창 그래프의 실행 id)은 선택이고 `changes=1`과만 쓴다: `run`이 있으면 그 실행의 원본만, 없으면 그 창에서 그 파일을 잡은 가장 최근 실행의 원본, 원본이 없으면 HEAD다. 결과 링크처럼 `session`과 `run`이 모두 있을 때 창이 닫혔거나 다른 워크스페이스에 속하면 `404 notFound`로 응답한다. 원래 작업 폴더를 확인할 수 없을 때도 같은 오류를 보내며 워크스페이스의 동명 파일을 대신 열지 않는다. `folder`(MC-429, 선택)는 그 실행 목록의 `resultFolder`이며 `session`·`run`과 함께만 쓴다(16자리 16진수가 아니거나 둘 중 하나가 없으면 400). 지금 창의 실행 폴더 표식과 다르면 — 목록을 확인한 뒤 창이 다른 폴더로 옮겨 갔다 — `404 notFound`다. `folder`가 없는 예전 휴대폰의 요청은 창의 지금 폴더에서 연다. `session`만 지정한 경우 해당 워크스페이스의 창이 아니면 원본을 쓰지 않는다(HEAD만). 위임된 하위 창이면 그 창의 워크트리 폴더(원본을 잡은 곳)에서 같은 상대 경로의 파일과 비교한다. diff는 한꺼번에 쌓이지 않게 Windows는 파일 라우트의 자리 둘 안에서, Mac은 이미지와 같은 미리보기 자리(`superseded` 규칙도 같다)를 잡고 만든다. `run`에 배경 알림 실행의 id를 주면 그 원래 실행으로 찾는다. 경로 검사·오류 코드는 위 `file`과 같다. `changes`가 `1`이 아니거나, `changes=1` 없이 `session`·`run`이 오거나, 둘이 id 형식이 아니거나, `files`에 오면 400. 응답 한도 768 KiB를 넘으면 텍스트와 `changes`의 덩어리 줄을 4분의 1씩 함께 잘라 둘 다 `truncated: true`로 보낸다. 기준·diff 규칙과 원본 보관은 [mighty-mode.md](mighty-mode.md) "변경사항 | 전체 보기", 같은 diff를 `native/contracts/fixtures/file-diff.json`으로 검사한다. 휴대폰은 `filePreview(workspaceId, path, signal, { session?, run?, folder? })`로 묻는다(`mobile/src/api/client.ts`). 파일 화면(`app/host/[hostId]/workspace/[workspaceId]/file.tsx`)은 호스트가 `fileChanges`를 알릴 때만 `changes=1`을 붙이고, 결과 파일 목록에서 연 때는 경로 매개변수 `session`(그 창 id)과 `run`(목록이 붙은 `MobileMightyRun.id`, `resultFileRoute`)을 함께 보내고, 그 실행에 `resultFolder`가 있으면 `folder`로 같이 보낸다. 파일 브라우저에서 연 때는 둘 다 없다. 변경 묶음이 있으면 머리에 **변경사항 | 전체 보기** 칩이 생기고 변경사항부터 보이며(`components/diff-view.tsx`), 모양은 데스크톱과 같다([mighty-mode.md](mighty-mode.md) "변경사항 | 전체 보기"의 화면).

### 보낼 대상 (askTargets)

oh-my-claudecode가 깔린 Claude 창은 입력창에 **보낼 대상** 스위치를 갖는다. 고르면 그 창의 이후 요청이 `oh-my-claudecode:ask`를 거쳐 Codex·Antigravity 등 설치된 다른 CLI로 간다. 목록·보이는 조건·감싸는 규칙은 공유 고정 파일 `native/contracts/fixtures/ask-targets.json`(Mac `AskTargets`, Windows Core `AskTargets`)이 정한다.

- 세부 정보의 `askTargets: [{ id, label }]`는 이 창이 스위치를 보일 때만 실린다(Claude 에이전트 창이고, 슬래시 명령에 `oh-my-claudecode:ask`가 있고, 대상 실행 파일이 하나 이상 설치됨). 목록 순서는 데스크톱 메뉴와 같다(`codex` `antigravity` `gemini` `grok` `cursor` 중 설치된 것). `askTarget`은 지금 보내지는 대상의 id이며 Claude이면 없다. 저장된 대상이 더는 쓸 수 없으면 호스트가 Claude로 읽어 `askTarget`을 빼고 보낸다. 대상이 없으면 두 필드 모두 없다.
- `POST /m1/sessions/{id}/setAskTarget`은 `{ target }`(id 또는 `null`)을 받고, `target`이 없으면 Claude로 읽어 200이다. 그 창이 내놓지 않는 id, 문자열도 `null`도 아닌 `target`, 객체가 아닌 본문만 400(`remote.error.badBody`). 알 수 없는 창은 404이고, Mac은 셸·로컬 터미널 창에도 409다.
- **호스트가 감싼다.** 휴대폰은 늘 평문을 `submit`에 보내고, 호스트가 대상이 Claude가 아닐 때 `/oh-my-claudecode:ask <id> <글>`로 바꿔 보낸다(앞뒤 공백을 뺀 글이 비면 아무것도 보내지 않고, `/`로 시작하는 글은 그대로 보낸다). 대상이 정해진 동안에는 첨부를 보낼 수 없어, `attachments`가 있는 `submit`은 409(`composer.ask.attachmentsOff`)다. 새 휴대폰은 대상이 정해진 동안 첨부 단추를 막고 안내 문구(`composer.ask.attachmentsOff`)를 보이며, 이미 고른 파일은 지우지 않고 그대로 두되 보내지 않는다(대상이 세부 정보로 와도 같다). 파일만 있으면 보낼 글이 없는 것으로 본다.
- 휴대폰은 고른 값을 다음 세부 정보가 올 때까지 먼저 보이고, 요청이 실패하면 되돌리며 오류를 알린다.
- 구버전 호스트는 두 필드도 라우트도 모르므로 휴대폰에 스위치가 보이지 않는다. 구버전 휴대폰은 두 필드를 무시하므로 스위치를 모르고 평문만 보낸다.

### 대기열 행의 바로 실행

세부 정보의 대기열 행은 `{ id, text, runNow?, runNowReason? }`다. 호스트가 그 행에서 **바로 실행**이 무엇을 하는지 정해 보낸다(판단 규칙과 사례는 `native/contracts/fixtures/queue-run-now.json`, [contracts README](../native/contracts/README.md) "Queue run now").

| 호스트의 판단 | `runNow` | `runNowReason` | 휴대폰 |
| --- | --- | --- | --- |
| `worktree` | `"worktree"` | – | 활성 단추. 그 창 에이전트의 새 worktree 자식 창에서 실행 |
| `here`, `steer`, `held` | `"here"` | – | 활성 단추. 이 창에서 지금 실행(시작, 중간 요청, 보류된 항목 전달) |
| `waitsForTurn` | `"unavailable"` | `"turn"` | 흐린 단추. 누르면 `queue.runNowUnavailableHelp`를 알린다 |
| `waitsForHeld` | `"unavailable"` | `"held"` | 흐린 단추. `queue.runNowAfterHeldHelp` |
| `waitsForUpdate` | `"unavailable"` | `"update"` | 흐린 단추. `queue.runNowUpdateHelp` |
| `agentMenu` | `"unavailable"` | `"agent"` | 흐린 단추. `phone.queue.runNowAgentOnComputer`(다른 에이전트는 컴퓨터에서 고른다) |
| `hidden` | – | – | 단추 없음 |

- `"unavailable"`은 흐린 단추다. 접근성에는 비활성으로 알리지만 누를 수는 있고, 누르면 호스트를 부르지 않고 이유를 알림으로 띄운다(휴대폰에는 툴팁이 없다).
- 이유는 문구가 아니라 낱말이다. 호스트와 휴대폰의 언어가 다를 수 있어 휴대폰이 자기 언어로 문구를 고른다.
- 휴대폰은 모르는 `runNow`를 없는 것으로 읽고(단추 없음), 모르거나 빠진 `runNowReason`은 `"turn"`으로 읽는다. 앞으로 값이 늘어도 안전하다.
- `runNow`가 곧 능력 표시다. `/m1/info`의 능력은 늘리지 않는다. 옛 호스트는 `runNow`를 보내지 않으므로 단추가 없다.
- 누르면 `POST /m1/sessions/{id}/queue/{itemId}/run-now`(위 "라우트" 표). `ran: "here"`이면 휴대폰은 예전 다음 실행처럼 그 행의 글로 내 요청을 지켜보고 "다음 요청을 시작했습니다"를 띄운다. `ran: "worktree"`이면 "새 worktree의 자식 창에서 실행했습니다"를 띄우고 지켜보지 않는다(요청이 이 창에 생기지 않는다). 모르는 `ran`은 없는 것으로 읽는다.
- 휴대폰에서 연 worktree 자식 창은 Mac·Windows에서 선택되지 않는다. 새 탭은 생기지만 보던 화면을 그대로 둔다.

| | 새 호스트 | 옛 호스트 |
| --- | --- | --- |
| 새 휴대폰 | 행마다 바로 실행(활성이나 흐림). 다음 실행 없음 | `runNow`가 없으므로 단추 없음. 다음 실행도 없음 |
| 옛 휴대폰 | 머리의 다음 실행(쉬는 창, `/queue/run-next`), 호스트는 예전대로 답한다 | 지금 그대로 |

새 휴대폰과 옛 호스트 조합에서는 쉬는 창의 멈춘 대기열을 휴대폰에서 다시 흘릴 수 없다. 호스트를 올리면 된다.

### 대기열 행 고치기와 순서 (MC-49)

`/m1/info`에 `"queueEdit"`가 있는 호스트에서만 휴대폰의 대기열 행에 **고치기**와 ↑/↓가 보인다. 없으면 목록은 예전 그대로다.

- 행에 `held: true`(위임이 이 창에 보류한 항목)이면 고치기·↑/↓·삭제가 없다. 보류 행은 늘 맨 앞에 있고, 그 위로는 옮기지 않는다. `locked: true`(허용한 Antigravity 카드의 이어가기)이면 고치기만 없다. 두 필드는 참일 때만 실리고, 옛 휴대폰은 건너뛴다.
- 고치기는 행 자리에서 글을 바꾼다. 저장하면 `queue/{itemId}/edit {text}`, 글이 비면 저장이 막히고 `queue.editEmpty`를 보인다. 호스트가 거절하면 편집기를 둔 채 이유를 알린다.
- ↑는 바로 위 행의 앞(`{ before: 위 행 id }`), ↓는 두 칸 아래 행의 앞(없으면 `{ to: 1000 }`, 끝)으로 보낸다. id로 자리를 말하므로 보류 행이 섞인 목록에서도 어긋나지 않는다.
- 데스크톱 대기열은 바뀐 순서대로 실행된다. 창의 revision은 대기열 행의 id와 글이 바뀌어도 움직이므로(`queue_digest`), 데스크톱에서 고치거나 옮긴 것도 다음 세부 정보에 온다.

### 기록 증분 (MC-53, `"bodyDelta"`)

긴 세션은 상세마다 최신 80개 기록을 통째로 보내 릴레이 트래픽과 지연이 컸다. `/m1/info`에 `"bodyDelta"`가 있는 호스트(MC-53 이후의 Rust 호스트)에서는 휴대폰이 세션 상세를 `GET /m1/sessions/{id}?since=…&wait=…&bodySince=<창 revision>`으로 묻는다. 가진 창이 없으면 빈 값(`bodySince=`)이다. 값은 비었거나 16진수 소문자 64자까지이고, 그 밖의 값이나 다른 라우트(`/m1/state` 등)의 `bodySince`는 400이다. 구버전 호스트는 모르는 이름을 400으로 거절하므로 휴대폰은 capability를 보고서만 붙인다.

물은 상세에는 `hasOlder` 뒤에 `body`가 실린다.

```text
body: {
  revision: string,         // 이 상세의 기록 창(최신 80개, 그림을 뺀 그대로)의 지문. 다음 bodySince
  kind: "full" | "delta",   // full: entries가 창 전체. delta: entries가 since 창 이후 바뀐 항목과 새 항목만
  since?: string,           // delta일 때 그 바탕이 된 창 revision(휴대폰이 보낸 값)
  count: number,            // 창의 항목 수
  hash: string              // 창 id들의 FNV-1a 32비트(각 id의 코드 포인트 뒤에 줄바꿈 0x0A), 16진수 소문자 8자
}
```

- 호스트는 최근 보낸 창의 지문(항목마다 id와 JSON의 해시)을 창마다 32개, 창 64개까지 메모리에 둔다(`mighty_remote::body_delta::BodyHistory`). `bodySince`가 그중 하나이고 변화가 "앞이 빠지고, 남은 항목은 제자리(일부는 글이 바뀜), 새 항목은 뒤에"이면 delta를 보낸다. 지금 창과 같으면 `entries: []`인 delta다.
- 그 밖에는 `kind: "full"`로 창 전체를 보낸다: 호스트가 모르는 창(호스트 재시작, 다른 호스트), 밀려난 창, 가운데 항목이 빠지거나 순서가 바뀐 변화, id가 없거나 겹치는 항목, 바뀐 항목이 창 전체인 경우.
- 휴대폰(`lib/body-delta.ts`의 `resolveBody`)은 가진 상세의 `entries`에 delta를 얹는다: 같은 id는 그 자리에서 바꾸고 새 id는 뒤에 붙인 뒤 최신 `count`개만 남긴다. 결과의 개수와 `idsHash`가 `count`·`hash`와 같아야 하고, 아니거나 delta의 `since`가 가진 창이 아니면 곧바로 `bodySince=`(빈 값)로 전체를 다시 받는다. 받은 전체가 `body`와 맞지 않으면 그 `body`를 버려 다음에 빈 값으로 묻는다.
- 세션 `revision`과 롱 폴, 알림, 그 재료(MC-49의 대기열 digest 포함)는 바뀌지 않는다. `bodySince`는 `entries`만 줄인다.
- 구버전 휴대폰(또는 `bodySince`를 보내지 않는 요청, 푸시 처리의 상세 읽기)은 `body`가 없는 지금 그대로의 답을 받는다(C# 호스트와 같은 답, `phone_parity.rs`). 신버전 휴대폰 ↔ 구버전 호스트는 capability가 없으니 묻지 않는다.
- 같은 규칙이 원격 미러 상세에도 있다(`docs/remote-workspaces.md` "기록 증분").

### 실행 동작 시작·멈춤 (MC-44, `"runActions"`)

`/m1/info`에 `"runActions"`가 있는 호스트(Rust 호스트, Mac·Windows)에서만 worktree 막대의 실행 동작 칩 옆에 **시작**·**멈춤**이 보인다. 없으면 칩은 예전처럼 실행 중인 것만, 누르면 주소 복사다.

- **무엇을 시작하나**: 그 창 worktree의 실행 폴더가 읽는 `.mighty.yaml`(없으면 워크스페이스의 `.mighty.local.yaml`, 작업 창과 같은 읽기)의 `run:` 이름뿐이다. 그 설정이 이 컴퓨터에서 **신뢰 승인**된 동안에만(`repo_tasks::is_config_approved`, 내용 해시 단위) 요약의 `runActions`에 이름이 실리고 시작된다. 휴대폰은 명령을 보내지 않고 이름만 보낸다. 호스트는 승인을 먼저 보고(승인 전이면 이름을 보기도 전에 403), 그 다음 이름을 찾는다(없으면 404). 승인·승인 취소·설정 변경은 데스크톱에서만 한다.
- **어떻게**: 데스크톱 작업 창의 실행 동작과 같은 `start_managed_task`다(포트 블록·worktree 값·`worktree.env`, `concurrent: false`면 다른 worktree의 같은 동작을 먼저 멈춤, 같은 폴더에서 이미 실행 중이면 409). 시작·멈춤마다 그 창 기록에 한 줄(`phone.runAction.started`·`stopped`)을 남겨 휴대폰이 무엇을 돌렸는지 데스크톱에서도 보이게 한다. 멈춤은 그 worktree에서 실행 중인 그 이름을 멈추며, 승인이 그 뒤 취소됐어도 멈출 수는 있다(돌고 있는 것을 끄는 쪽은 막지 않는다).
- **어디서 안 되나**: worktree가 없는 창, SSH·원격 워크스페이스(실행 동작이 그곳에서 돌지 않는다, MC-47)는 409 `phone.runAction.notHere`이고 `runActions`도 싣지 않는다.
- **리비전**: 이름 목록은 창 요약의 `worktree.runActions`라서, 목록이나 실행 상태·주소가 바뀌면 그 창의 리비전이 오른다. 호스트는 설정 파일을 요약마다 읽지 않고 10초에 한 번까지 창 스레드 밖에서 읽어 두며, 읽은 이름이 바뀌면 휴대폰에 알린다(`repo_tasks::phone_startable`).
- **권한 규칙을 고른 근거**: 휴대폰에는 원격 데스크톱(미러)의 "원격에서 전체 권한·명령 실행 허용" 같은 전환이 없다. 페어링된 휴대폰은 그 컴퓨터 주인의 기기로 다뤄지고, 이미 에이전트에 요청을 보내고(전체 권한 모드의 창 포함) 권한 요청을 허용하고 병합·버리기를 한다. MC-49의 "전체 권한 전환을 기다림"은 미러(다른 컴퓨터)의 대기열 고치기에만 있는 규칙이고, 휴대폰의 `queue/{id}/edit` 라우트에는 없다. 그래서 실행 동작도 새 전환을 만들지 않고, 대신 **데스크톱에서 승인한 `.mighty.yaml`의 이름만** 받는 것을 경계로 삼는다. 임의 명령은 이 라우트로 실행할 수 없고, 승인되지 않은 설정의 이름은 403이다.

**개발 서버 열기(`privateUrl`).** 실행 동작의 주소는 보통 `http://localhost:41010/`이라 휴대폰이 열 수 없다. 호스트는 이 컴퓨터에 Tailscale 주소(100.64.0.0/10, `fd7a:115c:a1e0::/48`; `remote::RemoteApp::tailscale`)가 있고 그 주소의 같은 포트에 TCP로 닿을 때(서버가 `0.0.0.0`이나 그 주소에서 듣고 있을 때, 300 ms 안에)만 `privateUrl`(`http://100.x.y.z:41010/…`, 경로 유지)을 싣는다. 주소가 이 컴퓨터 자신(`localhost`·`127.0.0.1`·`0.0.0.0`·`[::1]`·`[::]`)을 가리키는 `http://`일 때만 바꾸고, 확인은 10초에 한 번까지 창 스레드 밖에서 한다. 라우터는 Tailscale 주소에 포트가 있는 `http://`가 아니면 버리고(`router::private_web_address`), 휴대폰도 같은 검사를 한 뒤에만 연다(`isPrivateWebAddress`). 휴대폰은 칩을 누르면 그 주소를 브라우저로 연다. 휴대폰이 같은 tailnet에 있어야 열린다(아니면 브라우저가 닿지 못한다). `privateUrl`이 없으면 예전처럼 `localhost` 주소를 복사한다. 이 앱은 개발 서버의 듣는 주소를 바꾸지 않고, 포트를 열거나 방화벽 규칙을 만들지 않으며, 공개 인터넷으로 내보내는 방법은 만들지 않는다.

**릴레이 프록시(검토만, 구현 안 함).** 휴대폰 → 릴레이 → 호스트로 HTTP를 실어 개발 서버를 보여 주는 방법을 검토했다. 하지 않은 이유:

- 보안: 개발 서버는 인증이 없고 디버그 엔드포인트·소스맵·환경 값을 내보내는 일이 흔하다. 릴레이를 통하면 주인의 휴대폰 말고도 페어링 키를 가진 누구든(도난된 휴대폰, 새어 나간 키) 집 안 개발 서버에 닿는다. 프록시는 쿠키·`Host`·CORS·웹소켓(HMR)을 다시 써야 하고, 그 과정에서 같은 출처 정책을 깨거나 SSRF(블록 밖 포트·다른 호스트) 통로가 되기 쉽다. 막으려면 포트 블록 검사, 응답 크기·시간 한도, 헤더 정리, 웹소켓 중계가 모두 필요하다.
- 비용: 릴레이는 Cloudflare Workers의 프레임 하나 1 MiB(relay.md)로 요청·응답을 나르는 구조라 번들된 JS·이미지·HMR 스트림을 나르면 요청 수와 전송량이 크게 늘고(Workers 요청·Durable Object 시간·전송 요금), 휴대폰 메시지 지연도 늘어난다. 종단 간 암호화를 지키려면 브라우저가 아닌 앱 안 웹뷰에서 풀어야 해서 휴대폰 쪽 구현도 커진다.
- 그래서 지금은 Tailscale처럼 이미 사람이 꾸린 사설망에서 서버가 스스로 듣고 있을 때만 그 주소를 알려 주는 데서 멈춘다. 프록시를 만든다면 포트 블록 안·`localhost`만, 실행 중인 실행 동작의 포트만, 휴대폰 하나당 동시 요청 한도, 응답 크기 한도, 데스크톱의 명시적 켜기 스위치가 최소 조건이다.

### 봇 (MC-107, `"bots"`)

`/m1/info`에 `"bots"`가 있는 호스트(Rust 호스트, Mac·Windows)에서만 휴대폰의 **봇** 탭이 내용을 읽는다. 없으면 그 호스트 자리에 "데스크톱 앱을 업데이트하면 봇을 볼 수 있습니다"(`phone.bots.update`)가 보이고, 옛 휴대폰은 새 필드를 모른 채 그대로 동작한다.

- **리비전**: `/m1/state`에 `botsRevision`(정수)이 붙는다. 호스트는 봇 목록·상태·지침 유무·일 이름, 리포트(개수·최신·읽음 수), 승인 대기 id로 만든 다이제스트(`PhoneDesk::bots_digest`)가 바뀌면 이 값과 목록 리비전을 함께 올려, 기다리던 목록 폴이 깨고 휴대폰이 `GET /m1/bots`를 다시 읽는다. 다음 실행 시각은 다이제스트에 넣지 않는다(실행이나 일 변경이 다른 값을 바꾼다).
- **봇** (`bots[]`, 데스크톱 사이드바 순서): `id`(창 id), `handle`, `kind`(`independent` \| `workspace`), `workspace?`, `workspaceId?`, `state`(`needsYou` \| `working` \| `idle` \| `asleep`, 데스크톱 `botTab.ts` `botState`와 같은 순서: 창 표시·대기 중인 권한·대기 상태 → 실행 중 → 자는 중 → 대기), `detail?`(기다리거나 일할 때 데스크톱 줄의 말), `title?`(창 제목), `asleep`, `jobs`, `jobNames[]`, `nextRun?`(RFC 3339), `report?`(`{ id, status, summary, at, unread }`). 휴대폰은 `groupByKind`·`statusLine`을 TypeScript로 옮겨(`mobile/src/lib/bots.ts`) 독립 봇 → 워크스페이스 봇, 묶음 안은 상태 순으로 그린다.
- **리포트** (`reports[]`, 최신부터 50개): `id`, `handle`, `pane?`, `status`(`ok` \| `report` \| `needs` \| `failed`), `summary`, `items[]`(`{ text, url? }`), `at`, `job?`, `reason?`, `eventUrl?`, `costUsd?`, `seconds?`, `read`, `unread`, `repeat`, `rerun?`. 링크는 http(s)만 싣고, 실행 기록 id·다이어그램 실행·👍/👎·파일 경로는 보내지 않는다.
- **승인 대기** (`approvals[]`, 오래된 것부터): `id`, `rule`(트리거 이름), `workspace?`, `type`, `subject`, `title?`, `url?`(http(s)만), `what`, `at`. 이벤트 수신함 id·작업 키는 보내지 않는다.
- **워크스페이스 제한**: 휴대폰에서 볼 워크스페이스를 공유한 것만으로 정했으면 그 워크스페이스에 창이 있는 봇, 그 봇들의 리포트, 그 워크스페이스 트리거의 승인만 보인다. 동작은 휴대폰이 보는 것에만 닿는다(그 밖은 404).
- **안전**: 지금 실행·다시 실행·승인 실행은 기기 id 이전에 페어링한 휴대폰(`identity_file::LEGACY`)에 403 `legacyClient`(앱 업데이트와 같은 규칙)이고, 건너뛰기·읽음·재우기는 허용한다. 승인 대기 푸시(`permission`, 세션 id `bot-approval`)에는 버튼이 없어 잠금 화면에서 승인되지 않고, 누르면 앱의 봇 탭이 열린다. 앱 안의 **실행**은 무엇을 어디서 실행하는지 한 번 더 묻는다.
- **푸시**: 창 없는 봇 리포트(⚠️·❌) 푸시는 세션 id `bot-report`로 오고 봇 알림을 연다. 예전에는 세션 id가 비어 휴대폰이 버렸다. 그 전 휴대폰 앱은 이 두 푸시를 열면 "창을 찾을 수 없음"을 본다.

### 요청을 보낸 곳 (MC-523)

`entries[]`의 요청 항목과 `mighty.runs[]`에는 `source: { kind, name? }`가 올 수 있다. `kind`는 `desktop`(그 컴퓨터의 앱), `phone`, `web`, `computer`(연결한 다른 컴퓨터), `cli`, `messenger`, `bot`, `automation`, `loop`, `agent` 가운데 하나이고 `name`은 기기나 봇의 이름이다(한 줄, 64자까지, 제어·방향 문자 없음). 호스트가 인증된 연결의 기기 이름으로 정하며, 휴대폰이 본문에 보낸 `source`는 쓰지 않는다. 대기열을 거친 요청도 처음 보낸 곳을 유지하고, 세션 기록에 함께 저장한다. Tailscale 키나 SSH로 연결한 컴퓨터는 기기 이름을 알 수 없어 `name`이 없다. 0.8.11 이전 요청과 알림 실행에는 `source`가 없으며, 휴대폰은 모르는 `kind`를 표시하지 않는다.

### 새 브라우저 허용 (MC-393, `"webApproval"`)

웹 클라이언트의 새 브라우저는 컴퓨터의 허용 창이나 페어링된 휴대폰에서 한 번 허용한다([web-client.md](web-client.md)의 "브라우저 허용"). `/m1/info`에 `"webApproval"`이 있는 호스트에만 휴대폰이 묻는다.

- **목록**: `approvals[]`는 `id`(물을 때마다 새로 만드는 무작위 값. 기기 id나 이름이 아니다), `name`(브라우저가 스스로 알린 이름), `secondsLeft`, `access`(`{ read, execute, respond, settings }`), `workspaces[]`(`{ name, path }`), `bots[]`(핸들)이다. 기기 id와 키는 보내지 않는다.
- **답**: 컴퓨터의 창과 휴대폰 가운데 먼저 한 답만 유효하다. 200은 답이 도착했다는 뜻이 아니라 컴퓨터가 그 답대로 처리했다는 뜻이다. 휴대폰은 범위를 바꿀 수 없다.
- **누가**: 휴대폰만. 브라우저(`role=web`)와 페어링된 컴퓨터는 목록도 답도 거절된다. 기기 id 이전에 페어링한 휴대폰은 403 `legacyClient`다. 휴대폰에서 볼 워크스페이스를 공유한 것만으로 정했으면, 허용 범위가 모두 그 안에 있는 요청만 보이고 답할 수 있다.
- **일회용 웹 정보**로 온 브라우저는 목록에 나오지 않는다. 컴퓨터에서만 허용한다.
- **자동 허용**(MC-521)이 켜진 컴퓨터는 묻지 않으므로 목록도 푸시도 없다. 컴퓨터에서 해제한 브라우저만 다시 묻는다.
- **알리는 방법**: 요청이 생기거나 없어지면 릴레이 연결의 `notify`가 `scope: "webApprovals"`로 오고 `/m1/state`의 `webApprovalsRevision`이 오른다. 휴대폰은 그때와 다시 연결됐을 때만 읽는다. 웹이 꺼진 호스트는 `webApprovalsRevision`이 없고 두 라우트가 404다.
- **푸시**: 종류 `permission`, 세션 id `web-approval`, 버튼 없음. 키·기기 id·브라우저 이름은 싣지 않는다. 누르면 카드가 열린다. 같은 브라우저가 되풀이해 물어도 10분에 6개까지만 보낸다. 예전 휴대폰 앱은 이 푸시를 받지만 열면 "창을 찾을 수 없음"을 본다. 이때는 컴퓨터에서 허용한다.
- **카드**: 버튼은 늘 보이고 나머지만 스크롤된다. 허용은 카드가 화면에 1초 동안 보인 뒤에 눌린다. 카드를 닫는 것은 답이 아니며, 기다리는 동안 알림 탭에 남는다.

### Antigravity 권한 카드

Antigravity 창(`provider: "gemini"`)은 agy를 헤드리스(`agy -p`)로 돌리므로 실행 도중 권한을 물을 수 없다. agy는 자기 검토 모드가 물었을 작업(명령 실행, 파일 쓰기 등)을 거절하고 턴을 이어 간 뒤, 끝에 무엇을 거절했는지 알린다. 호스트는 그 턴이 끝나면 Claude 권한 카드와 같은 경로로 묻는다: 권한 모드와 상관없이(기본 '수동'도) 거절된 작업이 하나라도 있으면 카드 하나가 생긴다. **Claude와 다른 점**: Claude는 실행 전에 멈추고 답을 기다리지만, Antigravity는 그 턴을 끝낸 뒤 묻고, 허용하면 같은 대화에서 이어서 진행한다.

**카드 (`MobileSessionDetail.permissions`의 한 항목)** — Mac과 Windows 호스트가 모두 같은 계약으로 싣는다(Windows `AntigravityPermissions.cs`·`DesktopService.Antigravity.cs`).

```
MobilePermission {
  id: "agy-<uuid>", runId,              // runId는 거절된 실행의 id
  toolName: "AntigravityPermission",
  title,                                // antigravity.permission.title ("Antigravity가 이 작업을 허용해 달라고 합니다")
  fields: [{ label, value }],           // 작업마다 하나: label은 종류 이름(명령·주소·파일·작업), value는 target 또는 displayName
  summary,                              // target(없으면 displayName)들을 ", "로 이은 것
  canAllow,                             // rule이 있는 작업이 하나라도 있으면 true
  receivedAt,
  antigravity: { actions: [MobileAntigravityAction] }
}
MobileAntigravityAction {
  kind: "command" | "url" | "file" | "other",   // 모르는 값은 "other"로 읽는다
  action,                               // agy의 권한 이름: "command", "write_file", "read_file", "read_url", "execute_url", "mcp", … (규칙이 없으면 도구 이름)
  displayName,                          // agy의 이름("RunCommand", "WriteFile"); 모르면 도구 이름
  target?,                              // 명령 전체, 도메인, 경로. agy가 말하지 않았으면 없음
  rule?,                                // 이 작업을 허용하는 permissions.allow 규칙(agy에서는 접두어). 없으면 규칙으로 허용할 수 없는 작업 — 카드는 "권한 모드를 바꾸세요"(antigravity.permission.noRule)를 보인다
  onceOnly?                             // true: 이 규칙은 이번만 허용할 수 있다(아래). 카드는 항상 허용을 보이지 않고 그 이유(antigravity.permission.onceOnly)를 보인다. 아니면 없음
}
```

- 규칙: 명령은 `command(<명령 전체>)`, 그 밖에는 agy가 거절 문구에 쓴 그대로(`user denied permission for write_file(/private/tmp/a.txt)` → `write_file(/private/tmp/a.txt)`)이되 그 도구의 권한 이름일 때만이다(닫힌 대응: `run_command`→`command`, `write_file`·`write_to_file`·`replace_file_content`·`multi_replace_file_content`·`sed_file`·`notebook_edit`→`write_file`, `view_file`·`read_file`·`list_dir`→`read_file`, `read_url_content`→`read_url`; 그 밖의 도구는 규칙 없음). 규칙은 `이름(…)` 꼴, 4 KiB 이하, 줄바꿈·NUL 없음(`AntigravityAllowGrant.validRule`).
- **규칙은 접두어다**(agy 1.4.5 조사): `command(echo hi)`는 `echo hi there`처럼 **그 글자로 시작하는 모든 명령**을 허용하고(`echo hithere`는 아님), `write_file(<폴더>)`는 그 폴더 안의 모든 파일을, `command(*)`는 모든 명령을 허용한다. 카드는 명령 규칙 아래에 "이 글자로 시작하는 모든 명령을 허용"(`antigravity.permission.ruleCommand`)이라고 적는다.
- **이번만 허용도 전역이다**: agy에는 워크스페이스별 규칙 파일이 없어(조사 결과) 임시 규칙도 전역 설정에 들어간다. 그 규칙이 있는 동안에는 **이 컴퓨터의 모든 Antigravity 실행**(다른 창, 다른 워크스페이스, 터미널의 agy)에 적용된다. 카드의 안내(`antigravity.permission.scopeNote`)가 이를 말한다.
- **규칙이 없는 작업**(카드는 거절과 권한 모드 안내만): 명령에 `(`·`)`·`*`·줄바꿈·NUL이 있으면, 인수가 비었거나 `/`·`~`·`*`·드라이브 루트(`C:\`)이면, 닫힌 대응 밖의 도구이거나 거절 문구의 규칙 이름이 도구의 권한과 다르면, 규칙을 말하지 않은 거절이면. 파일 규칙(`write_file`·`read_file`)은 절대 경로여야 하고, 그 경로가 agy 자신의 설정 폴더(`~/.gemini`, Windows `%USERPROFILE%\.gemini`)나 앱 데이터 폴더(장부가 있는 곳: Mac `~/Library/Application Support/MightyCode`, Windows 앱 데이터 폴더) 안이거나 같거나 그 위(홈 폴더, `/Users`, 드라이브 루트 등)이면 규칙이 없다(대소문자 무시, `/`·`\` 같게, `.`·`..` 정리, 심볼릭 링크를 푼 경로도 본다). 거기에 항상 허용 규칙이 있으면 agy가 자기 권한이나 앱의 장부를 고칠 수 있기 때문이다. 설정 파일을 고치는 쪽(규칙 보관)도 자기 설정 폴더와 장부 폴더로 다시 막는다.
- **이번만 허용할 수 있는 명령**(`onceOnly: true`, 항상 허용 없음): `;` `&` `|` `>` `<` 백틱 `$(`가 있거나, 닫힌 파괴적 명령 목록(`rm`, `rmdir`, `unlink`, `shred`, `dd`, `mkfs…`, `sudo`, `su`, `doas`, `kill`, `killall`, `pkill`, `shutdown`, `reboot`, `halt`, `poweroff`, `eval`, `del`, `erase`, `rd`, `format`, `Remove-Item`, `taskkill`, `Stop-Process`, `Stop-Computer`, `Restart-Computer`, 재귀 `chmod`/`chown`, `git push --force|-f|+refspec`, `git reset --hard`, `git clean`, `find … -delete`)에 드는 것, 셸·인터프리터(`bash`, `sh`, `zsh`, `pwsh`, `powershell`, `cmd`, `python`, `node`, `ruby`, `perl`, `php`, `lua`, `osascript`, `py`, `awk`, `gawk` 등)를 홀로, 스크립트 없이 옵션만으로(`bash -l`, `python3 -u`; 버전·도움말 옵션만이면 제외), 또는 코드를 바로 넘기는 플래그(`-c`, `-e`, `-p`, `-r`, `--eval`, `-Command`, `-EncodedCommand`, `/c` 등)로 실행하는 명령과 다른 명령을 실행하는 래퍼(`env`, `xargs`, `nohup`, `time`, `timeout`, `nice`, `watch`, `exec`, `source`, `.`, `npx`, `bunx`, `uvx`, `pipx`, `command`, `builtin`, `caffeinate`, `arch`, `stdbuf`, `wsl`, `setsid`, `script`; `awk`·`gawk`는 첫 인수가 프로그램이라 무엇이 오든; 앞의 `VAR=x`·`env VAR=x`와 빈 따옴표 낱말은 건너뛰고 첫 낱말로 보며, `VAR=x`만 있는 명령도 여기 든다), 그리고 `.gemini`를 언급하는 명령(읽기만 해도). 각 항목의 `onceOnlyReason`이 그 이유(`risky`·`interpreter`·`agyFolder`, 이 순서로 판정)를 알리고 카드의 문구(`antigravity.permission.onceOnly`·`onceOnlyInterpreter`·`onceOnlyAgyFolder`)를 고른다. 이유를 모르는 휴대폰·이유를 보내지 않는 호스트는 `risky` 문구를 쓴다. 목록은 `AntigravityRuleSafety`(Mac `MightyCore`, Windows `AntigravityPermissions.cs`)와 공유 고정 파일의 `rules`가 같다.
- 단계의 거절은 턴 결과의 `denied_actions`에 그 권한이 실렸을 때만 센다. `denied_actions`에만 있고 어느 단계에도 없던 것은 규칙 없는 항목으로 남는다.
- `MobileSessionSummary.pendingPermissions`는 카드를 하나로 센다. 카드가 있는 창은 보통 실행 중이 아니다(`status`가 `completed` 등).
- 카드는 답할 때까지, 또는 그 창의 **다음** 실행이 끝날 때까지 남는다. 다음 실행이 거절을 남기면 그 카드가 자리를 잇고, 남기지 않으면 카드가 사라진다.
- 같은 턴에 대화에 짧은 안내 줄 하나(`run.notice.antigravityAsked`, `kind: "system"`)가 남는다. 이 줄은 카드를 모르는 휴대폰에도 보인다.

**답 — `POST /m1/sessions/{id}/permission`** (`{ requestId, runId, allow, always? }`, 응답은 Claude 카드와 같다. 호스트가 처리한다)

| 본문 | 버튼 | 호스트가 하는 일 |
|---|---|---|
| `allow: false` | 거절 | 카드를 닫는다. 아무것도 실행하지 않는다 |
| `allow: true` | 이번만 허용 | 카드의 규칙을 그 호스트의 agy 설정 `permissions.allow`에 넣고, 같은 대화(창의 `resumeId`)로 이어 보내는 글(`antigravity.permission.continue`: 허용한 작업을 적은 짧은 문장)을 보낸다. 그 실행이 끝나면(성공·실패·중지·앱 종료 모두) 앱이 넣은 규칙만 지운다 |
| `allow: true, always: true` | 항상 허용 | 같은 규칙을 넣고 지우지 않는다. 이어 보내기는 같다. `onceOnly` 규칙이 있는 카드에는 409(`remote.error.antigravityOnceOnly`) |

- 이어 보내는 글은 데스크톱 입력창의 규칙을 따른다: 창이 실행 중이거나 업데이트가 붙잡고 있으면 대기열에 들어가고(규칙은 그 실행이 시작될 때 들어간다), 아니면 바로 시작한다. 휴대폰은 결과를 대기열·대화로 본다.
- 오류: `requestId`·`runId`가 식별자 꼴이 아니면 400(`remote.error.badPermissionId`, Mac과 Windows 호스트 모두). `always: true`에 `allow: false`는 400(`remote.error.alwaysNeedsAllow`). `always: true`를 Antigravity 카드가 아닌 요청에 보내면 409(`remote.error.notAntigravityPermission`). 카드가 이미 없거나 `requestId`·`runId`가 맞지 않으면 409(`remote.error.notPendingPermission`). `canAllow: false`인 카드의 허용은 409(`antigravity.permission.noRule`). 이번만 허용할 수 있는 규칙이 있는 카드의 항상 허용은 409(`remote.error.antigravityOnceOnly`). 설정 파일을 고칠 수 없으면(없는 폴더, 읽을 수 없음, JSON이 아님, `permissions`가 객체가 아님, `permissions.allow`가 배열이 아님, 저장 실패) 409에 그 이유(`antigravity.settings.error.*`)를 싣고, 카드는 남아 같은 이유를 보이며 아무것도 실행하지 않는다.
- **설정 파일**: `~/.gemini/antigravity-cli/settings.json`(Windows는 사용자 폴더의 `.gemini\antigravity-cli\settings.json`). `permissions.allow` 배열만 바꾸고 다른 키·순서·값·공백은 한 바이트도 바꾸지 않는다(규칙은 목록 끝에 그 목록의 모양대로 붙고, 지울 때는 붙인 것만 그대로 뺀다). 이미 있던 규칙은 더하지 않고, 지우지도 않는다. 옆에 임시 파일을 써서 이름을 바꿔 덮는다(권한·심볼릭 링크 유지). 파일이 없고 폴더가 있으면 그 규칙만 담은 파일을 만든다. 같은 규칙을 여러 창이 잠깐 쓰면 마지막 사용이 끝날 때 지운다. 앱이 잠깐 넣은 규칙은 앱 데이터 폴더의 `antigravity-temporary-rules.json`(장부)에 먼저 적어 두고, 지운 것이 확인될 때까지 장부에 둔다: 지우기가 실패하면(Windows에서 agy가 파일을 열고 있어 바꾸지 못할 때 등) 잠깐씩 늘려 가며 다시 하고, 그래도 남으면 다음 허용·해제와 다음 실행 때 다시 지운다. 지운 뒤 몇 초 있다 한 번 더 보고, 실행 중인 agy가 예전 내용을 다시 써 규칙이 돌아왔으면 또 지운다. 앱이 만든 `"permissions": {"allow": []}`나 `"allow": []`는 비면 지우고, 앱이 만든 파일이 비면(`{}`) 파일도 지운다. 줄바꿈이 CRLF인 파일에는 CRLF로 넣는다. 끊긴 심볼릭 링크는 새 파일로 바꾸지 않고 거절하고(`antigravity.settings.error.unreadable`), UTF-8 BOM으로 시작하는 파일은 JSON이 아닌 것으로 거절한다(`notJSON`). 앱을 끝내는 중에는 규칙을 더하지 않는다.
- **구버전 휴대폰**은 `antigravity`를 모르고 이 카드를 보통 권한 카드(제목·필드·허용/거부)로 보인다. 허용은 이번만 허용, 거부는 거절로 처리된다. **이 카드를 모르는 구버전 호스트**(카드 이전의 Mac·Windows 앱)는 이 카드를 싣지 않고, 대화에 거절 안내 줄(`run.notice.antigravityDenied`)만 남긴다.
- **원격 워크스페이스 창**(데스크톱이 다른 컴퓨터에 붙여 쓰는 창, 휴대폰 목록에는 없다)은 그 창을 실행하는 호스트가 규칙을 처리한다: 호스트 실행의 이벤트 `antigravityPermission`(`RunEvent.antigravityPermission`, 위 카드와 같은 actions)이 클라이언트 창에 카드를 띄우고, 허용하면 클라이언트가 이어 보내는 `POST /v2/runs`에 `antigravityGrant: { requestId, rules, temporary }`를 실어 보낸다. 호스트는 자기가 알린 카드(하루 안, 최근 128개)의 규칙만 받고 그 밖은 403(`remote.host.error.antigravityRules`)이다. 카드의 규칙은 **한 번만** 쓸 수 있다: 처음 받아들인 허용이 호스트의 목록에서 그 카드를 지우므로 같은 카드로 다시 보내면 403이다(규칙을 넣지 못해 실패한 허용은 쓰지 않은 것으로 친다). `temporary: false`(항상 허용)는 호스트의 '원격에서 전체 권한·명령 실행 허용'이 켜져 있을 때만 받고, 아니면 403(`remote.host.error.antigravityAlways`)이다. 켜져 있어도 이번만 허용할 수 있는 규칙이면 409(`remote.error.antigravityOnceOnly`). 클라이언트는 호스트의 카드에 규칙 안전 검사가 거절하는 규칙(`command(*)` 등)이 있으면 그 이벤트를 받지 않는다. 규칙을 넣지 못하면 409로 그 이유를 보낸다. 이 이벤트를 모르는 구버전 클라이언트는 그 이벤트만 빼고 `remote.run.notice.skipped` 줄을 남긴다.
- 와이어 표본과 agy 스트림(agy 1.4.4·1.4.5에서 녹화)·규칙 판정(`rules`)·도구 대응(`tools`)·설정 편집의 바이트 단위 기대값: `native/contracts/fixtures/antigravity-permissions.json`. Mac 구현은 `MightyCore/AntigravityPermissions.swift`(파서·카드 수명·설정 편집·규칙 보관), `MightyCode/AppStore+AntigravityPermissions.swift`(버튼·이어 보내기), `MightyCode/ToolPermissionBar.swift`(카드).

### 푸시 알림 (push)

호스트(Mac이 기준, Windows는 같은 규칙)가 일이 끝났거나 사람이 필요할 때 안드로이드 휴대폰에 알린다. 릴레이 쪽 HTTP 라우트(핸들 등록·전송, 상태 코드, 한도)는 [relay.md](relay.md)의 "푸시 알림"이고, 이 절은 호스트와 휴대폰의 약속이다. 호스트는 `"push"` 기능을 알릴 때만 이 절을 따른다.

**핸들.** 휴대폰은 FCM 토큰을 **페어링마다** 그 페어링의 릴레이(`POST /push/v1/handles`)에 등록해 핸들과 비밀을 받고, 핸들만 그 호스트에게 `POST /m1/push/register`로 준다(비밀은 휴대폰만 갖는다). 호스트마다 다른 핸들이라 두 호스트가 서로의 휴대폰을 알아볼 수 없다. 함께 주는 `kinds`는 휴대폰이 켠 종류(`completed` `failed` `permission` `question` `plan` `signin`)이고, 모두 끈 휴대폰은 빈 배열을 준다. 호스트는 기기 목록의 그 기기 줄에 `push: { handle, kinds, updatedAt }`로 둔다(Mac `devices.json`, Windows `mobile-identity.json`). 기기를 해제하거나 키를 다시 만들면 기기 줄과 함께 지워지고, 그 휴대폰이 보고 있던 세션 기록(아래 `viewing`)도 지워진다. 호스트는 핸들만 알고 FCM 토큰은 모른다. 휴대폰은 FCM 토큰이 바뀌면 릴레이의 핸들을 갱신하고(`PUT`), 토큰이 그대로여도 호스트에 다시 줄 때 하루에 한 번은 같은 `PUT`으로 릴레이가 그 핸들을 아직 아는지 확인한다(204면 그대로 두고 릴레이의 사용 시각도 새로워진다). 릴레이가 핸들을 잊었으면(404: 저장소 초기화, 120일 미사용 정리, 자리 비우기) 새로 만들어 호스트에 다시 준다. 릴레이에 닿지 못하면 가진 핸들을 그대로 주고 다음 동기화에서 다시 묻는다. 페어링을 지우면 릴레이의 핸들도 지운다(`DELETE`, 기다리지 않는다). 호스트는 다음 전송에서 404를 받고 자기 기록을 지운다. `/m1/push/unregister`는 휴대폰이 호스트에게 핸들을 거두게 하는 라우트이고 지금 앱은 쓰지 않는다. 기기 토큰이 없는 기기(구버전 앱 묶음)는 봉인 키를 만들 수 없어 409이고, 휴대폰은 그 호스트를 푸시 없음으로 둔다.

**봉인.** 푸시는 호스트가 그 휴대폰 하나만 열 수 있게 봉인한 뒤 릴레이에 맡긴다. 릴레이와 Google은 내용을 읽을 수 없다.
- `key = HKDF-SHA256(ikm = SHA-256(UTF-8 기기 토큰)의 32바이트, salt = UTF-8 clientId, info = "mighty-push-v1", 길이 32)`. ikm은 다이제스트의 **원시 32바이트**이지 64자 16진수 글자가 아니다. 호스트는 기기 줄의 `tokenHash`(16진수)를 풀어 같은 32바이트를 얻고 `clientId`는 기기 id다. 릴레이 연결과 Tailscale 직접 연결이 같은 기기 토큰으로 인증하므로 키도 같다.
- 봉투는 `base64url(0x01 ‖ nonce 12바이트 ‖ ChaCha20-Poly1305 암호문 ‖ 태그 16바이트)`(패딩 없음)이다. AAD는 `"mighty-push-v1:" + handle`이라 다른 핸들 아래에서는 열리지 않는다. 평문은 2048바이트 이하, 봉투는 3072자 이하다.
- 고정 파일 `native/contracts/fixtures/push.json`(키, 봉투, 변조한 봉투, 계획 단계)을 세 구현(Mac `MobilePush.swift`, Windows `MobilePush.cs`, 휴대폰 `mobile/src/lib/push/seal.ts`)이 함께 지킨다. 자세한 칸은 `native/contracts/README.md`의 "Push notifications".
- 호스트의 기기 목록 파일(소유자만 읽는다)을 읽을 수 있는 사람은 그 기기의 푸시를 열 수 있다.

**평문.**

```
MobilePushMessage {
  v: 1, id,                       // "request:<runId>:<requestId>" | "run:<sessionId>:<n>:completed|failed" | "signin:<sessionId>:<n>"
  kind: "completed" | "failed" | "permission" | "question" | "plan" | "signin",
  hostId, hostName, workspace, title, summary, sessionId,   // hostName·workspace·title 80자, summary 200자(유니코드 스칼라), summary는 한 줄
  permission?: { requestId, runId, buttons: "claude" | "antigravity" | "antigravityOnce" | "none" },  // kind가 permission일 때만
  ask?: { requestId, runId, options: [..], count },  // kind가 question이고 선택지 하나를 고르는 질문 하나일 때만(MC-569)
  changes?: { count, files: [..] }, // kind가 completed·failed이고 바뀐 파일을 알 때만(MC-284)
  widget?: { ..GlanceUsage, tasks, waiting, rows? },  // 홈 화면 위젯의 요약(MC-433·567), 자리가 남을 때만
  at                              // ISO 8601 UTC, 초 단위
}
```

인코딩한 평문이 2048바이트를 넘으면(제어 문자는 6바이트로 이스케이프된다) `changes`와 `ask`를 빼고, 그래도 넘으면 `summary`를 비워 보내고, 비워도 넘으면 그 푸시를 건너뛴다(로그에는 id만).

**`widget`(MC-433).** 앱이 닫혀 있어도 휴대폰의 홈 화면 위젯이 따라오도록, 모든 알림과 진행 알림(`progress`)에 이 컴퓨터의 요약을 싣는다. 메시지와 함께 봉인되므로 릴레이는 읽지 못한다.
- 내용은 그 휴대폰이 `GET /m1/glance`로 받는 것과 같다(휴대폰에서 볼 워크스페이스, 한도는 휴대폰에 공유할 때만): `version`, `day`, `timeZone`, `todayUntil`, `measuredAt`, 비용이 큰 순서의 `models`, `quotaState`, `quotas`(5시간 한도 중 가장 많이 쓴 것, 그다음 다른 제공자 것 순), `weekCostUsd`. 여기에 그 워크스페이스의 에이전트 창 가운데 실행 중이거나 사람을 기다리는 수 `tasks`와 그중 기다리는 수 `waiting`을 더한다. 작업 이름이나 요청 내용은 싣지 않는다.
- `rows`(MC-567)는 그 작업들을 최대 8개까지 `[종류, id, 기다림]`으로 적은 것이다. 종류는 `s`(대화)·`b`(봇)·`l`(루프), 기다림은 1 또는 0이고 기다리는 것이 앞에 온다. 그 창에 계획이 있으면 뒤에 지금 단계(1부터)와 단계 수를 더해 `[종류, id, 기다림, 단계, 단계 수]`로 적는다(MC-570, 구버전 휴대폰은 앞의 셋만 읽는다). 이름은 여기에도 싣지 않는다. 휴대폰은 id로 앱이 쓰는 것과 같은 위젯 링크를 만들고, 이름 표시를 켰을 때만 스스로 읽어 둔 이름을 붙인다.
- 메시지 자신의 글이 먼저다. 위의 규칙으로 줄인 평문에 모델 6개·한도 4개·작업 8개짜리를 넣어 2048바이트를 넘으면 2개·2개·5개짜리를, 그다음 작업 없이 2개·2개짜리를 넣고, 그래도 넘으면 싣지 않는다. 알림은 보낼 때마다 새로 읽고, 진행 알림은 30초 안에 읽은 것을 다시 쓴다.
- 휴대폰(`mobile/src/lib/glance/push-widget.ts`)은 글랜스와 같은 검사를 하고 컴퓨터마다 키체인에 둔다. 앱이 백그라운드이면 15분 안에 받은 컴퓨터들의 요약을 앱처럼 합쳐 위젯을 다시 그린다(그 컴퓨터들만 연결된 것으로 센다). 작업 행도 컴퓨터마다 함께 둔다. `rows`가 없는 푸시(0.8.14까지의 컴퓨터, 자리가 모자란 메시지)는 15분 안에 읽은 행을 수가 그대로일 때만 남기고, 아니면 위젯은 작업 수만 적는다. 열린 앱이 읽은 요약도 같은 곳에 두므로 한 컴퓨터의 푸시가 다른 컴퓨터를 빼지 않는다. 그 알림을 끈 종류나 음소거한 워크스페이스의 푸시도 위젯은 따른다. iOS는 백그라운드 깨우기를 줄이고, 앱을 밀어 닫으면 깨우지 않는다.
- 푸시가 없어도 Android 위젯은 스스로 갱신한다(MC-567, `HomeWidgetRefreshJob`): 위젯이 놓여 있으면 시스템이 약 30분마다, 네트워크가 있고 배터리가 부족하지 않을 때 ↻와 같은 작업을 돌린다. 10분 안에 그려진 위젯은 건너뛴다. iOS에는 이것이 없다.

- 위젯의 단계 막대(MC-570): 앱이 열려 있을 때와 새로 고칠 때는 `GET /m1/glance`의 `steps`(`[창 id, 단계, 단계 수]`, 최대 256개, 휴대폰에만 준다)를, 닫혀 있을 때는 푸시 `rows`의 단계를 쓴다. 읽을 수 없는 단계는 그 작업의 막대만 없앤다. 기본 모양은 진행표(`progress`)이고 2×2까지 줄일 수 있다. 이미 고른 모양은 그대로 둔다.

**`ask`(MC-569).** 알림에서 바로 답할 수 있는 질문의 선택지다. 질문이 하나이고 답도 하나만 고를 때만 싣는다. `options`는 앞의 최대 3개(한 줄로, 비밀을 가려 40자), `count`는 전체 선택지 수다. 휴대폰은 답할 때 요청을 다시 읽고 선택지의 **자리**로 답하므로 이름이 잘려도 된다. 구버전 휴대폰은 이 키를 무시한다. iOS Live Activity에는 `req.buttons: "choices"`와 `opts`(앞의 2개, 24자)로 간다.

**`changes`(MC-284).** 완료·실패 알림에 그 실행이 바꾼 파일을 싣는다. 휴대폰은 결과 줄 아래에 바뀐 파일을 보인다(MC-283).
- `count`는 바뀐 파일 수(1~9999), `files`는 그중 앞의 최대 3개다. 각 항목은 저장소 맨 위 폴더에서 본 경로(`/`로 구분)이고, 유니코드 스칼라 60개를 넘으면 앞쪽 폴더를 통째로 덜어 `…/`를 붙인다(파일 이름이 중요하므로 끝을 남긴다: `…/src/features/Login.tsx`). 파일 이름만으로도 넘으면 `…`와 끝 59자다.
- 출처는 데스크톱의 최종 결과와 같다: 실행 폴더의 git 스냅샷(체크포인트, `mighty-run` `checkpoints.rs`)이 가장 최근 요청(그 요청의 실행과 알림 실행)에서 본 파일을 파일마다 한 번, 처음 바뀐 순서로 모은다. 이름이 바뀐 파일은 한 파일이다. 스냅샷 하나가 목록에 다 싣지 못한 파일(`more`)은 이름이 없어 스냅샷끼리 같은 파일인지 알 수 없으므로, 수는 실제보다 크게 말하지 않는 값을 쓴다: 이름이 실린 파일 수와 스냅샷 하나의 전체 수(실린 것 + `more`) 중 큰 쪽.
- 이름에는 평범한 상대 경로만 싣는다: `/`·`\`·`~`로 시작하거나 드라이브 문자(`C:`)가 있거나 `..`이나 제어 문자·양방향 제어 문자(U+202A~202E, U+2066~2069)·줄/문단 구분 문자(U+2028·2029)가 든 경로는 이름에서 빼고(수에는 센다, 가린 뒤 앞뒤 공백이 잘려 그렇게 되는 경로도 뺀다), 폴더·파일 이름 하나하나를 진행 알림의 `label`과 같은 규칙으로 가린다. 파일 내용은 보내지 않는다.
- 모르면 키를 뺀다: 폴더가 git 저장소가 아니거나(스냅샷 없음), 바뀐 파일이 없거나, 아래 기다림이 끝나도 마지막 스냅샷이 오지 않았을 때다.
- 실행의 마지막 스냅샷(끝 `end`, 알림 실행은 `turn`)은 실행이 끝난 뒤 따로 찍힌다. 호스트는 그 스냅샷을 찍는 중이면(`Checkpoints::ending`) 완료·실패 알림을 잡아 두고(스냅샷 작업은 하나씩 돌므로 그 실행의 시작 스냅샷조차 아직 창에 오지 않았어도 잡아 둔다) 250ms 틱마다 창을 다시 읽어, 찍히면 `changes`를 실어 보낸다. 최대 4초(`CHANGES_WAIT_MS`)를 기다리고 그 뒤에는 `changes` 없이 보낸다. 휴대폰 리모트를 끄면 잡아 둔 알림은 버린다.
- 구버전 휴대폰은 이 키를 무시한다.

**진행 알림(`kind: "progress"`).** 안드로이드의 진행 카드를 켠 휴대폰(`kinds`에 `progress`)에만 가는 실시간 진행 상황이다(`mighty-remote` `push/progress.rs`). 봉인·전송은 위와 같고, 평문은 `{ v: 1, id, kind: "progress", hostId, hostName, workspace, title, summary, sessionId, progress: {..}, at }`이다. `progress` 안:

| 키 | 뜻 |
| --- | --- |
| `percent` | 0~100(실행 안에서 줄지 않는다) |
| `phase` | `starting` `analyzing` `working` `verifying` `waiting` `finishing` `stopped` |
| `step`, `total` | 할 일 목록이 있을 때만: 지금 단계 번호(1부터)와 단계 수. 목록은 창의 가장 최근 요청의 단계다(데스크톱 진행 상황 패널과 같다, MC-288). 창의 할 일 목록은 여러 요청에 걸쳐 최대 100개를 남기므로 그것을 세지 않는다. 요청에 단계가 아직 없으면 그 요청의 목록(또는 실행이 적히지 않은 목록)만 쓴다 |
| `steps` | `step`·`total`과 함께, 60단계 이하일 때만: 단계마다 종류와 상태를 한 글자로(MC-275, `push/steps.rs`) |
| `labelsFrom`, `labels` | `step`·`total`과 함께만(MC-284): 지금 단계 주변 단계 이름 묶음. `labels`는 1~5개의 문자열, `labelsFrom`은 첫 이름의 계획 안 위치(0부터)이고 `labelsFrom + labels.length ≤ total`이다 |
| `label` | 지금 단계 이름(가림 처리, 80자) |
| `startedAtMs`, `indeterminate`, `seq`, `timeoutMs` | 실행 시작 시각, 단계 없는 실행의 흐르는 막대, 세션마다 늘어나는 순번, 카드를 유지할 시간(`stopped`에는 없다) |

- **`labels` 묶음**: 지금 단계 i(진행 중인 항목, 없으면 다음 대기 항목, 그것도 없으면 마지막 항목)의 바로 앞(`max(0, i-1)`)부터 최대 5개다. 끝에 5개가 남지 않으면 시작을 앞으로 당겨 5개를 채운다(단계가 5개 이하면 모두). 이름은 데스크톱 진행 패널이 보이는 글(진행 중 항목은 `activeForm`, 나머지는 `content`)을 `label`과 같은 규칙(한 줄로, 비밀 가림: 토큰·키·URL 비밀번호·JWT·`password:` 다음 낱말·긴 무작위 낱말)으로 가린 뒤 유니코드 스칼라 40개로 자른 것이다. 쓸 글이 없는 단계는 `""`로 자리를 지킨다.
- `labels`가 바뀌기만 해서는 새로 보내지 않는다(보내는 때는 지금 규칙 그대로). 대신 나가는 진행 푸시는 모두 그때의 묶음을 싣는다. `stopped`에는 없다.
- **크기**: 평문이 2048바이트를 넘으면 `summary` → `labels`·`labelsFrom`(둘 함께) → `label` → `steps` 순서로 뺀다.
- 구버전 휴대폰은 `labels`·`labelsFrom`을 무시한다.

**무엇을 언제 보내는가** (`MobilePushPlanner`; 공유 고정 파일의 `planner` 단계가 같은 규칙을 모든 구현에 건다). 호스트는 보이는 실행 창(휴대폰이 볼 수 있는 것만: 파일 창과 다른 컴퓨터의 워크스페이스는 뺀다)을 그때그때 플래너에게 준다.
1. 처음 보는 상태는 기준선이다. 앱이 켜질 때, 그리고 **휴대폰 리모트를 껐다가 다시 켤 때** 이미 있던 요청과 끝난 실행은 알리지 않는다. 껐다 켜기 전에 보낸 id는 다시 쓰지 않는다. 휴대폰 리모트가 꺼져 있는 동안과 앱을 끝내는 중에는 아무것도 보내지 않는다.
2. 새 요청은 한 번 알린다: 권한(`permission`), 질문(`question`), 계획(`plan`), Antigravity 카드(`permission`). id는 `request:<runId>:<requestId>`. 스타일이 자동 허용하는 요청은 알리지 않는다. `summary`는 권한이면 그 요청의 요약(명령·경로 등)이고, 질문이면 질문 문장들을 ` · `로 이은 것, 계획이면 계획에서 글이 있는 첫 줄(앞의 `#` 제목 표시는 뺀다)이다. 질문·계획을 읽을 수 없으면 비워 둔다(도구 이름을 넣지 않는다). 그래서 휴대폰은 그 종류의 기본 문구를 보인다.
3. 실행 창이 `running`에서 `completed`나 `error`로 바뀌고 기다리는 요청이 하나도 없을 때만 완료(`completed`)·실패(`failed`)를 알린다. 요청이 남아 있으면 요청만 알린다. `stopped`로 끝난 것은 알리지 않는다. id는 `run:<sessionId>:<n>:<kind>`로, `n`은 그 실행 창의 끝난 실행 번호다.
4. 로그인 만료(`signin`)는 호스트가 확인한 뒤에만(Mac `loginRequired`, Windows는 로그인 복구가 기억한 요청) 한 번 알린다. id는 `signin:<sessionId>:<n>`.
5. `n`(실행 번호와 로그인 번호)은 실행 창이 잠깐 목록에서 빠졌다 돌아와도 이어서 센다. 기준선과 마지막 상태는 빠진 동안 잊지만 번호와 이미 보낸 id(최근 512개)는 기억한다. 그래서 돌아온 실행 창의 다음 완료·로그인 만료도 알리고, 같은 id를 두 번 보내지 않는다.
6. 실행 창 하나는 휴대폰에서 상태 알림 한 자리를 쓴다(아래 "폰"). 그래서 한 실행 창의 완료·실패·로그인 만료는 같은 알림을 바꾸고, 요청 알림은 요청마다 따로 쌓인다.
7. 받는 휴대폰: `kinds`에 그 종류가 없으면 보내지 않는다. 그 휴대폰이 `POST /m1/push/viewing`으로 **그 실행 창**을 보고 있다고 한 지 45초가 안 됐으면 그 휴대폰에는 보내지 않는다(다른 휴대폰에는 간다). 휴대폰은 세션 화면이 앞에 있는 동안 30초마다 다시 알리고, 화면을 떠나거나 앱이 뒤로 가면 `sessionId: null`을 보낸다. 키를 다시 만들거나 기기를 해제하면 호스트가 그 기록을 바로 지운다.
8. 버튼(`permission.buttons`): Claude·Codex 권한 요청은 허용할 수 있으면 `claude`, 아니면 `none`. Antigravity 카드는 규칙이 붙은 작업이 없거나 `canAllow`가 거짓이면 `none`, 규칙 중 `onceOnly`가 하나라도 있으면 `antigravityOnce`, 아니면 `antigravity`. 질문·계획은 `none`.
9. 알린 요청이 더 기다리지 않으면(어디서든 답했거나, 거둬졌거나, 창이 닫힘) `resolved`를 한 번 보낸다(MC-566). id는 `resolved:request:<runId>:<requestId>`이고 `workspace`·`title`·`summary`는 비운다. `kinds`에 `resolved`가 있는 휴대폰에만 가고, 7번과 달리 그 실행 창을 보고 있는 휴대폰에도 간다(알림은 창을 열기 전에 왔을 수 있다). 기준선에 이미 있던 요청은 알리지는 않지만 앱이 다시 켜지기 전에 알렸을 수 있으므로, 답하면 `resolved`를 보낸다(MC-580). 구버전 휴대폰은 `resolved`를 등록하지 않고, 구버전 호스트는 모르는 종류로 뺀다. 릴레이는 바뀌지 않는다.
10. 실행 창의 요청이 아니면서 답을 기다리는 알림(MC-580)은 id가 `host:wait:<key>`이고, 더 기다리지 않으면 `resolved:host:wait:<key>`를 보낸다(`PushHub::ask_custom`, `resolve_custom`). 호스트는 key를 기억하지 않으므로 앱을 다시 켠 뒤에도 거둔다. 루프의 개선 방향 질문(`loop:<id>:proposal:<멈춘 시각>`)과 계정 바꾸기(`loop:<id>:account:<멈춘 시각>`)는 루프가 더 기다리지 않을 때 거둔다. 휴대폰은 같은 id를 한 번만 보이므로 key는 멈출 때마다 새것이다. 봇의 ⚠️ 리포트(`report:<id>`)는 읽거나 그 창에 사람이 요청을 보냈을 때(실행 중인 턴에 끼워 넣은 것도 포함; 예약·트리거·루프·다른 에이전트의 요청은 답이 아니다), 그중 계정 바꾸기로 멈춘 리포트는 카드에서 고르거나 그 창의 다음 요청이 시작할 때, 자동화 승인(`approval:<id>`)은 정하거나 기한이 지났을 때, 새 브라우저 승인(`browser:<uuid>`)은 창이 닫힐 때 거둔다. 휴대폰 리모트가 꺼져 있어 봇의 리포트를 거두지 못했으면 다음 답 때 다시 보낸다. 봇 실행이 자기 창에서 묻는 것은 2번이 이미 알리므로 따로 알리지 않는다. 답을 기다리지 않는 알림(예산, 실패)의 id는 `host:<kind>:<시각>`이고 거두지 않는다.
11. `resolved`를 못 받은 휴대폰을 위해 `GET /m1/state`에 지금 기다리는 10번 알림의 key를 싣는다(MC-582): `waits: { at, keys }`. `keys`는 id에서 `host:wait:`를 뺀 것(200자까지, 정렬됨)이고 질문의 글은 싣지 않는다. `at`은 목록을 읽기 **직전** 호스트의 시각(epoch ms)이다.
    - 보낸 것을 따로 적어 두지 않고 기다림이 있는 곳에서 그때그때 읽으므로(`mobile::waiting`: 멈춘 루프, 읽지도 답하지도 않은 ⚠️ 리포트, 자동화 승인, 열려 있는 새 브라우저 승인) 앱을 다시 켠 뒤에도 맞다. 리포트에 답한 것은 리포트의 `answered`로 남긴다. 그래서 휴대폰 리모트가 꺼진 동안 답해도, 알림 함에서 아직 읽지 않았어도 목록에서 빠진다.
    - 빈 목록은 기다리는 것이 없다는 뜻이고, `waits`가 없으면(구버전 호스트) 모른다는 뜻이다. 목록이 바뀌면 상태 리비전이 오른다. 알림은 워크스페이스와 상관없이 모든 휴대폰에 가므로 목록도 거르지 않는다. 웹 브라우저에는 싣지 않는다. 구버전 휴대폰은 이 필드를 무시한다.

**전송.** 호스트는 자기 릴레이 주소(`wss://…` → `https://…/push/v1/send`)로 휴대폰마다 따로 `Authorization: Bearer <hostToken>`과 `{ serverId, handle, payload }`를 보낸다. 요청 시간 제한은 15초이고 리다이렉트는 따르지 않는다(토큰과 봉투가 호스트가 정한 릴레이 밖으로 나가지 않게). 접속 실패와 429·500·502·504는 2초, 8초 뒤 두 번 더 시도하고 `Retry-After`가 더 길면 그것을 쓴다(30초 이하로 자른다). 403·404·410은 그 기기의 핸들을 지우고 더 시도하지 않는다. 그 밖의 거절(예: 릴레이에 FCM 키가 없어 503)은 시도를 멈춘다. 실패는 진단 기록에만 남는다(Mac `os.Logger` 범주 `mobile-remote`, Windows `Trace` `mobile push:`). 핸들·토큰 해시·알림 내용은 기록에 쓰지 않는다. Tailscale 직접 연결로 붙은 휴대폰에도 알림은 릴레이로 간다(호스트가 인터넷의 릴레이에 닿아야 한다).

**폰.**
- 안드로이드 앱이 푸시를 처음 쓰는 것은 푸시를 보내는 호스트와 페어링했을 때다. FCM 자동 초기화는 꺼 둔 채(`firebase.json`) 그때 켠다. 페어링이 바뀌거나 켠 종류를 바꾸거나 토큰이 바뀌면 1초 모아서 한 번 모든 호스트에 다시 준다. 호스트나 릴레이에 닿지 못하면 30초부터 두 배씩 최대 5번 다시 한다.
- FCM 데이터 메시지 `{ v: "1", h, p }`를 앱이 닫혀 있어도 백그라운드 처리기가 받는다. `h`가 어느 페어링의 핸들인지로 페어링을 찾고(봉투 안의 `hostId`는 고르는 데 쓰지 않는다), 그 페어링의 키로 열고, 열 수 없거나 모양이 틀렸거나 그 종류를 껐으면 말없이 버린다.
- 알림 채널: `attention`(권한·질문·계획, 높은 중요도), `work`(완료·실패·로그인 만료). 잠금 화면에서는 **비공개**(`PRIVATE`)라서 제목과 내용은 사용자가 잠금 화면에서 민감한 내용을 가리게 해 둔 경우 보이지 않는다. 알림 문구는 휴대폰 앱의 언어를 따르고, `<`·`&` 같은 글자는 쓴 그대로 보인다.
- 요청 알림의 id는 `<handle>:<id>`, 상태 알림은 `<handle>:<sessionId>:status`다. 실패 뒤의 로그인 만료가 같은 자리를 바꾼다.
- 권한 알림의 버튼은 카드가 정한다: `claude`는 허용·거부, `antigravity`는 이번만 허용·항상 허용·거절, `antigravityOnce`(이번만 허용할 수 있는 명령)는 이번만 허용·거절. 질문은 `ask`가 있으면 선택지 단추(2개 이하면 `직접 쓰기` 포함, 4개 이상이면 앞의 2개)이고, 계획·완료 알림에는 버튼이 없다. 버튼은 기존 `POST /m1/sessions/{id}/permission`(Antigravity `always` 포함)으로 앱이 닫혀 있어도 답하고, 호스트가 앱의 카드와 같은 검사를 한다.
  - **잠금 확인**: 휴대폰이 잠겨 있으면 — 비밀번호·PIN·패턴이 걸렸거나 밀어서 푸는 잠금 화면이 떠 있는 것까지 — 호스트에 보내지 않고 알림을 "잠금을 푼 뒤 다시 누르세요"로 바꾸되 버튼은 남긴다. 확인 모듈(`MightyDeviceLock`)이 없거나 모르면 잠긴 것으로 친다.
  - 성공하면 "허용함"/"거절함"이다.
  - 409를 받으면 그 세션을 다시 읽는다. 그 요청이 이미 없으면 "이미 처리됨"(컴퓨터에서 먼저 답함)이다. 아직 있으면(예: Antigravity 설정 파일 오류로 규칙을 넣지 못함), 다른 실패이거나 15초를 넘기면 "응답하지 못했습니다. 눌러서 여세요."다. 이때는 알림을 누르면 앱이 열린다.
- **알림 모양**(MC-569): 진행 알림을 켰을 때 앱 설정에서 고르고, 이 휴대폰에만 저장한다. `cards`(기본)는 작업마다 한 장이다. 같은 카드가 진행 → 질문·허용 → 결과로 바뀌고, 질문과 결과는 따로 알림을 띄우지 않고 그 카드가 소리를 낸다. `board`는 작업이 둘 이상일 때 한 장에 모은다: 머리에 답 필요·진행·완료·실패 수, 작업마다 한 줄, 단추는 가장 오래 기다린 작업에 답한다. 작업이 하나면 두 모양이 같다.
- 알림을 누르면 앱이 `/host/<storageId>/session/<sessionId>`(그 호스트의 그 세션 화면)로 간다. 앱이 닫혀 있었으면 뜬 뒤에 간다.
- 안드로이드 13 이상은 처음 한 번만 알림 권한을 묻는다. 설정 화면에 종류별 스위치(기본 모두 켬)와 충돌 보고 스위치(기본 켬)가 있고, 앱의 알림이 시스템에서 꺼져 있으면 그렇다고 알린다. 종류를 바꾸면 호스트에 다시 준다.
- **답한 요청의 알림 지우기**(MC-566): 권한·질문·계획 중 하나라도 켜면 `kinds`에 `resolved`를 함께 준다. `resolved`가 오면 아무것도 띄우지 않고 그 요청의 알림만 지운다(그사이 종류를 끄거나 워크스페이스를 음소거했어도). 안드로이드에서 작업 카드가 그 요청을 묻고 있었으면 카드도 지우고, 다음 진행 소식이 실행 중 카드로 다시 그린다. 답하기 전에 만들어진 `waiting` 진행 소식은 늦게 와도 그리지 않는다(MC-580). 요청 푸시가 `resolved`보다 늦게 오면 띄우지 않는다. 푸시를 놓쳤을 때를 위해, 앱이 앞에 있고 호스트의 새 상태를 받으면 남아 있는 요청 알림을 살핀다: 기다리는 수가 알림 수보다 적은 창만 호스트에 다시 물어 더 기다리지 않는 것만 지운다. iOS는 백그라운드 깨우기를 줄이고 앱을 밀어 닫으면 깨우지 않으므로, 그때는 앱을 열 때 지워진다.
- **답한 봇·루프 질문의 알림 지우기**(MC-582): 같은 때에 그 상태의 `waits`(위 11번)를 보고, 목록에 key가 없는 `host:wait:` 알림을 지운다(안드로이드·iOS). 호스트에 따로 묻지 않는다. 알림의 `storageId`가 그 컴퓨터일 때만 지우므로 다른 컴퓨터의 알림은 남는다. 앱을 여는 동안 온 질문을 그 전에 만든 목록이 지우지 않도록, 알림에 적어 둔 푸시의 `at`이 목록의 `at`보다 앞설 때만 지운다. 둘 다 호스트의 시각이고, 푸시의 `at`은 초 단위라 같은 초면 남긴다. `waits`가 없거나 알림에 `at`이 없으면(이 기능 전의 앱이 띄운 알림) 지우지 않는다.
- **워크스페이스별 끄기**: 워크스페이스 머리글의 종 버튼(호스트가 `push`를 알릴 때, 안드로이드만)으로 그 워크스페이스의 알림을 끄고 켠다. 기본은 모두 켬이고, 끈 것은 빗금 친 종으로 보인다. 폰에만 있는 설정이다 — 페어링(`storageId`)마다 끈 워크스페이스 id만 보안 저장소에 두고, 호스트에 알리지도 다시 등록하지도 않는다. 그래서 한 호스트에 페어링한 휴대폰마다 따로 정한다. 끈 워크스페이스의 푸시는 종류와 상관없이 말없이 버린다. 봉투에는 워크스페이스 이름(유니코드 스칼라 80개로 자른 것)만 있으므로 폰이 어느 워크스페이스인지 찾는다: 앱이 받은 마지막 상태로 페어링마다 세션 → 워크스페이스 표와 워크스페이스 이름을 배운 시각과 함께 앱 문서 폴더의 파일에 두고(내용이 바뀌면 그 상태로 바꾸고, 같아도 한 시간마다 시각을 새로 쓴다. 임시 파일에 쓴 뒤 옮긴다), 푸시의 `sessionId`가 표에 있으면 그 워크스페이스, 없으면 배운 지 24시간이 넘지 않았고 같은 방식으로 자른 이름이 정확히 하나의 워크스페이스와 같을 때 그 워크스페이스다. 이름은 오래되면 쓰지 않는다 — 그사이 호스트에 같은 이름의 워크스페이스가 생겼을 수 있어서다. 찾지 못하거나 저장한 것을 읽지 못하면 보인다. 저장된 목록을 읽지 못하거나 쓰지 못한 변경은 남기지 않고 실패를 알린다. 페어링을 지우면 둘 다 지우고, 다시 페어링할 때까지 그 페어링의 상태는 배우지 않는다.

**Crashlytics.** 폰 앱의 네이티브 충돌과 JS 오류의 **이름과 스택 프레임 위치만** 보낸다. 오류 메시지는 대화·명령·경로를 인용할 수 있어 버리고(`scrubError`), 사용자 id·`log`·속성은 쓰지 않는다. 치명적이지 않은 JS 오류와 처리되지 않은 Promise 거부만 직접 기록하고, 치명적인 JS 오류는 같은 걸러낸 오류를 앱의 기본 처리기에 넘겨 네이티브 충돌 보고가 대신하게 한다. 수집은 설정(충돌 보고)을 읽은 뒤에만 켠다(`firebase.json`의 자동 수집은 꺼 둔다). 설정을 끄면 아직 보내지 않은 보고도 지운다.

**빌드.** `google-services.json`은 저장소에 없다. `mobile/app.config.js`가 환경 변수 `GOOGLE_SERVICES_JSON`이 가리키는 파일을 넣고, 변수가 없을 때 EAS 빌드는 멈춘다(푸시와 충돌 보고가 조용히 안 되는 앱을 내보내지 않으려고). 릴리즈 도구가 그 변수를 채운다. Firebase 설정이 없는 빌드(테스트·타입 검사)는 푸시 없이 돈다.

### 휴대폰에서 의도적으로 제외한 Mac 기능

로컬 알림(휴대폰의 푸시 알림은 위 "푸시 알림"), 터미널 실행 창 조작, 워크스페이스 추가·이름 변경·제거, 그래프 배치·블록 크기 조절·참조 말풍선, CLI 계정 전환·CLI 업데이트·앱 자체 업데이트·데스크톱 앱 설정, 펫, 다국어, **스타일 등록·승인·취소·재스캔과 마이티 스타일 설정 화면**(데스크톱 앱 전용).

**리셋권(한도 리셋 자격):** 휴대폰은 CLI가 보고하는 `rateLimits` 상태 줄(`resetsAt` 포함)을 그대로 표시한다. 리셋권 자격 조회(cedar_ember·juniper_tide 두 프로그램의 일곱 상태)는 데스크톱 앱 전용이며, 휴대폰에 릴레이 계약 확장으로 전달하는 것은 이후 작업으로 미룬다.

### 기기 관리

휴대폰은 처음 페어링할 때 페어링 키로 인증하고, 호스트가 발급한 **기기 토큰**을 보안 저장소에 넣은 뒤부터는 토큰으로 인증한다. 프레임·거절 사유·등록 제한은 [relay.md](relay.md)의 "기기 토큰" 절을 따른다. Mac 설정의 **원격 연결 → 휴대폰**에 기기 목록이 나오고, 한 대를 해제하거나 **키 다시 만들기**를 누르면 페어링 키가 새로 만들어지고, 기기 목록 전체가 지워진다. 새 키 아래에서는 기존 토큰이 모두 무효이므로 **모든 휴대폰이 QR로 다시 페어링해야 한다**. 토큰을 모르는 구버전 앱도 마찬가지다. 기기 토큰은 관리 기능이지 QR 유출에 대한 방어가 아니다.

## 데스크톱 구현

0.5부터 Mac·Windows가 같은 Rust 코드를 쓴다(`native/tauri/crates/mighty-remote`, 테스트 `cargo test -p mighty-remote`). 0.4의 Swift(`MightyCore/Remote/*.swift`)·C#(`MightyCode.Core/Remote/*.cs`) 구현은 MC-125에서 지웠다. 이 문서의 다른 곳에 남은 Swift·C# 이름은 그 앱들의 기록이다.

- `src/relay/`: X25519·HKDF·ChaCha20-Poly1305 채널(`cipher.rs`), 릴레이 제어 소켓과 재접속·휴대폰별 데이터 소켓(`host.rs`, `connection.rs`), 다른 컴퓨터 쪽 클라이언트(`client.rs`). 동작은 [relay.md](relay.md).
- `src/direct/`: Tailscale 직접 연결 — 리스너, 입장·업그레이드, 한도와 상태 줄. Tailscale 주소 규칙은 `src/tailscale.rs`.
- `src/phone/`: `/m1` 라우터(`router.rs`), 리비전(`revisions.rs`), 마이티 블록·역할 보기 투영(`mighty.rs`, `flow.rs`), 레거시 스타일 어댑터(`legacy_style.rs`), 파일 라우트(`files.rs`), 첨부 업로드(`uploads.rs`), 데스크톱 앱 업데이트(`app_update.rs`).
- `src/push/`: 푸시 알림의 봉인(`seal.rs`), 메시지·계획기(`message.rs`, `planner.rs`), 받을 휴대폰 고르기(`recipients.rs`), 릴레이 전송(`transport.rs`).
- `src/screen/`: 화면 공유의 순수 코드(지금은 멈춰 있다).
- `src/identity.rs`: 호스트 키쌍과 기기 등록부.
- 앱 쪽 연결: `native/tauri/src-tauri/src/mobile.rs`, `phone.rs`, `direct.rs`, 설정 화면의 **원격 연결 → 휴대폰** 탭(`src-tauri/src/settings/remote.rs`).

## 모바일 앱

`mobile/README.md`를 참고한다. 화면은 페어링(QR/링크 붙여넣기) → 호스트 → 워크스페이스·세션 목록 → 세션 상세(대화, 권한·질문 카드, 입력창, 중지)이고, 워크스페이스마다 읽기 전용 파일 목록 → 파일 미리보기가 있다. 마이티 보기의 범용 스타일 패널은 `mobile/src/lib/styles.ts`(정규화·뷰 모델)와 `mobile/src/components/guided-panel.tsx`·`guided-action-chip.tsx`가 그린다. 세션 화면의 보기 전환은 대화·블록·구조 셋이고, 파이프라인(구조) 보기는 `mobile/src/lib/structure.ts`(방어적 정규화와 단계 모양·접기 규칙), `mobile/src/lib/pipeline-board.ts`(보드 묶기와 보드·열 이동, Mac `MightyStructure.boards`·`Navigation`과 같은 규칙)와 `mobile/src/components/structure-view.tsx`가 그린다: 보드 하나씩(스타일 없는 창은 요청 하나, 스타일 창은 파이프라인 하나), 맨 위에 ◀ ▶와 목록을 여는 "요청 3 / 7"·"파이프라인 2 / 3", 오래된 보드를 보는 동안 새 보드가 오면 "새 요청"·"새 파이프라인" 배지(누르면 가장 최근 보드로). 그 아래 보드 상태(파이프라인은 이름도), 단계 칩 줄(상태 색, 카드 수, 이어지는 선; 누르면 그 열로), 그리고 열마다 화면 너비 한 쪽씩 옆으로 넘기는 카드 목록. 처음에는 보드의 지금 단계 열이 열리고, 사용자가 다른 열로 옮기기 전까지 지금 단계를 따라간다. 카드는 Mac처럼 겹치지 않게 말한다: 요청 카드는 요청 내용만, 실행 카드는 상태부터, 결과 카드는 실패·중지일 때만 제목, 하위 에이전트 카드는 중첩이면 "… 아래". 실행 중인 카드·하위 에이전트는 실행 색 테두리가 숨 쉬듯 깜박인다(네이티브 애니메이션). 스타일 창의 끝난 요청 카드는 한 장으로 접힌다. 맨 아래에 있을 때만 새 내용을 따라가고, 사용자가 위로 올리면 그대로 둔다. 따라가기는 보드·열마다 따로 기억한다(`FollowMemory`). 고른 보드는 id와 그 보드의 요청들로 들고(새 요청이 와도 그대로), 가장 최근 보드로 돌아오면 놓아서 다시 새 보드를 따라간다.

앱을 새로 열면 저장된 내용을 먼저 보이고 연결되면 새 내용으로 바꾼다(MC-545). 휴대폰은 호스트마다 `/m1/state`의 목록, `/m1/info`의 기능과 버전, 봇, 루프, 열어 본 세션의 대화를 받은 시각과 함께 앱 전용 캐시 디렉터리(`Paths.cache/stored-data/h-<호스트 id>/`)에 암호화하지 않은 JSON 파일로 둔다(`mobile/src/lib/stored-data.ts`, `mobile/src/store/stored-data.ts`). 키와 토큰, 명령 목록, 파일과 첨부, 브라우저 허용, 화면 공유, 답을 기다리는 권한·질문·봇 승인과 그 개수는 저장하지 않는다.

한도는 호스트마다 대화 20개(가장 오래전에 저장한 것부터 지움), 대화마다 항목 80개, 파일마다 약 52만 자(512 × 1024), 30일이다. 한 파일은 5초에 한 번까지만 쓰고, 앱이 백그라운드로 가면 남은 것을 쓴다. 페어링을 지우거나 새로 하거나 호스트가 휴대폰을 거절하면 그 호스트의 파일을 모두 지운다. 앱을 열 때는 페어링이 없는 호스트의 파일과 기한이 지난 파일을, 읽을 때는 형식 버전이 다르거나 읽을 수 없는 파일을 지운다.

읽은 내용은 별도 스토어(`mobile/src/store/stored.ts`)에만 두어 리비전 비교, 기록 증분의 기준, 알림, 위젯에 쓰이지 않는다. 화면(`mobile/src/hooks/use-stored.ts`)은 호스트가 그 부분에 답하기 전까지만 이것을 받은 시각과 함께 보이고, 그동안 전송·승인·답변 같은 조작은 꺼 둔다. 입력창에 글은 쓸 수 있다.

역할 보기는 `mobile/src/lib/flow-roles.ts`(방어적 정규화, 잉크를 팔레트로 옮기기, 압축 행의 시간과 줄, 로그의 시각)와 `mobile/src/components/flow-roles.tsx`(역할 띠, 압축 행의 줄, 위임 줄, 복귀 행, 조언자 카드, 상태 줄)가 맡고, `mobile/src/components/mighty-blocks.tsx`가 목록에 놓는다(끝난 백그라운드 행에서 사본으로 가기 포함). 세션 화면은 호스트가 `roles`를 알릴 때만 `roles=1`로 묻는다.

Tailscale 직접 연결은 `mobile/src/lib/direct.ts`(끝점 거르기·QR 값 읽기)와 `mobile/src/api/relay/transport.ts`(직접 끝점 경주, 릴레이로 넘어가기, `route`)가 맡고, 호스트별 끝점은 `mobile/src/store/hosts.ts`의 `PairedHost.directEndpoints`(이 필드가 없는 예전 항목은 그대로 읽히고, `auth_ok`가 목록을 주면 채워진다)에 저장된다.
