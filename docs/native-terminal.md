# Mac 네이티브 터미널

Mac의 로컬 Shell 실행 창은 Ghostty의 Metal 렌더러와 PTY를 사용하는 대화형 터미널이다. 입력을 별도 메시지 카드로 보내지 않고 화면에 직접 입력한다. 셸 안에서 `cd`로 이동한 폴더, 환경 변수와 실행 중인 프로그램은 같은 터미널에서 계속 유지된다.

## 사용 범위

- 워크스페이스 제목줄의 `+` 메뉴에서 터미널을 선택하거나 `⌘T`로 실행 창을 추가한다. 터미널 창이 이미 있으면 그 자리에 탭으로 들어간다.
- 워크스페이스 폴더에서 셸을 시작한다. 저장되어 있던 명령 초안을 자동 실행하지 않는다.
- Enter, Tab, 방향키, Ctrl+C/Ctrl+D, 텍스트 선택과 복사·붙여넣기, 스크롤, 전체 화면 TUI를 Ghostty가 처리한다.
- 창 크기를 바꾸면 터미널 행·열과 PTY 크기도 갱신한다.
- 레이아웃·워크스페이스를 바꿔도 세션별 화면과 셸을 유지한다. 창을 닫거나 앱을 종료하면 그 터미널도 종료한다.
- 앱 종료 후 셸 프로세스를 복구하지는 않는다. 다시 열면 새 셸을 시작한다.

이번 전환은 사용자 선택에 따라 Mac 로컬 터미널에 적용한다. AI 채팅의 모델·권한·첨부 입력은 계속 기존 실행기를 사용한다. Windows 명령은 기존 요청별 실행을 유지한다.

## Codex 대화 복원 (MC-325)

Codex CLI 0.176.0의 OSC 7577 보고(`codex-rs/tui/src/app/terminal_resume.rs`, `codex-rs/arg0/src/lib.rs`, 태그 `rust-v0.176.0`)를 받아, 복원한 터미널 창에서 같은 Codex 대화를 다시 연다. 코드는 `crates/mighty-terminal/src/resume.rs`(형식·검증), `pane.rs`(토큰·복원), `src-tauri/src/terminal_resume.rs`(저장)에 있다.

- **토큰:** Unix의 로컬 Shell 창이 셸을 새로 시작할 때마다 OS 난수 32바이트로 만든 43자 URL-safe 토큰을 `OSC7577_TOKEN`으로 넣는다. 토큰은 호스트 메모리와 그 셸의 환경에만 있고 상태 파일·로그·페이지·휴대폰에 보내지 않는다. 앱이 물려받은 `OSC7577_TOKEN`·`PROGRAM_RESUME_TOKEN`은 모든 셸 창과 에이전트 터미널 명령의 환경에서 지운다. SSH 창, 에이전트 터미널, Windows에는 넣지 않는다.
- **보고 형식:** `ESC ] 7577 ; pid=<pid>:time=<초>:argv=<b64 실행 파일>,<b64 resume>,<b64 thread id>[,<b64 --no-daemon>][:cwd=<b64 폴더>]:mac=<hex> ESC \`, 지울 때는 `…:clear=1:mac=…`. MAC은 `sha256("<본문>:<토큰>")`의 소문자 hex이고 전체는 2048바이트 이하다. 호스트의 스캐너(`OscScanner`, `Kinds::RESUME`)가 PTY 출력에서 읽고, 상수 시간으로 MAC을 비교하며, 이전보다 오래된 `time`은 버린다.
- **등록 조건:** 실행 파일 이름이 `codex` 또는 `codex-<target>`이고, 절대·정규 경로이며, root나 현재 사용자 소유의 실행 가능한 일반 파일이어야 한다. 창 폴더·보고한 작업 폴더와 그 git 작업 트리 안이거나, 파일·상위 폴더 중 하나가 누구나 쓸 수 있으면 받지 않는다(받지 않으면 이전 등록도 지운다). 받은 등록은 실행 파일의 SHA-256과 함께 `<데이터 폴더>/terminal-resume.json`(0600)에 창별로 저장한다. 창의 저장 상태는 페이지·휴대폰·원격 미러로 그대로 나가므로 여기에 두지 않는다. 창이 상태에서 빠지면 그 항목도 지우고, 최대 64개를 둔다.
- **복원:** 셸이 새로 시작될 때(백그라운드 데몬이 이전 셸을 돌려준 경우는 제외) 등록이 있으면 실행 파일을 다시 검사하고 해시가 같을 때만, 셸이 첫 출력을 낸 뒤 `cd '<폴더>' && '<실행 파일>' resume '<thread id>'`를 입력하고 Enter를 보낸다. 묻지 않고 실행한다. 사용자가 그 창에서 직접 Codex를 띄웠고, 등록은 그 창 토큰의 MAC으로 인증되었기 때문이다. 등록은 한 번 쓰면 지운다. 다시 연 Codex가 새 토큰으로 다시 등록한다. 셸이 sh·bash·zsh·fish·dash·ksh가 아니거나 검사에 실패하면 아무것도 입력하지 않고 호스트 로그에 한 줄 남긴다.
- **지우는 때:** Codex의 `clear=1`(`/quit` 등), 사용자가 셸을 끝냈을 때. 앱 종료로 셸을 닫을 때는 지우지 않는다.
- **한계:** 데몬이 이전 셸을 돌려준 창은 새 토큰을 모르는 셸이라 그 뒤의 보고를 받지 못한다(셸을 다시 시작하면 다시 동작). Homebrew처럼 버전마다 경로가 바뀌는 설치는 Codex를 업데이트하면 이전 등록을 실행하지 않는다.

## 에이전트 터미널 창

- Claude·Codex 에이전트 창이 `run_in_terminal` 도구로 처음 명령을 실행하면 전용 터미널 창이 열린다. 에이전트 창마다 하나이며 이후 명령도 같은 창에 표시된다.
- **자리(MC-579):** 워크스페이스에 터미널 창(셸이나 다른 에이전트의 터미널)이 있으면 그 그룹의 탭으로 들어가고(`mighty_core::add_pane::terminal_group`), 없으면 에이전트 창 오른쪽에 열린다. ⌘T나 `+` 메뉴로 여는 셸도 같은 규칙을 쓴다. 탭 줄의 `+`로 열면 그 그룹에 열린다.
- **포커스:** 저절로 열린 창은 그룹에서 보이던 탭 뒤에 놓이고, 선택된 창·보이는 탭·홈 화면·포커스 배치를 바꾸지 않는다. 뒤에 있는 동안에는 탭의 실행 중 표시로 알린다. 페이지(`layout/Layout.tsx`)는 분할과 탭 그룹을 따로 그려, 옆에 분할이 생기거나 없어져도 입력하던 창의 요소를 다시 만들지 않는다.
- **저절로 닫힘:** 저절로 열린 창은 실행 중인 명령이 없어지면 닫힌다(`Terminals::close_ended`). 에이전트의 일이 끝났으면 5초 뒤, 아직 일하면 다음 명령이 창을 다시 열지 않도록 30초 뒤다. 종료 코드는 보지 않는다. 사용자가 그 창을 쓰고 있으면 닫지 않고, 사용자가 연 창(제목줄 단추, 코드 블록 실행)은 저절로 닫지 않는다. 닫혀도 출력은 남는다.
- 명령마다 별도 PTY를 만들어 사용자 셸로 워크스페이스 폴더에서 실행한다. 각 명령은 자기 세션·프로세스 그룹의 리더이므로 중지 신호와 Ctrl+C가 그룹 전체에 간다. 명령 앞에는 `$ <명령>` 머리줄을 흐리게 표시한다.
- 화면은 같은 Ghostty 렌더러를 쓴다. PTY는 앱이 소유하고, Ghostty surface는 host-managed(in-memory) 백엔드로 출력만 그린다.
- 입력한 키(Ctrl+C, 프롬프트 응답)는 아직 실행 중인 가장 최근 명령의 PTY로 간다. 실행 중인 명령이 없으면 버린다. 입력은 tty 에코로 기록되므로 에이전트의 `read_latest_output`에도 나타난다. 에코를 끈 입력(비밀번호)은 나타나지 않는다.
- 터미널 창이나 에이전트 창을 닫아도 프로세스는 계속 실행된다. 에이전트 창 제목줄의 터미널 버튼(터미널 창 열기)으로 같은 화면을 다시 열고, 새 명령이 시작될 때도 다시 나타난다. 앱을 종료하면 프로세스 그룹을 종료한다. 이 창은 상태 파일에 저장하지 않는다.

## Orca 확인 결과

이 프로젝트에서 참고한 [Orca ADE의 공식 터미널 문서](https://www.onorca.dev/docs/terminal)는 xterm.js 기반이라고 명시한다. Ghostty는 테마·폰트·커서 설정 가져오기에 사용한다. 검색에 나타나는 동명의 다른 Orca 터미널 프로젝트와 구별해야 한다.

Mighty Code는 사용자가 요청한 Ghostty 엔진을 직접 네이티브 앱에 연결한다. Ghostty의 [공식 구조 설명](https://ghostty.org/docs/about)에서 설명하는 C ABI, 네이티브 AppKit 화면과 Metal 렌더링을 사용한다.

## 의존성과 빌드

0.5부터 터미널은 Rust(`native/tauri/crates/mighty-platform-macos`)가 libghostty의 C API를 직접 부른다. 0.4 Swift 앱의 wrapper(`Lakr233/libghostty-spm`, SwiftPM)와 그 의존성(`MSDisplayLink` 등)은 MC-125에서 앱과 함께 지웠다.

- 미리 빌드한 라이브러리: `GhosttyKit.xcframework.zip`. 주소와 SHA-256은 `native/tauri/vendor/ghostty/GhosttyKit.pin`에 고정하고, `scripts/fetch-ghosttykit.sh`가 받아 검증한다(SHA-256 `bd9bba3b95652900e87a6a0f190f33d82a1d8e42d1c0119c330072be361385da`).
- Ghostty 소스 기준: `c4e16970a803b170e352432424f44192cb59f3ac`(`native/tauri/vendor/ghostty/Ghostty.ref`).
- terminfo와 shell integration은 `native/tauri/vendor/ghostty/`에 있고, `scripts/build-tauri-macos.sh`가 앱 번들에 복사하며 `native/licenses`의 라이선스 고지를 함께 넣는다. 설치된 Ghostty 앱이나 개발용 checkout을 런타임 경로로 참조하지 않는다.

첫 빌드는 네트워크가 필요하다. GhosttyKit의 macOS surface가 PTY와 셸을 소유하고, Rust 쪽은 화면 수명주기와 키·마우스·IME·포커스·크기 변경을 연결한다. 숨은 터미널을 잠시 화면에서 분리하는 동작과 실제로 종료하는 동작은 구별한다. 사용자 Ghostty 전역 설정은 자동으로 불러오거나 변경하지 않는다.

## 검증

앱의 스모크 검사에 터미널 검사가 있다(`native/tauri/src-tauri/src/smoke_terminal.rs`, Mac은 Ghostty 변형: TTY와 크기, OSC 7 폴더와 제목, Ctrl+C, 크기 바꾸기, 다시 시작, 빈 화면이 아닌 스냅숏). 실제 화면과 Metal 렌더링을 쓰므로 로그인된 macOS GUI 세션이 필요하다. 실행 방법은 [native/tauri/README.md](../native/tauri/README.md)에 있다.
