# 백그라운드 봇 (앱을 닫아도 작업 계속)

> MC-3, 0.6.0. 구현: 순수 부분은 `native/tauri/crates/mighty-core/src/daemon/`(프로토콜·링 버퍼·유휴 시계), 엔진은 `native/tauri/crates/mighty-run/src/daemon/`(서버·클라이언트·프로세스 소유자 전환), 앱 쪽은 `native/tauri/src-tauri/src/daemon/`(실행 모드·파일·설정·종료·다시 붙기)과 `src-tauri/src/settings/background.rs`. 운영체제별 부분은 `mighty-platform-macos`/`mighty-platform-windows`의 `agent_io.rs`(백그라운드 봇 소켓·파이프·잠금)와 macOS `child_groups.rs`(`reap_child_groups`).

설정 › 일반 › **백그라운드 작업**의 **앱을 닫아도 작업 계속**(기본 켜짐, 환경설정 키 `daemon.keepRunning`)이 켜져 있으면, 에이전트 실행과 터미널 창의 셸을 앱이 아니라 백그라운드 봇이 소유한다. 앱을 ⌘Q로 끝내거나 자동 업데이트로 다시 시작해도 작업이 멈추지 않고, 앱을 다시 열면 이어 붙는다. 참고한 설계는 MC-24 비교 조사의 herdr-core(헤드리스 PTY 서버, GUI는 클라이언트), Happy Agent(로컬 소켓 백그라운드 봇), Paseo(백그라운드 봇이 중심, 데스크톱·폰·CLI는 클라이언트)다.

## 구조

- **백그라운드 봇**은 앱과 같은 실행 파일이다: `MightyCode --daemon [--headless] [--profile <절대 경로>]`. 창·웹뷰·상태 파일을 열지 않고, `exe_mode`에서 Tauri보다 먼저 갈라진다(`daemon/entry.rs`). 앱이 `ProcessHost::start_detached`로 띄우므로(맥은 새 세션, Windows는 앱의 job 밖) 앱보다 오래 산다. 데이터 폴더마다 하나: `<data>/daemon/daemon.lock`을 맥은 `flock`, Windows는 공유 없이 연 핸들로 잡고, 두 번째 백그라운드 봇은 "already running"을 남기고 0으로 끝난다.
- **엔드포인트**: 맥은 `<data>/daemon/mighty.sock`(0700 폴더의 0600 소켓, 경로가 `sun_path`를 넘으면 `$TMPDIR/mc-<uid>/<hash>-daemon.sock`), Windows는 현재 사용자만 열고 원격 클라이언트를 거부하는 named pipe `mighty-daemon-<32 hex>`. 백그라운드 봇은 듣기 시작한 뒤 `<data>/daemon/endpoint.json`(transport, address, pid, app 버전, protocol; 0600)을 쓰고 끝날 때 지운다. 토큰은 `<data>/daemon/token`(0600, 64 hex)으로 MC-9 제어 API의 토큰과 따로다. 로그는 `<data>/daemon/daemon.log`(1MB를 넘으면 다음 시작 때 새로 쓴다; 토큰·환경 변수 값·출력은 적지 않는다).
- **소유하는 것**: (a) 터미널 창의 PTY, (b) 에이전트 실행의 CLI 자식 프로세스. 앱은 시작할 때 플랫폼의 `ProcessHost`와 `PtyHost`를 한 번 감싼다(`RoutedProcesses`, `RoutedPtys`). 감싼 호스트는 **키가 있는** 두 호출만 백그라운드 봇으로 보낸다: 실행 엔진의 `spawn_keyed(요청, "run:<창 id>")`와 터미널 창의 `open_keyed(요청, <창 id>)`. git, 상태 줄, 계정 로그인 같은 다른 모든 자식은 지금처럼 앱 안에서 돈다. 백그라운드 봇이 연결돼 있지 않거나 설정이 꺼져 있으면 키가 있는 호출도 앱 안에서 돈다(**in-process** 모드, 이전과 같다).
- **나뉘는 일**: 백그라운드 봇은 프로세스와 바이트만 맡는다. 출력 파싱, 대화 기록, 승인 카드, 창 상태는 그대로 앱의 실행 엔진(`mighty-run` `manager`/`service`)과 터미널 창(`mighty-terminal`)이 한다. 엔진이 받는 것은 늘 같은 `Child`(stdin, stdout, stderr, `ChildControl`)와 `PtySession`이고, 백그라운드 봇 모드에서는 그 뒤가 백그라운드 봇 연결이다.
- **백그라운드 봇 안**: 백그라운드 봇은 앱이 쓰는 것과 같은 플랫폼 호스트로 자식을 띄운다(`daemon_ports`). 그래서 자식은 늘 소유자와 함께 죽는다: 맥은 프로세스 그룹(백그라운드 봇이 끝날 때 `atexit`이 그룹 전체에 SIGKILL), Windows는 백그라운드 봇이 가진 kill-on-close job object.

## 프로토콜

MC-9 제어 API와 같은 방식이다(`mighty_core::daemon::protocol`, 응답·오류 줄과 `LineBuffer`는 `control::protocol`의 것을 그대로 쓴다). 한 줄에 JSON 하나, 줄마다 최대 1MiB.

- 연결의 첫 줄은 `{"id":1,"cmd":"hello","protocol":1,"app":"0.6.0","token":"…"}`. 토큰이 다르거나 hello 전에 다른 요청이 오면 `unauthorized`로 답하고 끊는다. hello는 10초 안에 와야 한다. 답 `{"protocol","app","pid","accepted"}`: 프로토콜이 다르면 `accepted:false`이고 그 연결은 `status`와 `shutdown`만 할 수 있다(두 명령은 모든 버전에서 같은 모양으로 유지한다).
- 요청: `spawn`(key, meta, program, args, cwd, env, envRemove, shellCommand), `pty.open`(key, meta, program, args, cwd, env, columns, rows), `attach`(proc, from), `detach`, `write`(base64, 최대 64KiB), `stdin.close`, `resize`, `kill`, `busy`, `release`, `meta`(앱의 메모를 프로세스 meta에 덧씌운다), `list`, `status`, `shutdown`. 답은 `{"id":n,"ok":true,"result":…}` 또는 `{"id":n,"ok":false,"error":{"code","message"}}`이고 순서는 섞일 수 있다.
- 이벤트(`{"id":0,"event":…}`): `output`(proc, offset, stream `out`/`err`/`pty`, data base64), `replayed`(attach할 때 보관돼 있던 것을 모두 보냄, 이제부터 실시간), `exit`(code 또는 error; 그 프로세스의 마지막 바이트를 받은 뒤에만).
- 한도: 인자·환경 변수 각 4,096개, meta 64KiB, 동시에 백그라운드 봇이 가진 프로세스 256개(가득 차면 아무도 붙지 않은 끝난 프로세스부터 버린다), 동시 연결 16개.

## 링 버퍼와 이어 받기

- 프로세스마다 출력을 링 버퍼에 보관한다(`ring::OutputRing`): 에이전트 실행 8MiB(stdout과 stderr를 읽은 순서대로 함께), 터미널 2MiB(대략 화면 기록 크기). 위치는 지금까지 나온 바이트 수(offset)이고 줄지 않는다. 넘치면 오래된 것부터 버리고, 남은 첫 바이트가 글자 중간(UTF-8 연속 바이트)이면 그것도 버려 늘 글자 처음에서 시작한다.
- 연결마다 쓰는 쪽이 하나이고, 붙은 프로세스마다 커서를 가진다. 출력이 오면 링에 넣고 붙은 연결을 깨운다; 연결은 커서 뒤를 링에서 읽어 보낸다. 느린 클라이언트는 뒤처질 뿐 백그라운드 봇이 링보다 더 쥐고 있지 않는다(뒤처진 사이 링에서 밀려난 부분은 offset 차이로 "잃은 바이트"가 된다). 폴링은 없다.
- 클라이언트 쪽 `ring::Cursor`가 받은 offset으로 겹침을 걸러, 다시 보낸 것과 실시간 출력이 겹쳐도 바이트마다 한 번만 넘긴다. 글자 중간에서 끊긴 덩어리도 이어 붙으면 온전한 글자가 된다.

## 앱 종료와 다시 시작

- ⌘Q(`ExitRequested`) 때 실행 중인 에이전트와 사용 중인 터미널의 수를 따로 표시한다(MC-403, MC-410). 셸이 명령을 기다릴 때는 제외하고, 터미널의 프로그램이 입력을 기다릴 때는 포함한다. 상태를 확인하지 못한 터미널과 이전 프로토콜이 알려 준 프로세스 수는 구분해서 표시한다. 작업이 없으면 확인창 없이 앱만 종료한다.
- **앱만 종료**는 작업을 유지하고 **모두 중지하고 종료**는 백그라운드 봇과 모든 작업을 끝낸다. **취소**로 앱에 돌아간다. 창이 이미 없으면(Windows에서 마지막 창을 닫음) 설정이 켜져 있을 때는 계속 둔다. 자동 업데이트의 재시작(`app_update`의 `launch_helper`)은 늘 계속 둔다(`keep_for_update`).
- **계속 두기**: 터미널을 닫고 실행을 정리하기 전에 `Route::detach`가 먼저 돈다. 다시 붙을 수 있는 실행(`run:` 키 = 모든 에이전트의 실행, 위임된 자식 창 포함, MC-38)은 읽던 쪽이 받은 것을 다 읽고, 실행 엔진이 그 줄들을 끝까지 처리한 뒤 "다음 앱이 이어 받을 상태"(`keptState`, 아래 "모든 에이전트 이어 받기")를 남기기를 기다려(각 2초까지), "다음 앱이 이어 받을 위치"(`resumeAt`, 앱이 읽은 stdout의 마지막 온전한 줄 바로 뒤)와 함께 백그라운드 봇의 meta에 남기고 놓는다. meta를 남기지 못한 실행은 끝낸다(다음 앱이 안전하게 이어 받을 수 없다). 다시 붙을 수 없는 실행(`run-stop:` 키, 셸 명령과 샌드박스 실행)은 끝낸다. 터미널은 놓는다. 그 뒤 엔진의 정리는 kill/close 대신 "놓기"가 되어, 읽기가 끝나고 대기는 바로 답한다(종료 코드 −2). 엔진은 놓은 실행을 실패로 읽지 않고 멈춤으로 끝낸다(채널의 "일찍 끝남" 오류도 종료 코드도 적지 않는다). 실행 서비스는 놓기 전에 "놓는 중"이 되어(`RunService::letting_go`), 그때 끝나는 실행은 앱 종료의 것이다: 위임은 자식의 실행을 사람이 멈춘 것이 아니라 "앱 종료로 끊김"으로 기록한다. stdout은 온전한 줄만 엔진에 넘어간다(마지막 줄바꿈 뒤는 다음 줄바꿈이나 종료까지 기다린다): 놓을 때 앱이 읽은 것이 정확히 `resumeAt`까지다. 놓는 동안 엔진이 마지막 줄들에 답해 쓴 것(프로토콜의 일부)은 그대로 가고, 엔진이 상태를 남긴 뒤에는 입력 파이프가 쓰기를 버리며, 놓기가 끝나면 백그라운드 봇에도 쓰기를 보내지 않는다. stdin 닫기는 놓는 동안 언제나 보내지 않는다(엔진의 정리가 입력을 닫아 계속 둔 실행을 끝내지 않도록). 창은 앱이 닫힐 때 "멈춤"으로 저장된다.
- **모두 멈추기**: 이전처럼 실행과 터미널을 끝내고, 마지막에 백그라운드 봇에 `shutdown`을 보내 바로 끝낸다.
- **다시 시작**: 앱이 백그라운드 봇에 붙으면 `list`로 이전 앱이 남긴 것을 받는다(`take_back`). 셸 창의 터미널은 그 창에 "제안"해 두었다가, 창이 셸을 열 때(`open_keyed`) 새로 띄우지 않고 offset 0부터 붙여 화면 기록을 다시 그리고 창 크기로 맞춘다. 에이전트 창의 실행은 `RunService::adopt`가 창을 다시 실행 중으로 만들고(사용자 기록·제목은 건드리지 않는다; 창의 에이전트가 남긴 상태의 `provider`와 다르면 받지 않는다), 남긴 상태를 요청(`StartRunRequest::kept`)에 실어 실행 엔진에 넘기며, 실행 엔진이 그 키의 실행을 `resumeAt`부터 붙인다(`ProcessHost::attach_keyed`; 아무것도 새로 띄우지 않으며, 백그라운드 봇이 그 실행을 더는 가지지 않으면 `run.error.keptRunGone`으로 끝난다). 아래는 Claude의 경우이고, 다른 에이전트는 "모든 에이전트 이어 받기"를 본다. 승인 채널은 "다시 붙은" 모드로 만들어져 `initialize`만 보내고 프롬프트는 쓰지 않는다. Claude의 `initialize` 답의 `pending_permission_requests`와 이어 받은 출력의 `control_request`로 기다리던 승인·질문 카드가 다시 나온다(같은 요청 id는 한 번만). 창이 없어졌거나 받을 수 없는 프로세스는 끝내고 버린다.
- 백그라운드 봇은 실행 중인 프로세스도 붙은 앱도 없이 10분이 지나면 스스로 끝난다(`IdleClock`; `--headless`는 끝나지 않는다). 끝난 프로세스의 출력은 앱이 끝까지 읽고 `release`하거나 백그라운드 봇이 끝날 때까지 보관한다.

## 실패와 안전

| 상황 | 결과 |
|---|---|
| 백그라운드 봇이 죽음(충돌, SIGKILL) | 앱 연결이 끊기며 기다리던 요청은 실패하고, 백그라운드 봇의 모든 자식은 "끝남"으로 읽혀 실행은 오류·멈춤, 터미널은 종료로 바뀐다. 새 작업은 앱 안에서 돌고, 설정이 켜져 있으면 2초 뒤 한 번 백그라운드 봇을 다시 띄운다. 맥의 PTY 셸은 마스터가 닫혀 SIGHUP으로 끝나고, 파이프 자식은 백그라운드 봇이 `<data>/daemon/child-groups`에 적어 둔 그룹으로 다음 백그라운드 봇 시작과 앱 시작(`reap_daemon_groups`) 때 끝낸다. Windows는 job object가 바로 끝낸다. |
| 앱과 백그라운드 봇의 프로토콜이 다름(업데이트 뒤) | 앱은 붙지 않는다. 실행 중인 작업이 없으면 옛 백그라운드 봇을 끄고 새로 띄우고, 있으면 "이전 버전의 백그라운드 작업 n개" 대화 상자로 **멈추고 새로 시작** / **그대로 두기**를 묻는다. 설정에는 "다른 버전의 백그라운드 봇이 실행 중"이 보인다. |
| 백그라운드 봇이 이미 실행 중 | 앱은 새로 띄우지 않고 붙는다. 두 번째 백그라운드 봇은 잠금을 못 잡고 바로 끝난다. |
| 다른 사용자·원격 | 맥 소켓은 0600 폴더 0700, 연결할 때 상대 uid를 확인한다. Windows 파이프는 현재 사용자 SID만 허용하고 원격 클라이언트를 거부한다. 모든 연결은 토큰이 있어야 한다. |
| 너무 큰 줄·요청 | 1MiB를 넘는 줄은 `too_large`로 답하고 연결을 끊는다. |
| 끊긴 엔드포인트 파일 | 600ms 안에 답이 없으면 없는 것으로 보고 새로 띄운다. |

## 모든 에이전트 이어 받기 (MC-38)

> 구현: `mighty-run`의 `daemon/owner.rs`(온전한 줄, `keptState`, 놓기 순서), `manager.rs`(`Exec::kept_state`, 다시 붙은 실행의 시작), 각 채널의 `kept`/`restore`(`codex_approval.rs`, `acp.rs`, `pi_dialogs.rs`, `parser/pi.rs`), `mods.rs`(`ModBridge::adopt`), `model.rs`(`KeptState`); `mighty-delegation`의 `agent_io/binding.rs`·`server.rs`(`AgentIoBindings::adopt`, `AgentIo::adopt`, 이전 앱의 파이프 이름), `reports.rs`(`ChildRecord::carrying_on`, `child_run_adopted`); 앱의 `daemon/mod.rs`(`take_back`), `agent_io.rs`·`platform.rs`(Windows의 이전 파이프). `mighty-platform`의 `ChildControl::let_go`/`leave`.

실행 엔진은 백그라운드 봇에 둔 실행을 읽다가 앱이 놓으면(`ChildControl::let_go`), `resumeAt`까지의 줄을 다 처리한 뒤 다음 앱이 필요한 것을 JSON 하나로 남긴다(`ChildControl::leave` → meta의 `keptState`, 64KiB 안; 대기 중인 요청은 48KiB까지). 다시 쓰기 어려운 내부 구조 대신 **에이전트가 보낸 요청 그대로**를 남기고, 다음 앱의 채널이 그 요청을 평소처럼 다시 받아 카드를 다시 만든다(카드 id는 새로 정해진다). 한도에 들지 않는 대기 요청은 놓는 앱이 그 자리에서 거부·취소로 답하고 창에 `run.notice.keptRequestDeclined`를 남긴다: 어떤 앱도 보일 수 없는 카드를 에이전트가 기다리지 않게 하려는 것이다. `keptState`에는 실행의 토큰이 들어 있어 저장하지 않고 보이지 않는다(`KeptState`의 `Debug`는 내용을 숨긴다; 백그라운드 봇 로그는 meta를 적지 않는다). 백그라운드 봇 meta는 같은 사용자의 0600 소켓·토큰으로만 읽힌다.

| 에이전트 | 이전 앱이 남기는 것 | 다음 앱이 하는 일 |
|---|---|---|
| Claude (승인 채널) | 턴 감시(`turnResultSeen`, CLI 상태), 모드 브리지 등록, 바인딩 | 이전과 같다: `initialize`만 보내고 `pending_permission_requests`와 이어 받은 `control_request`로 카드를 다시 낸다. |
| Codex app-server (`onRequest`) | thread·turn id, 답을 기다리는 호출(`rpc`)과 번호, 대기 중인 승인 요청 원문, 승인에 쓸 파일 변경, 사용량, 바인딩 | `initialize`·`thread/*`·`turn/start`를 다시 보내지 않는다. 요청 원문을 다시 받아 카드를 내고, 답은 같은 JSON-RPC id로 간다. 시작 시간 초과(15초)는 아직 준비되지 않은 턴에만 적용된다. |
| Codex `exec --json` | 바인딩 | 프롬프트를 다시 쓰지 않고(이전 앱이 쓰고 닫았다) 이어 받은 출력만 읽는다. 이 모드에는 카드가 없다. |
| ACP (opencode, Hermes) | 세션 id, 답을 기다리는 호출과 번호, 남은 설정·설정 목록(한도 안), `session/cancel` 원문, 열린 도구 호출, 대기 중인 권한·질문(`session/request_permission`, `elicitation/create`) 원문 | `initialize`·세션·설정·프롬프트를 다시 보내지 않는다. Hermes의 세션 읽기와 clarify 설정(`hermes config`)도 하지 않는다. 요청 원문으로 카드를 다시 낸다. 중지는 남긴 `session/cancel`을 쓴다. |
| pi | 턴 상태(`agent_start`~`agent_end`, 압축·재시도, 진행 중인 `ask_user` 호출), 대기 중인 대화 상자 원문, 입력을 이미 닫았는지 | `get_state`와 프롬프트를 다시 쓰지 않는다. 대화 상자를 카드로 다시 내고, 턴이 끝나고 조용해지면 입력을 닫는다(이미 닫혔으면 다시 쓰지 않는다). |
| Antigravity (`agy -p`) | (없음) | 프롬프트를 다시 쓰지 않고 이어 받은 출력만 읽는다. 턴이 끝난 뒤의 권한 카드는 이어 받은 출력에서 거절된 작업만 담는다. |

- **Mighty 연결**: 바인딩(`mighty-terminal`·위임·`mighty-workspace` MCP, Claude와 Codex)은 같은 토큰으로 새 앱에 다시 묶인다(`AgentIoBindings::adopt`: 같은 창·워크스페이스·에이전트, 64자리 소문자 16진수, 다른 창이 쥔 토큰이 아니어야 한다; 이전 바인딩처럼 다음 실행·창 닫기·앱 종료에 철회된다). 새 앱은 CLI 인자도 설정 파일도 새로 만들지 않는다(CLI와 MCP 서버가 이미 가지고 있다). 맥의 Agent IO 소켓은 데이터 폴더로 정해져 같고, Windows는 앱마다 새 파이프 이름을 쓰므로 새 앱이 이전 앱의 이름도 함께 듣는다(`NamedPipeListener::agent_io_named`, 첫 인스턴스만 — 다른 프로세스가 가진 이름은 거절되고 그 실행은 도구 없이 이어진다). Claude의 모드 브리지(활동·사용량·다이어그램)는 같은 id·토큰·URL로 다시 등록되고, 새 앱은 그 루프백 포트를 다시 연다(`ModBridge::adopt`; 이미 다른 포트로 시작했으면 그 옆에 하나 더; 포트를 열 수 없으면 그 실행은 브리지 없이 이어진다). 토큰은 백그라운드 봇 meta로만 건네지고, 다른 토큰 검사는 그대로다.
- **위임된 자식 창**: 계속 두고, 다음 앱이 `DelegationRunHooks::adopted`로 위임에 알린다. 코디네이터는 이를 같은 실행이 이어지는 것으로 기록한다(`child_run_adopted`): 시작할 때의 "앱 종료로 끊긴 실행" 정리가 먼저 와서 자식이 중단되었으면 다시 실행 중으로, 부모가 기다리던 실행이었으면 계속 기다린다; 이어 받기가 먼저 오면 그 정리가 이 자식을 건너뛴다. 끝나면 평소처럼 보고(REPORT.md)·자동 커밋·알림·worktree 흐름을 탄다. Codex·Antigravity 자식의 worktree 루트도 다시 정한다.
- **한계**: 앱을 닫기 직전에 시작된 도구 줄이나 메시지는 다음 앱에서 끝부분만 보일 수 있다(출력 파서는 `resumeAt`부터 새로 읽는다). Antigravity가 앱을 닫기 전에 거절된 작업은 턴 뒤의 권한 카드에 나오지 않는다. 대기 요청의 카드 id는 새로 정해진다. 셸 명령 실행과 샌드박스 실행(프록시·게이트가 앱의 것)은 여전히 끝난다. 실제 각 CLI로는 확인하지 않았다(가짜 CLI로만 확인).

## 한계(0.6.0)

- 다시 붙는 실행은 로컬 에이전트 창의 실행이다(MC-38부터 모든 에이전트, 위임된 자식 창 포함). 셸 명령 실행과 샌드박스 실행은 백그라운드 봇에서 돌아도 계속 두기로 앱을 닫으면 끝난다.
- 실제 Claude CLI가 실행 도중의 두 번째 `initialize`에 `pending_permission_requests`로 답하는지는 유료 실행으로 확인하지 않았다. 답하지 않거나 거부해도 다시 붙은 채널은 실패로 끝내지 않고, 이어 받은 출력의 `control_request`로 카드가 나온다.
- 터미널은 창을 처음 열 때 돌려받는다. 앱을 다시 연 뒤 한 번도 보이지 않은 셸 창의 터미널은 그때까지 백그라운드 봇에서 계속 돈다.
- 백그라운드 봇의 `--headless`는 백그라운드 봇을 끝나지 않게 띄울 뿐이다(호스트·실행 엔진이 없어 MC-9 명령을 받지 않는다). 창 없이 앱 전체를 돌리는 것은 아래의 헤드리스 서버(`MightyCode --server`)다.
- 설정의 "메모리"는 백그라운드 봇이 보관 중인 출력의 크기다(프로세스 RSS가 아니다).

## 헤드리스 서버 (`MightyCode --server`)

> MC-3의 마지막 항목, 0.6.0. 구현: `native/tauri/src-tauri/src/server/`(`mod.rs` 실행 모드·창·종료, `handoff.rs` 한 프로필에 앱 하나, `login.rs` 로그인 항목), `main.rs`(`open_main_window`, `RunEvent::Reopen`·`ExitRequested`), `control/`(`server.status`·`server.stop`·`app.show`, CLI의 `mighty server …`), 순수 부분은 `crates/mighty-core/src/control/{protocol,cli}.rs`. 위키 "헤드리스 서버 모드와 SSH 원격 서버 설치 설계 (v0.6.0)".

백그라운드 봇이 프로세스와 바이트만 맡는 것과 달리, 헤드리스 서버는 **앱 전체를 창 없이** 돌린다: 호스트, 실행 엔진, 휴대폰 릴레이와 직접 연결, 제어 API(MC-9), 미러 호스트, MC-32 예약과 트리거, MC-3 백그라운드 봇 연결. 각각 창과 함께 시작할 때와 똑같이 저장된 설정대로 시작한다.

- **플래그**: 앱은 `MightyCode --server [--profile <절대 경로>]`. 백그라운드 봇의 `MightyCode --daemon [--headless]`와 헷갈리지 않도록 앱 쪽 이름은 `--server`다(앱은 `--headless`·`--daemon`을 거부하고, `--daemon`은 `exe_mode`에서 먼저 갈라진다). 스모크·`--remote-debugging-port`와 함께 쓸 수 없다.
- **시작**: setup이 웹뷰 창, 네이티브 표면(맥의 터미널 뷰), 펫을 만들지 않는다. 맥은 activation policy를 Accessory로 둔다(Dock 아이콘·메뉴 막대 없음). host.log에 `headless: started (pid …, profile …)`. 창을 찾는 코드는 모두 없음을 견딘다: 페이지로의 push는 갈 곳이 없고, 대화 상자는 페이지가 생길 때까지 기다리며(`frame::page_ready`가 다시 보인다), 포트·PR 읽기(`attention`)는 창이 보일 때만 하고, 주의 표시는 "아무도 보고 있지 않음"(`attention::set_front(false)`)으로 모든 창을 표시한다. 메뉴는 설치해 두지만 Accessory에서는 보이지 않는다.
- **창 나중에 만들기**(같은 프로세스): `server::show_window`가 메인 스레드에서 `open_main_window`를 부른다 — 시작할 때와 같은 빌더(같은 nonce·데이터 폴더·네비게이션 규칙)로 창을 만들고, 세션 종료 감시, 포커스 감시, 네이티브 표면 팩토리, 펫, `SurfaceManager`를 그때 붙인다. 맥은 Regular로 바꾼다. 들어오는 길: 맥의 `RunEvent::Reopen`(Dock, Finder에서 다시 열기), 같은 프로필의 두 번째 시작(아래), `mighty server show`, 알림 누르기·휴대폰 연결 승인·`mightycode://` 링크(`server::bring_forward`).
- **한 프로필에 앱 하나**(`server/handoff.rs`): 인자를 읽은 직후, 상태를 읽기 전에 프로필의 제어 API에 `server.status`를 묻는다(엔드포인트 파일이 없으면 묻지 않고, 스모크에서는 하지 않는다). `--server` 시작은 어떤 앱이든 답하면 0으로 끝난다. 창과 함께 시작한 앱은 답한 앱이 창 없이 시작한 것이면 `app.show`를 보내고 0으로 끝난다(그 앱이 종료 중이라 거절하면 그대로 시작). 창 있는 앱끼리는 예전 그대로다(맥의 LaunchServices와 쓰기 정책). 연결을 받았지만 답하지 않거나 모르는 명령이라고 답한 앱(이전 버전)도 실행 중으로 본다. 맥에서 같은 번들의 다른 앱이 보이면 `--server`는 읽기 전용으로 돌지 않고 끝난다.
- **창 닫기와 ⌘Q**: 창 없이 시작한 앱의 창을 닫으면(`CloseRequested`) 닫지 않고 숨긴다 — 서버는 계속 돌고 맥은 다시 Accessory. 숨긴 창은 "보이지 않음"으로 세어 백그라운드 봇의 종료 질문에서 창 없음과 같다. 다시 보이면 같은 창(같은 웹뷰·네이티브 뷰)이 나온다. 그 창에서 ⌘Q(`ExitRequested`, 창이 보일 때만)는 "서버를 멈출까요?" — **창만 닫기**(기본) / **서버 멈추기** / **취소**를 묻고, 멈추기면 이어서 백그라운드 봇의 계속 두기 질문(작업이 있을 때)을 거친다. 창이 보이지 않을 때의 `ExitRequested`(로그아웃)는 막지 않는다.
- **멈추기**: `mighty server stop [--stop-all]`(`server.stop`: 답을 먼저 보내고 150ms 뒤), SIGTERM·Ctrl+C(맥), Ctrl+C·Ctrl+Break·콘솔 닫기(Windows, 콘솔이 있을 때)는 `app.exit(0)`로 평소의 `RunEvent::Exit` 정리(설치 대기 업데이트, 터미널, 실행, 마지막 저장)를 탄다. **백그라운드 봇의 작업**: `--stop-all`이면 모두 멈추고, 아니면 "앱을 닫아도 작업 계속"이 켜져 있을 때만 계속 둔다(창 없이 닫는 경우의 설정 뜻과 같다; 꺼져 있으면 백그라운드 봇에서 이 앱의 작업이 돌지 않으므로 정할 것이 없다). 안전한 기본값으로 이것을 골랐다: 사람이 켠 설정만 작업을 남기고, 끈 상태에서는 아무것도 남지 않는다.
- **CLI**: `mighty server start [--profile]`은 이미 답하는 앱이 있으면 그 상태에 `alreadyRunning: true`를, 없으면 실행 파일을 `--server`로 detached 시작(맥은 새 세션, Windows는 CLI의 job 밖)하고 제어 API가 답할 때까지(60초) 기다려 상태를 JSON으로 찍는다(시간 초과는 끝 코드 2와 pid). `mighty server status`는 `{running, mode: headless|windowed, startedHeadless, window: none|hidden|shown, version, pid, uptimeSeconds, dataDir, daemon, startAtLogin}`; 실행 중인 앱이 없으면 `{"running": false}`와 끝 코드 1. `mighty server stop`은 답을 받은 뒤 엔드포인트가 사라지고 그 pid가 끝날 때까지(60초) 기다린다(곧바로 `server start`해도 옛 앱의 마지막 저장과 겹치지 않도록); 실행 중인 앱이 없으면 `{"stopped": false}`와 0. `mighty server show`는 `app.show`. `mighty server ssh-pair`(MC-33)는 `server.sshPair`: 다른 컴퓨터의 Mighty Code가 ssh로 이 명령을 실행해 이 앱의 루프백 SSH 터널 호스트를 시작하고 일회용 페어링 코드 `{port, code, version}`를 받는다([remote-workspaces.md](remote-workspaces.md)의 "Mighty Code 서버"). 설치한 `mighty` 스크립트는 `server`도 `--cli`로 넘긴다. 다른 명령(`status`, `agent new/send/wait`, `events` …)은 호스트 안의 제어 API로 가므로 그대로 동작한다.
- **로그인할 때 창 없이 시작**(설정 › 일반 › 백그라운드 작업, 기본 꺼짐, `server/login.rs`): 켜져 있다는 것은 항목이 있다는 뜻이고 매번 디스크·레지스트리에서 읽는다. 맥은 `~/Library/LaunchAgents/dev.mightycode.native.server.plist`(`--profile`이면 레이블 끝에 경로의 FNV-1a 16자리): `ProgramArguments` = 앱 실행 파일과 `--server`(와 `--profile`), `RunAtLoad`, `ProcessType` Interactive, `KeepAlive` 없음(멈춘 서버는 다음 로그인까지 멈춰 있다). 임시 파일에 쓰고 rename, 0644. `launchctl`은 부르지 않아 다음 로그인부터 적용된다. Windows는 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 값 `Mighty Code (server)`(프로필이면 `Mighty Code (server <16 hex>)`) = `"<exe>" --server [--profile "<폴더>"]`, 한 번의 쓰기와 값 삭제(`CurrentUserRegistry::delete_value`). 앱이 기계를 바꿀 수 있을 때만(`may_change_machine`) 바뀐다. 같은 상자에 지금 이 앱이 어떻게 도는지(창 없이 시작한 서버의 PID·가동 시간, 또는 창과 함께)를 보인다.
- **예약을 위한 시작**(MC-39, `MightyCode --server --for-schedules [--profile]`): "앱이 꺼져 있어도 예약·트리거 실행"을 켜면 OS가 다음 예약 시각(또는 MC-103: 트리거의 다음 확인 시각)에 이 인자로 앱을 시작한다(맥 LaunchAgent `<identifier>.schedule[.<프로필 표시>]`, Windows 작업 스케줄러 `Mighty Code schedule[ <프로필 표시>]`). 프로필에 앱이 이미 돌면 위의 넘겨주기대로 0으로 끝나고(그 앱의 타이머가 실행한다), 아니면 헤드리스 서버로 돌다가 실행·카드·대기열·터미널·창·휴대폰 요청 없이 5분이 지나면 다음 깨우기를 등록하고 `server::stop`(백그라운드 봇 작업은 위의 멈추기 규칙)으로 끝난다. 로그인할 때 창 없이 시작이 켜져 있으면 끝나지 않는다. 맥에서 launchd가 띄운 프로세스는 곧바로 같은 인자의 detached 복사본(새 세션, launchd 표시 변수만 뺀 환경)에게 넘기고 끝난다 — 다음 깨우기 등록의 `launchctl bootout`이 그 작업을 끝내 버리지 않도록. `server.status`에 `forSchedules`가 있다. 자세한 것은 [automation.md](automation.md#앱이-닫혀-있을-때).

### 한계

- 창 없이 시작한 앱에서 터미널 창의 셸은 그 창을 처음 보일 때 시작한다(창과 함께 시작해도 보이지 않은 창은 그렇다). 백그라운드 봇이 계속 둔 셸은 창이 그 창을 열 때까지 백그라운드 봇에서 돌고, 그 사이 `mighty pane read`에는 이 앱이 시작한 뒤의 출력만 보인다. 창을 닫은(숨긴) 뒤에도 실행 중인 셸은 계속 돌고 읽힌다.
- 창은 닫으면 숨길 뿐이라 웹뷰가 메모리에 남는다(다시 보일 때 같은 창·네이티브 뷰를 쓰기 위해).
- 창 없이 도는 동안 확인이 필요한 대화 상자 중 휴대폰 연결 승인만 창을 연다. 다른 것(이전 버전 백그라운드 봇 질문 등)은 창이 열릴 때까지 기다린다.
- 창에서 "업데이트하고 다시 시작"을 누르면 다시 시작한 앱은 창과 함께 뜬다. 멈출 때 설치되는 업데이트는 다시 시작하지 않는다(`--relaunch 0`).
- Windows: 릴리스 빌드는 콘솔이 없어 콘솔 신호를 받지 않는다(`mighty server stop`을 쓴다). 창이 없는 동안의 로그오프는 세션 종료 감시(창에 붙는다)를 거치지 않는다. Windows 두 번째 실행의 넘겨주기와 Run 키는 이 Mac에서 크로스 빌드할 수 없어 코드로만 검토했다.

## 검사

- `cargo test -p mighty-core --lib daemon`: 프로토콜 왕복과 한도, 링 버퍼(잘림, 글자 경계, 커서로 한 번씩), 유휴 시계.
- 헤드리스 서버: `cargo test -p mighty-core --lib control`(`server.status`·`server.stop`·`app.show` 왕복, `mighty server …` 인자), `cargo test -p mightycode --bin MightyCode -- server:: args:: control::`(`--server` 인자, 넘겨주기 결정, 멈출 때 백그라운드 봇 작업의 선택, LaunchAgent plist 글자와 임시 폴더의 쓰기·지우기, Run 키 값과 가짜 레지스트리, 실제 소켓과 가짜 앱으로 `server start`(시간 초과·이미 실행 중)·`status`·`show`·`stop`(pid 끝 대기), 실행 중인 서버로의 넘겨주기). 실제 앱 실행 파일은 띄우지 않는다.
- `cargo test -p mighty-run --test daemon`: 메모리 전송과 가짜 호스트로 서버·클라이언트·소유자 전환. 토큰·hello·다른 프로토콜 거부, 줄 한도, 실행 출력과 종료와 release, stdin·kill, 놓은 터미널이 다음 앱에 한 번만 다시 그려짐, 작은 링의 잃은 바이트, 백그라운드 봇이 죽으면 자식이 끝남으로 읽히고 새 작업은 앱 안에서 돎, 백그라운드 봇 없을 때 이전과 같음, 유휴 종료, shutdown, 계속 두기에서 다시 붙을 실행만 남기고 `resumeAt` 남기기.
- `cargo test -p mighty-run --test daemon_adopt`: 실제 자식(가짜 CLI, 운영체제의 프로세스 호스트)을 메모리 백그라운드 봇이 소유한 채로, 첫 앱의 Claude 실행이 답하지 않은 승인을 기다리는 동안 계속 두기로 놓고, 다음 앱이 `RunService::adopt`로 받아 승인 카드를 다시 받고 답하며, 프롬프트는 한 번만 갔고(첫 앱) 사용자 기록도 새로 붙지 않으며 창이 완료로 끝나는지 본다. 놓은 뒤 엔진의 정리가 stdin을 닫아 실행을 끝내지 않는 것도 여기서 확인한다.
- `cargo test -p mighty-run --test daemon_adopt_agents`(MC-38): 같은 방식으로(첫 앱의 실행은 오류 없이 멈춤으로 끝난다) Codex 승인 app-server(카드가 돌아오고 답하며, 다음 앱은 핸드셰이크·thread·turn을 다시 쓰지 않고, 바인딩이 다음 앱의 팩토리에 넘어간다), 위임된 자식의 Codex `exec --json`(이전 앱이 멈춘 곳부터 읽고, 프롬프트는 한 번, 위임이 `adopted`와 끝을 듣는다), Antigravity 스트림, opencode의 승인과 질문(다음 앱은 `initialize`·세션·프롬프트를 다시 쓰지 않고 답은 한 번), pi의 `ask_user` 대화 상자(`get_state`·프롬프트 한 번, 턴 뒤 입력 닫기), 그리고 백그라운드 봇이 더는 가지지 않은 실행은 새로 띄우지 않고 오류(`run.error.keptRunGone`)로 끝남. `cargo test -p mighty-run --test mod_bridge a_later_bridge`: 다음 앱의 브리지가 이전 등록을 같은 포트로 다시 받고 잘못된 등록은 거절. `cargo test -p mighty-delegation --test agent_io a_kept_runs_binding`: 같은 토큰으로 다시 묶고 이전 파이프 이름도 들으며, 다른 워크스페이스·에이전트·창의 토큰과 형식이 틀린 토큰은 거절, 철회는 그대로. `cargo test -p mighty-delegation --test coordinator a_childs_run`: 자식의 이어 받은 실행이 정리 순서와 상관없이 실행 중으로, 부모가 기다리던 것으로 남음.
- `cargo test -p mighty-run --test tool_permission`: 다시 붙은 채널이 프롬프트를 쓰지 않고, `pending_permission_requests`의 카드를 한 번만 보이고, 두 번째 `initialize`를 거부하거나 답하지 않는 CLI에도 실패로 끝내지 않음.
- `cargo test -p mighty-platform-macos --lib agent_io`: 소켓 경로·권한, 두 번째 리스너 거부, 잠금(한 명만, 링크 따라가지 않음). Windows는 같은 검사가 `mighty-platform-windows`에 있다.
- `cargo test -p mightycode --test daemon`(맥): 빌드한 `MightyCode --daemon --profile <임시 폴더>`를 실제로 띄워, 파일 권한, 두 번째 백그라운드 봇, 실제 소켓으로 `/bin/sh` 실행, 앱이 놓은 사이 나온 출력이 다음 앱에 정확히 한 번 이어짐, 다른 프로토콜 거부, shutdown 뒤 엔드포인트 정리, SIGKILL로 죽은 백그라운드 봇의 자식을 다음 백그라운드 봇이 끝냄을 본다. 사용자의 데이터 폴더는 쓰지 않는다.
