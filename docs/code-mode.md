# Claude 코드 모드 (실험): 쓸 때와 안 쓸 때

> 코드: `native/tauri/crates/mighty-run/src/code_mode.rs`. 테스트: `native/tauri/crates/mighty-run/tests/code_mode.rs`, `native/tauri/crates/mighty-run/tests/code_mode_continued.rs`, `native/tauri/crates/mighty-run/tests/code_mode_refusal.rs`, `native/tauri/crates/mighty-run/tests/code_mode_ssh.rs`, `native/tauri/crates/mighty-run/tests/code_mode_ssh_told.rs`, `native/tauri/crates/mighty-run/tests/code_mode_ssh_nested.rs`, `native/tauri/crates/mighty-run/tests/code_mode_ssh_long_record.rs`, `native/tauri/crates/mighty-run/tests/code_mode_ssh_other_clis.rs`, `native/tauri/crates/mighty-run/tests/code_mode_pane.rs`, `native/tauri/crates/mighty-core/tests/terminal_code_mode.rs`, `native/tauri/crates/mighty-core/tests/pane_code_mode.rs`. 일감: MC-194(묶음), MC-195(판단), MC-196(코드 모드 세션 이어가기), MC-197(터미널 창 스위치), MC-199(실물 표본), MC-200(거절 안내), MC-205(SSH 워크스페이스), MC-215(SSH 창 알림), MC-219(SSH 가장 새 줄), MC-204(에이전트 창의 새 세션 스위치).
> 조사일 2026-12-02, Claude Code 2.1.334. 출처: [공식 문서](https://code.claude.com/docs/en/code-mode)와 아래 "재 본 것".

코드 모드는 Claude Code 2.1.323에 들어온 실험 기능이다. Claude가 도구를 하나씩 부르는 대신 JavaScript 한 덩어리를 써서 여러 도구 호출을 한 번에 실행한다. 그 코드는 `REPL`이라는 도구 하나로 실행되고, 코드 안의 셸 명령·파일 편집·MCP 호출은 원래 도구 이름(`Bash`, `Edit` 등)으로 권한 규칙과 `PreToolUse` 훅을 거친다. 실험 기능이라 언제든 바뀌거나 없어질 수 있다.

## 설정이 세션 단위다

- 환경 변수 `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE` 하나로 켜고 끈다(`1` 켬, `0` 끔). 플래그와 슬래시 명령은 없다.
- 사용자 범위(셸, `~/.claude/settings.json`의 `env`)에서만 켤 수 있다. 프로젝트 설정 파일의 값은 무시된다.
- 한 곳이라도 `0`이면 다른 곳의 `1`보다 우선한다.
- 세션을 새로 시작해야 바뀐다. 코드 모드로 진행한 세션은 코드 모드를 켠 채로만 이어갈 수 있다.
- `claude --print`(앱이 쓰는 헤드리스 실행)는 변수가 **`--settings`의 `env`** 로 올 때만 코드 모드를 연다. 프로세스 환경에 `1`이 있는 것만으로는 열리지 않는다.

그래서 앱은 사용자의 `~/.claude/settings.json`을 바꾸지 않는다. 바꾸면 앱 밖의 모든 세션이 함께 바뀐다. 앱은 **실행마다** 그 실행의 환경 변수와 `--settings`로 정한다.

## 판단

`code_mode::Launch`가 한 실행을 나타내고, `decide()`가 쓴다(`Use`)와 안 쓴다(`Skip(이유)`)를 돌려준다. `apply()`는 그 판단을 실행의 환경에 적는다.

| 실행 | 판단 | 실행에 적는 값 |
| --- | --- | --- |
| 헤드리스: 에이전트 창(코드 모드 세션 이어가기와 새 세션 스위치는 아래 줄), 루프, 봇, 위임 자식, 한 번짜리 읽기(모델 목록, 조언, 작업 지도, 커밋 메시지) | `Skip(Headless)` | 환경에 `0` |
| 에이전트 창에서 사람이 시작하는 새 Claude 세션, 실험실 스위치를 켰고 앱이 찾은 CLI가 2.1.323 이상이거나 버전을 모름 (MC-204) | `Use` | 환경에 `1`, `--settings`의 `env`에 `1` |
| 위와 같은 새 세션, 스위치가 꺼짐(기본) | `Skip(NotChosen)` | 환경에 `0` |
| 위와 같은 새 세션, 스위치를 켰지만 앱이 찾은 CLI가 2.1.323 미만 | `Skip(VersionTooOld)` | 환경에 `0` (스위치 설명이 까닭을 알림) |
| 코드 모드로 진행한 세션을 이어가는 에이전트 창 실행 (MC-196) | `Use` | 환경에 `1`, `--settings`의 `env`에 `1` |
| SSH 워크스페이스의 Claude 실행 | `Skip(Headless)` | `0`을 먼 쪽에 전달(`ssh::FORWARDED_ENV`) |
| SSH 워크스페이스의 Codex·pi·Antigravity 실행 | 해당 없음 | 이 컴퓨터의 값은 보내지 않음: 먼 쪽 머신의 값 그대로 |
| SSH 워크스페이스에서 세션을 이어가는 Claude 실행 (MC-205) | 먼 쪽이 정함 | 먼 쪽 기록에 코드 모드 줄이 있으면 `1`과 `--settings`의 `env`에 `1`, 없으면 `0` |
| 이 컴퓨터의 터미널 창, 사용자가 스위치를 켰고 앱이 찾은 CLI가 2.1.323 이상이거나 버전을 모름 | `Use` | 환경에 `1` |
| 터미널 창, 스위치가 꺼짐(기본) | `Skip(NotChosen)` | 건드리지 않음 |
| 터미널 창, 스위치를 켰지만 앱이 찾은 CLI가 2.1.323 미만 | `Skip(VersionTooOld)` | 건드리지 않음 |
| SSH 기기의 터미널 창, 에이전트 창에 딸린 터미널 | 판단하지 않음 | 건드리지 않음 |

- **헤드리스는 왜 끄나.** 아무도 그 실행에 코드 모드를 고르지 않았기 때문이다. 코드 모드로 만든 세션은 그 뒤로 코드 모드로만 이어갈 수 있어서, 앱이 말없이 켜면 그 세션의 앞날이 묶인다. 그리고 `0`은 다른 곳의 `1`을 이기므로, 사용자의 셸이나 설정에 있는 값이 앱 실행에 새어 들지 않는다. 기술적으로 못 여는 것은 아니다(아래 "재 본 것"). 에이전트 창의 새 세션만은 사람이 실험실 스위치로 고를 수 있다(MC-204, 아래 "에이전트 창의 스위치").
- **이어가는 실행은 왜 켜나 (MC-196).** Claude Code는 코드 모드 세션을 코드 모드 없이 이어가기를 거절한다. 그 세션을 이어갈 길이 그것뿐이다. 실행을 시작할 때 `code_mode::recorded`가 이어갈 세션의 기록(`<Claude 폴더>/projects/*/<세션>.jsonl`)에서 `{"type":"repl-mode","replMode":true}` 줄을 찾는다. 기록의 앞뒤 1 MiB씩만 읽고, 읽은 마지막 줄이 기준이다. 포크한 창의 첫 실행(`--fork-session`)도 원본 세션의 기록으로 같은 판단을 한다.
- **터미널에서 안 쓸 때는 왜 건드리지 않나.** 터미널 창은 사용자의 셸이다. 사용자가 직접 켠 값은 그대로 둔다.
- **버전을 모르면 왜 쓰나.** 앱이 CLI를 아직 찾지 않았거나 못 찾았어도 터미널의 `PATH`에는 `claude`가 있을 수 있다. 코드 모드가 없는 CLI는 이 변수를 무시하므로 넣어서 잃는 것이 없다. 반대로 건너뛰면 스위치를 켰는데도 조용히 안 켜지는 경우가 생긴다.
- **다른 CLI와 셸 창의 명령**(Codex, pi, `kind == "shell"`)에는 아무것도 넣지 않는다.

### SSH 워크스페이스 (MC-205)

세션 기록이 먼 쪽에 있어 앱이 읽지 못한다. 그래서 세션을 이어가는 Claude 실행은 **먼 쪽에서 실행을 시작하는 스크립트가 직접 본다**(`SshLaunch::continuing_script`, `mighty-core`의 `command::run_script_continuing`). `/bin/sh`가 `"${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/projects/*/<세션>.jsonl`에서 `grep -qsF`로 코드 모드 줄(`code_mode::RECORD_LINE`)을 찾고, 찾으면 `repl-mode` 줄 가운데 가장 새 줄(줄 처음이 그 글자인 줄만, `tail -n 1`)이 켜짐인지 본다(MC-219). 켜짐이면 변수 `1`과 `--settings`(실행이 이미 넣던 값에 변수를 더한 것)로, 없으면 원래 실행 그대로 `0`으로 시작한다. 같은 스크립트 안이라 왕복이 늘지 않는다. 새 대화는 볼 기록이 없으므로 스크립트가 전과 같다.

- 이 컴퓨터의 판단(`ran_in_code_mode`)과 같이 가장 새 `repl-mode` 줄을 따른다(MC-219). 줄의 종류는 `RECORD_LINE`의 첫 항목(`"type":"repl-mode"`, `Continued::kind`)으로 알아본다. 코드 모드 줄이 없는 기록은 전처럼 `grep -q` 한 번만 읽고, 있는 기록만 한 번 더 읽는다. 먼 쪽은 기록의 끝 1 MiB를 먼저 보고 거기에 그 줄이 없을 때만 전체를 읽으며(긴 세션도 늦게 시작하지 않는다), 이 컴퓨터는 앞뒤 1 MiB씩만 읽는다. 2 MiB가 넘는 기록에서 가장 새 줄이 가운데에만 있으면 두 쪽이 다를 수 있지만, Claude Code가 차례마다 이 줄을 다시 쓰므로 실제로는 끝부분에 있다.
- 코드 모드로 이어가면 스크립트가 CLI를 시작하기 전에 표준 출력에 정해진 한 줄(`command::CONTINUED_TOLD`)을 쓴다(MC-215). 아래 "창에서 알아보기"를 보라.
- 먼 쪽 로그인 셸의 프로필에서만 `CLAUDE_CONFIG_DIR`을 정했다면 `/bin/sh`가 그 값을 모른다. 그때는 기록을 못 찾아 `0`으로 시작하고 Claude Code가 거절한다.
- `MIGHTY_CODE_MODE`, `MIGHTY_CODE_MODE_SETTINGS` 두 값이 먼 쪽 CLI의 환경에 남는다. 스크립트가 판단을 로그인 셸에 넘기는 데 쓴다.

### 목록에서 알아보기 (MC-211)

"창 추가" → "이어가기…" 목록은 코드 모드로 진행한 Claude 세션의 둘째 줄에 `코드 모드`를 덧붙인다(`2시간 전 · 요청 3개 · Opus 5.5 · 코드 모드`). 그 세션을 고르면 새 창의 실행이 코드 모드를 쓴다는 뜻이다. 표시가 없는 세션을 이어가는 창은 코드 모드를 쓰지 않는다.

- 목록(`mighty-history`의 `resumable`)이 기록의 끝부분(64 KiB, 없으면 256 KiB)에서 가장 최근의 `repl-mode` 줄을 읽는다. 줄 읽기는 실행의 판단과 같은 것(`code_mode::record_line`)이다. Claude Code가 이 줄을 차례마다 다시 쓰므로 끝부분에 있다.
- 마지막 차례가 256 KiB보다 길어 그 줄이 범위 밖이면 표시가 빠진다. 표시만 빠지고, 이어가는 실행은 기록을 따로 읽어 코드 모드를 쓴다.
- 이어갈 세션이 있는지만 보는 조회(`head_only`)는 기록의 끝을 읽지 않으므로 표시하지 않는다. 원격(SSH) 워크스페이스는 이 목록을 내지 않는다.

### 창에서 알아보기 (MC-214)

코드 모드로 이어가는 실행은 시작할 때 창에 알림 한 줄을 남긴다(`run.notice.codeModeContinued`): 이 세션이 Claude Code의 코드 모드(실험)로 진행되어 이번 실행도 코드 모드로 이어가고, 코드 모드 세션은 코드 모드를 켠 채로만 이어갈 수 있다는 말이다. 코드 모드 실행의 스트림에는 `REPL`이 없어 도구 카드가 보통 실행과 똑같이 보이고, 앱을 다시 열어 창이 세션을 그대로 이어갈 때는 목록도 거치지 않으므로, 창에서는 이 줄이 유일한 표시다.

- 같은 창의 같은 세션에는 한 번만 알린다(실행 관리자가 창과 세션의 쌍을 기억한다). 차례마다 되풀이하지 않는다. 앱을 다시 열면 한 번 다시 알린다.
- 코드 모드를 쓰지 않는 실행에는 아무 줄도 더하지 않는다. 이전 앱이 남긴 실행을 이어받을 때(백그라운드에서 돌던 실행)도 알리지 않는다.
- SSH 워크스페이스의 실행(MC-215): 코드 모드를 쓸지는 먼 쪽 스크립트가 정하므로(MC-205), 그 스크립트가 코드 모드로 이어갈 때 표준 출력에 `command::CONTINUED_TOLD` 한 줄을 남긴다. 실행 관리자는 그 줄을 창에 보이지 않게 거르고 같은 문구로 같은 규칙(창과 세션마다 한 번, 이어받은 실행은 알리지 않음)에 따라 알린다. 왕복은 늘지 않는다. stderr가 아니라 표준 출력인 까닭: 먼 쪽에 보관된 실행(MC-40)의 stderr는 실행이 끝날 때에야 돌아오고, 표준 출력은 붙어 있는 동안 바로 읽힌다. CLI의 표준 출력 줄은 JSON이라 이 줄과 섞이지 않는다.

### 이어가지 못하는 경우

- **사용자의 `~/.claude/settings.json`에 `0`이 있을 때**(SSH 워크스페이스에서는 먼 쪽 기기의 설정). `0`이 이긴다. Claude Code가 거절한다.
- Claude Code의 거절 문구는 영어이고 `--settings`를 고치라고 안내해서 창에서는 할 수 없는 일이다. 그래서 앱은 그 줄(`code_mode::refused`)을 자기 말(`run.error.codeModeResume`)로 바꿔 보여 준다(MC-200): 코드 모드 세션이라 코드 모드 없이는 이어갈 수 없고, 설정이나 셸의 `0`을 지우고, SSH 머신의 세션이면 그 머신의 설정을 보라는 안내다. 창은 그 세션을 잊지 않는다(없는 대화를 가리킬 때의 `resume::lost`와 다르다). 바꾸는 것은 코드 모드가 꺼져서 거절한 줄(`code_mode::refused_for_off_value`: `is off in this run`, `has an off value`)뿐이고, 다른 까닭의 거절(조직 설정을 읽지 못함 등)은 Claude Code의 문장 그대로 둔다. stream-json에서 Claude Code는 같은 거절을 stdout의 `result` 줄 `errors`에도 쓰는데, 이 사본은 창에 다시 보이지 않는다(stderr 쪽이 앱의 말로 한 번 말한다).

## 터미널 창의 스위치 (MC-197)

설정 › 실험실의 **터미널 창의 Claude에서 코드 모드 사용 (실험)**. 기본은 꺼짐이고 상태 파일에 `terminalCodeMode`로 저장된다(한 번도 바꾸지 않았으면 쓰지 않는다).

- 켜면 그 뒤에 **터미널 창이 새로 시작하는 셸**의 환경에 `1`이 들어간다(`code_mode::TerminalShell`, 셸이 시작할 때마다 스위치를 읽는다). 이미 떠 있는 셸은 시작할 때의 값을 그대로 쓴다. 터미널 창의 **다시 시작**으로 새 셸을 띄우면 바뀐다.
- 그 셸에서 `claude`를 처음 띄우면 Claude Code가 코드 모드를 켤지 한 번 묻는다. 앱은 이 답을 대신하지 않는다.
- 앱이 찾은 Claude Code가 2.1.323 미만이면 스위치 설명이 그 버전과 함께 업데이트가 필요하다고 알려 주고, 변수는 넣지 않는다.
- SSH 기기의 터미널 창에는 적용되지 않는다. 앱은 먼 쪽 셸에 환경을 전달하지 않는다. 에이전트 창에 딸린 터미널(에이전트가 명령을 실행하는 곳)에도 적용되지 않는다.
- 실험 기능이라 공개 도움말과 사이트에는 쓰지 않았다.

## 에이전트 창의 스위치 (MC-204)

설정 › 실험실의 **에이전트 창의 새 세션을 코드 모드로 시작 (실험)**. 터미널 창 스위치 바로 아래에 있다. 기본은 꺼짐이고 상태 파일에 `paneCodeMode`로 저장된다(한 번도 바꾸지 않았으면 쓰지 않는다).

- 켜면 그 뒤에 **이 컴퓨터의 에이전트 창에서 사람이 시작하는 새 Claude 세션**이 코드 모드로 시작한다(`code_mode::Surface::Pane`). 실행을 받을 때(`RunService::launch`) `code_mode::starts_pane_session`과 `Launch::pane(스위치, 앱이 찾은 CLI 버전)`으로 정해 실행 요청의 `pane_code_mode`에 적는다. 이 값은 저장하지 않고 원격의 JSON에서 읽지도 않는다. 실행 관리자는 이 값이 있는 새 세션에 `code_mode`를 켜서 `--settings`의 `env`와 환경에 `1`을 넣는다.
- 창에는 CLI가 세션 이름을 알려 준 때(스트림의 `session_id`) 한 줄을 남긴다(`run.notice.codeModeStarted`): 이 세션이 코드 모드(실험)로 시작했고 앞으로도 코드 모드로만 이어진다는 말이다. CLI가 시작하지 못해 세션이 생기지 않으면 아무 말도 하지 않는다. 앱이 찾은 CLI가 코드 모드가 있는 버전(2.1.323 이상)으로 확인될 때만 알린다: 실행을 받을 때 버전을 아직 몰라 켰는데 실행하면서 찾은 CLI가 그보다 오래되었으면, 변수는 들어가지만(그 CLI는 무시한다) 알리지 않는다.
- 알림은 창과 세션의 쌍마다 한 번이다(MC-214와 같은 기억, `code_mode_told`). 다음 차례에 그 세션을 이어갈 때(MC-196의 기록 판단으로 코드 모드)는 "이어갑니다" 알림(`codeModeContinued`)을 다시 하지 않는다. 같은 창이 나중에 다른 코드 모드 세션을 이어가면 그 세션은 따로 "이어갑니다"를 알린다. 창을 닫으면 그 창의 기억을 지운다. 앱을 다시 열면 이어가는 실행이 한 번 다시 알린다(MC-214와 같다).
- **코드 모드로 시작한 세션은 그 뒤로 코드 모드로만 이어갈 수 있다.** 스위치를 다시 꺼도 이미 시작한 세션은 기록을 따라 코드 모드로 이어간다. 스위치는 새 세션에만 쓰인다.
- 적용하지 않는 실행(표시): 세션을 이어가거나 포크하는 실행(`resume_id`, `fork_session`: 기록이 정함), 루프와 봇(창의 `bot`; 루프의 창에도 붙는다), 예약·트리거 실행(`unattended`), 위임 자식과 비교 실행의 자식(`parent_session_id`, `compare_member`), 백그라운드에서 이어받은 실행(`adopted`), 사용 한도 뒤 앱이 스스로 보내는 첫 실행(이어받는 창의 `continued_from` 인계, 같은 창의 인라인 인계), 원격·SSH 워크스페이스, 다른 CLI와 셸 창. 원격 컴퓨터가 이 컴퓨터의 공유 워크스페이스에 보내는 실행은 `RunService::launch`를 거치지 않으므로 해당하지 않는다. 스위치 설명은 이것을 "앱이 스스로 시작하는 실행(루프, 봇, 예약 실행, 위임한 자식 창, 비교 실행)과 SSH 워크스페이스"로 줄여 말한다.
- 이 실행들이 새 세션을 코드 모드로 시작하지 않을 뿐이다. 코드 모드로 시작한 세션을 루프나 예약 실행이 이어가면 그 실행은 기록에 따라 코드 모드를 쓴다(MC-196, `Surface::Continued`). 스위치 설명도 그렇게 말한다.
- 사람이 고른 일감에서 바로 보내는 창(연동 일감의 "바로 시작")과 로그인 뒤 다시 보내는 요청은 사람이 시작한 새 세션이라 적용한다.
- 앱이 찾은 Claude Code가 2.1.323 미만이면 스위치 설명이 그 버전과 함께 업데이트가 필요하다고 알려 주고(`settings.agents.paneCodeModeOldCli`), 실행은 `0`으로 시작한다. 앱이 아직 CLI를 찾지 않았으면 버전을 모르는 것으로 보고 켠다(코드 모드가 없는 CLI는 변수를 무시한다). 스위치를 켜면 앱이 Claude CLI를 한 번 찾아 둔다.
- 실험 기능이라 공개 도움말과 사이트에는 쓰지 않았다.
- **아직 재지 않은 것:** 긴 작업에서 코드 모드와 보통 모드의 시간·토큰 비교. 아래 비교는 1분 안쪽의 작은 요청뿐이고, 실제 Claude 실행은 비용이 들어 이 일감에서 재지 않았다.

## 어떤 작업에 맞나

공식 문서가 꼽는 작업은 세 가지다. 여러 파일에 반복되는 변경, 결과를 걸러서 읽어야 하는 검색, 동시에 돌릴 수 있는 독립 명령 여러 개. 도구 호출 사이마다 모델이 다시 읽고 답하는 왕복이 줄어든다.

맞지 않는 경우:

- **코드 모드 없이도 이어가야 할 세션.** 코드 모드 세션은 그 뒤로 코드 모드로만 이어갈 수 있다. 에이전트 창은 그렇게 이어가지만(MC-196, MC-205), 코드 모드를 끈 다른 도구에서는 이어가지 못한다.
- **한 단계씩 승인하며 보고 싶은 작업.** 자동 모드의 분류기는 도구 호출마다가 아니라 코드 한 덩어리를 검토하고, 실행 중에 계산되는 값은 보지 못한다. (앱의 승인 카드는 코드가 부르는 호출마다 그대로 뜬다. 아래 "재 본 것".)
- **Claude Code 샌드박스에 기대는 작업.** 샌드박스는 코드가 실행하는 셸 명령에만 적용된다. JavaScript 자체와 그 파일·웹·MCP 호출은 샌드박스 밖에서 돈다.
- **Remote Control, Claude in Chrome, 컴퓨터 유즈가 필요한 세션.** 코드 모드 세션에서는 쓸 수 없다.
- **게이트웨이·프록시, API 키 도우미, HIPAA·ZDR 조직 계정.** 코드 모드가 열리지 않는다.

## 재 본 것 (MC-199, Claude Code 2.1.334, 2026-12-02)

모두 깨끗한 환경(`env -i HOME USER LOGNAME PATH TERM LANG`)에서 실제 CLI로 쟀다. 앱이나 다른 Claude 세션 안에서 띄운 `claude`는 자식 세션 표시(`CLAUDE_CODE_CHILD_SESSION`)를 물려받아 코드 모드가 열리지 않고 기록도 남지 않으므로, 거기서 잰 값은 믿지 않는다.

**헤드리스(`claude --print`)**

| 변수를 준 곳 | 코드 모드 |
| --- | --- |
| 프로세스 환경에 `1` | 열리지 않음. 텍스트 출력일 때는 표준 오류에 경고 한 줄(`Code Mode (experimental) isn't available: claude -p and Agent SDK apps get it only when … is in the env block of --settings`), stream-json 출력일 때는 경고도 없음 |
| `--settings '{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"}}'` | 열림 |
| `--settings`에 `1`, 프로세스 환경에 `0` | 열리지 않음 (`0`이 이김) |

- 코드 모드가 열린 `--print` 실행의 **스트림(stream-json)에는 `REPL`이 없다.** 시작 줄(`system`/`init`)의 `tools`에도 없다. 코드가 부른 호출이 하나씩 `Bash`·`Read`·`Edit`·`Write` 이름의 `tool_use`로 나오고 결과도 평소 모양(`tool_use_result`의 `stdout`, `structuredPatch` 등)이다. 다른 점은 id가 `toolu_cc_<hex>`이고 `tool_use`에 `caller`가 없다는 것뿐이다. 그래서 앱의 도구 카드, 파일 변경 추적, 샌드박스 검토가 그대로 읽는다(픽스처 `native/contracts/fixtures/claude-stream-code-mode.jsonl`, 테스트 `a_code_mode_runs_stream_is_read_as_any_runs`).
- **승인도 호출마다 온다.** `--permission-prompt-tool stdio`로 받으면 `can_use_tool` 요청이 `Bash`, `Edit` 이름과 그 입력으로 온다. `REPL` 자체에 대한 요청은 없다. 거절하면 그 호출만 실패하고 코드는 이어진다.
- **`PreToolUse` 훅도 호출마다** 원래 도구 이름으로 불린다. `REPL`로는 불리지 않는다.

- **체크리스트 도구, 서브에이전트, MCP 도구도 같다.** `TaskCreate`·`TaskUpdate`, `Agent`(서브에이전트의 호출은 평소처럼 `parent_tool_use_id`가 붙는다), `mcp__<서버>__<도구>`가 모두 원래 이름으로 나온다. 보통 모드와 달리 `ToolSearch`를 먼저 부르지 않았다.
- **질문과 계획도 같다 (MC-209).** Claude의 코드가 부른 `AskUserQuestion`과 `ExitPlanMode`(`--permission-mode plan`)는 보통 모드와 같은 `can_use_tool` 요청으로 온다(`requires_user_interaction: true`, id만 `toolu_cc_<hex>`). 앱의 질문 카드가 보내는 답(`updatedInput`의 `answers`)과 계획 카드의 승인(`updatedPermissions`의 `setMode`)을 Claude Code가 그대로 받아, 질문의 결과에 고른 답이 들어가고 계획 승인 뒤 세션이 `acceptEdits`로 바뀌었다(`system`/`status` 줄). 계획 모드에서 계획 파일(`~/.claude/plans/…md`)을 쓰는 `Write`는 승인을 묻지 않았다. 픽스처 `claude-stream-code-mode-question.jsonl`, `claude-stream-code-mode-plan.jsonl`, 테스트 `mighty-run/tests/code_mode_cards.rs`.
- **계획의 취소와 다시 쓰기도 같다 (MC-212).** 계획 카드의 취소(`behavior: deny`, `interrupt: true`)를 보내면 `ExitPlanMode` 호출이 실패하고 Claude의 코드는 거기서 멈춘다. 승인 뒤에 하려던 파일 쓰기는 일어나지 않고, 실행은 `result`/`error_during_execution`(종료 코드 1)으로 끝난다. 코드 모드 없이 같은 답을 보낸 실행과 결과 문구, 마지막 줄이 같았다. 다시 쓰기(`deny`와 사용자의 말)를 보내면 그 말이 호출의 결과로 Claude에게 가고, 계획 모드에 머문 채 계획을 고쳐 다시 묻고, 두 번째 승인 뒤에야 세션이 `acceptEdits`로 바뀌어 파일을 썼다. 픽스처 `claude-stream-code-mode-plan-cancelled.jsonl`, `claude-stream-code-mode-plan-revised.jsonl`, 테스트 `mighty-run/tests/code_mode_plan_answers.rs`.
- **앱의 Mods 연결도 같다 (MC-209).** `mighty-bridge` 플러그인을 붙인 코드 모드 실행에서 `tool.call`·`tool.complete`가 안쪽 호출마다 원래 도구 이름과 스트림과 같은 id(`toolu_cc_<hex>`)로 온다. `REPL`에 대해서는 오지 않는다. 서브에이전트의 `agent.spawn`·`agent.complete`는 `parentToolUseId`가 스트림의 `Agent` 호출 id이고, 서브에이전트 안의 호출에는 `agentId`가 붙는다. 그래서 창의 진행 목록에 호출마다 줄이 하나만 생긴다. 픽스처 `claude-stream-code-mode-agent.jsonl`, `claude-bridge-code-mode-agent.jsonl`, 테스트 `mighty-run/tests/code_mode_bridge.rs`.

**보통 모드와 비교 (같은 요청을 한 번씩, 2026-12-02)**

| 요청 | 코드 모드 | 보통 모드 |
| --- | --- | --- |
| 파일 14개에서 낱말 바꾸기 | 16.5초, 3차례, $0.199, 도구 호출 32개(`Read`+`Write`를 파일마다) | 13.3초, 3차례, $0.231, 도구 호출 2개(`Bash`의 `sed` 한 번) |
| 체크리스트 2개 + 서브에이전트 1개 | 23.1초, 4차례, $0.415 | 20.5초, 9차례, $0.439 |
| MCP 도구 한 번 | 5.7초, 3차례, $0.179 | 7.5초, 3차례, $0.213 |

한 번씩 잰 값이라 경향만 본다. 비용은 5~16% 낮았고(모델과 오가는 차례가 줄어서) 걸린 시간은 엇갈렸다. 파일을 고칠 때 코드 모드는 `Edit` 대신 파일마다 `Read`+`Write`를 써서 도구 카드가 훨씬 많이 생겼다. 이 정도 이득으로 에이전트 창의 기본값을 바꿀 이유는 없다(MC-204).

**세션 기록(`~/.claude/projects/<폴더>/<세션>.jsonl`)**

- `{"type":"repl-mode","replMode":true,"sessionId":"…"}` 줄이 맨 앞 몇 줄 안에 있고(대화형은 4번째 줄, `--print`는 첫 줄) 차례마다 다시 쓰인다. 코드 모드가 아닌 세션에는 이 줄이 없다.
- 바깥 호출: `assistant` 줄의 `tool_use`, `name`이 `REPL`, id는 `toolu_01…`, `input`은 `code`와 `description`. 그 결과 줄의 `toolUseResult`에는 `code`, `evalId`, `stdout`, `stderr`, `result`, `asyncDispatched`가 있다.
- 안쪽 호출: 줄에 `isVirtual: true`가 붙은 `assistant`/`user` 쌍, 도구 이름은 원래 이름, id는 대화형에서 `repl_<uuid>`, `--print`에서 `toolu_cc_<hex>`. 이 `assistant` 줄의 모델 이름은 `<synthetic>`이고 토큰 사용량은 모두 0이다. `REPL`의 결과 줄 뒤에 쓰인다.
- 서브에이전트: 코드가 부른 `Agent`도 안쪽 호출 한 쌍으로 남고, 결과 줄의 `toolUseResult`는 보통 모드와 같다(`agentId`, `agentType`, `resolvedModel` 등). 서브에이전트 자신의 기록(`<세션>/subagents/agent-<id>.jsonl`)도 같은 모양이라, 그 안에서도 `REPL`과 안쪽 호출이 쓰인다.
- 픽스처 `native/contracts/fixtures/claude-code-mode-record.jsonl`이 대화형 세션의 기록을, `claude-code-mode-agent-record.jsonl`이 서브에이전트를 부른 `--print` 세션의 기록을 줄인 것이다.

**앱이 기록을 읽는 곳 (MC-198)**

고칠 것이 없었다. 창이 지난 대화를 불러올 때(`mighty-history`의 `history::load`)는 요청, 답, 서브에이전트 블록만 보여 주고 도구 호출은 보통 세션에서도 보여 주지 않는다. 그래서 `REPL` 호출과 그 코드는 화면에 나오지 않고, 서브에이전트 블록은 안쪽 호출 줄에서 보통 세션과 똑같이 만들어진다. "이어가기…" 목록도 첫 요청, 요청 수, 모델을 보통 세션처럼 읽는다. 기록이 안쪽 호출에서 끊겨도 모델 이름으로 `<synthetic>`을 쓰지 않는다. 같은 기록을 코드 모드 없이 쓴 모양으로 바꿔 불러온 결과와 비교하는 테스트가 `mighty-history/tests/code_mode_history.rs`에 있다.

**코드 모드 없이 이어가기**

`claude --print --resume <코드 모드 세션>`은 종료 코드 1로 끝나고 표준 오류에 한 줄을 쓴다.

```
Failed to resume session: This session was started in Code Mode (experimental), which is off in this run, so it can't be resumed. To resume it, set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE to 1 in the env block of --settings (the Agent SDK's settings option).
```

프로세스 환경이나 설정에 `0`이 있으면 끝에 `Also remove its off value from the environment or your settings.`가 붙는다. `--settings`의 `env`에 `1`을 주면 이어진다.

## 다시 확인하는 방법

코드 모드는 릴리스마다 바뀔 수 있다. CLI가 바뀌면 아래 둘을 돌려 본다(MC-201). 앱이나 Claude 세션 밖의 터미널에서 돌린다.

```sh
clean() { env -i HOME="$HOME" USER="$USER" LOGNAME="$LOGNAME" PATH="$PATH" TERM=xterm-256color LANG=en_US.UTF-8 "$@"; }
cd "$(mktemp -d)"

# 1. --settings의 env로 연 --print의 스트림에 REPL이 나오는가. 2.1.336까지 False다.
#    True가 되면 앱의 도구 카드가 REPL을 읽도록 고쳐야 한다.
clean claude --print --verbose --output-format stream-json --max-turns 3 \
  --settings '{"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"}}' "Run ls and tell me what it printed." </dev/null \
  | grep '^{' | tee stream.jsonl | python3 -c 'import sys; print("\"REPL\"" in sys.stdin.read())'

# 2. 프로세스 환경의 1만으로 --print가 코드 모드 세션을 이어가는가. 2.1.336까지 거절한다(exit=1).
#    이어가기 시작하면 사용자의 셸 값만으로 앱 실행에 코드 모드가 들어올 수 있으므로 헤드리스의 0이 더 중요해진다.
SESSION=$(python3 -c 'import json; print(json.loads(open("stream.jsonl").readline())["session_id"])')
clean CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=1 claude --print --max-turns 1 --resume "$SESSION" "ok" </dev/null; echo "exit=$?"
```

마지막 확인: **2026-12-04, Claude Code 2.1.336.** 위 둘과 세션 기록의 `repl-mode` 줄, 거절 문구, 승인 요청의 도구 이름(`AskUserQuestion`, `ExitPlanMode`, `Bash`, `Edit`, `Write`)이 2.1.334와 같았다. 헤드리스는 `0` 그대로 둔다.

## 하위 에이전트의 도구 선택 (MC-202, 2026-12-14)

Claude Code 2.1.346과 Haiku 5.5에서 기존 도구 구성을 유지하기로 했다. 코드 모드를 끄고 하위 에이전트의 도구에 `REPL`을 넣어도 일반 `Read`가 작동했다. 코드 모드를 켠 비교에서 `REPL`이 있는 쪽에서만 하위 호출의 ID가 `toolu_cc_`로 시작했다.

[실패한 Windows 검사](https://github.com/athens96/MightyCode/actions/runs/49097085720/job/151026575922)의 컴파일러 오류를 익명화했다. 경로와 패키지 이름을 바꾸고 준비 단계와 환경값을 빼서 34줄로 줄였다. 별도 임시 폴더에서 `--print`와 `--agents`로 등록한 읽기 전용 ci-failure에 그 파일만 주었다. 도구는 Read, Grep, Glob과 비교 대상인 REPL로 제한했다. 두 조건을 번갈아 세 번씩 실행했다.

| 하위 에이전트 | 파일·줄·원인 정확도 | 입력 토큰 중앙값 | 전체 경과 시간 중앙값 |
|---|---:|---:|---:|
| REPL 제외 | 3/3 | 49,165 | 8.852초 |
| REPL 포함 | 3/3 | 59,414 | 8.782초 |

입력 수는 마지막 결과의 `modelUsage`에서 부모와 자식의 입력, 캐시 생성, 캐시 읽기를 합한 값이다. 시간은 CLI 시작부터 종료까지 쟀다. 이 짧은 오류 예시에서 추가 입력 약 21%에 비해 시간 차이는 0.07초였다. 긴 로그를 여러 번 검색하는 경우나 릴리스 노트 작성 효과는 따로 측정해야 한다.

## 아직 모르는 것

- **사용자 설정의 `1`이 헤드리스의 `0`을 이기는가.** 앱이 코드 모드를 쓰지 않는 실행은 프로세스 환경에만 `0`을 넣고 `--settings`에는 아무것도 넣지 않는다. 사용자의 `~/.claude/settings.json`의 `env`에 `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=1`이 있을 때 `--print` 실행에서 어느 쪽이 이기는지는 재지 않았다("한 곳이라도 `0`이면 이긴다"는 공식 문서의 말과 위 표의 `--settings`에 `1`·환경에 `0` 결과뿐이다). 실제 Claude 실행이 필요해 MC-204 검토에서 열린 질문으로 남겼다. 동작은 바꾸지 않았다.

- 실제 SSH 기기에서의 동작. 먼 쪽 스크립트는 이 컴퓨터의 `sh`·`bash`·`zsh`와 stand-in `ssh`로만 돌려 봤다.
- 코드 모드 실행에서 **질문 카드를 답하지 않고 거절**했을 때. 질문의 답, 계획의 승인·취소·다시 쓰기, 보통 도구의 거절은 쟀다.
- 긴 작업에서의 이득(걸린 시간, 토큰). 위 비교는 1분 안쪽의 작은 요청이다. 에이전트 창 스위치(MC-204)를 넣은 뒤에도 재지 않았다.
