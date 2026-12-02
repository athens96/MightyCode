# Claude 코드 모드 (실험): 쓸 때와 안 쓸 때

> 코드: `native/tauri/crates/mighty-run/src/code_mode.rs`. 테스트: `native/tauri/crates/mighty-run/tests/code_mode.rs`. 일감: MC-194(묶음), MC-195.
> 조사일 2026-12-02, Claude Code 2.1.334. 출처: [공식 문서](https://code.claude.com/docs/en/code-mode).

코드 모드는 Claude Code 2.1.323에 들어온 실험 기능이다. Claude가 도구를 하나씩 부르는 대신 JavaScript 한 덩어리를 써서 여러 도구 호출을 한 번에 실행한다. 그 코드는 `REPL`이라는 도구 하나로 실행되고, 코드 안의 셸 명령·파일 편집·MCP 호출은 원래 도구 이름(`Bash`, `Edit` 등)으로 권한 규칙과 `PreToolUse` 훅을 거친다. 실험 기능이라 언제든 바뀌거나 없어질 수 있다.

## 설정이 세션 단위다

- 환경 변수 `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE` 하나로 켜고 끈다(`1` 켬, `0` 끔). 플래그와 슬래시 명령은 없다.
- 사용자 범위(셸, `~/.claude/settings.json`의 `env`)에서만 켤 수 있다. 프로젝트 설정 파일의 값은 무시된다.
- 한 곳이라도 `0`이면 다른 곳의 `1`보다 우선한다.
- 세션을 새로 시작해야 바뀐다. 코드 모드로 진행한 세션은 코드 모드를 켠 채로만 이어갈 수 있다.

그래서 앱은 사용자의 `~/.claude/settings.json`을 바꾸지 않는다. 바꾸면 앱 밖의 모든 세션이 함께 바뀐다. 앱은 **실행마다** 그 실행의 환경 변수로 정한다.

## 판단

`code_mode::Launch`가 한 실행을 나타내고, `decide()`가 쓴다(`Use`)와 안 쓴다(`Skip(이유)`)를 돌려준다. `apply()`는 그 판단을 실행의 환경에 적는다.

| 실행 | 판단 | 환경에 적는 값 |
| --- | --- | --- |
| 헤드리스: 에이전트 창, 루프 (베타), 봇, 위임 자식, 한 번짜리 읽기(모델 목록, 조언, 작업 지도, 커밋 메시지) | `Skip(Headless)` | `0` |
| SSH 워크스페이스의 Claude 실행 | `Skip(Headless)` | `0`을 먼 쪽에 전달(`ssh::FORWARDED_ENV`) |
| 터미널 창의 `claude`, 사용자가 골랐고 CLI가 2.1.323 이상 | `Use` | `1` |
| 터미널 창, 사용자가 고르지 않음 | `Skip(NotChosen)` | 건드리지 않음 |
| 터미널 창, 골랐지만 CLI가 2.1.323 미만 | `Skip(VersionTooOld)` | 건드리지 않음 |
| 터미널 창, 골랐지만 CLI 버전을 모름(SSH 기기 등) | `Skip(VersionUnknown)` | 건드리지 않음 |

- **헤드리스는 왜 항상 끄나.** Claude Code는 터미널의 대화형 세션에서만 코드 모드를 연다. 2.1.334를 `--print`로, 변수를 `1`로 두고 돌리면 도구 목록에 `REPL`이 없고 경고도 없다. 지금은 `0`을 넣어도 동작이 같다. 그래도 넣는 이유는, 앱의 도구 카드·승인 카드·파일 변경 추적·샌드박스 검토가 `Bash`/`Edit`/`Write` 이름으로 동작하기 때문이다. CLI가 헤드리스에서 코드 모드를 열기 시작하면 사용자의 셸에 있던 `1`이 앱 실행에 들어와 이 기능들이 말없이 멈춘다. 앱이 `REPL`을 읽게 되면(MC-198) 이 줄을 푼다.
- **터미널에서 안 쓸 때는 왜 건드리지 않나.** 터미널 창은 사용자의 셸이다. 사용자가 직접 켠 값은 그대로 둔다. 앱이 켜 주는 스위치는 MC-197이다.
- **다른 CLI와 셸 창의 명령**(Codex, pi, `kind == "shell"`)에는 아무것도 넣지 않는다.

## 어떤 작업에 맞나

공식 문서가 꼽는 작업은 세 가지다. 여러 파일에 반복되는 변경, 결과를 걸러서 읽어야 하는 검색, 동시에 돌릴 수 있는 독립 명령 여러 개. 도구 호출 사이마다 모델이 다시 읽고 답하는 왕복이 줄어든다.

맞지 않는 경우:

- **에이전트 창에서 이어갈 세션.** 코드 모드 세션은 에이전트 창(헤드리스)에서 이어갈 수 없다(MC-196, MC-200).
- **한 단계씩 승인하며 보고 싶은 작업.** 자동 모드의 분류기는 도구 호출마다가 아니라 코드 한 덩어리를 검토하고, 실행 중에 계산되는 값은 보지 못한다.
- **Claude Code 샌드박스에 기대는 작업.** 샌드박스는 코드가 실행하는 셸 명령에만 적용된다. JavaScript 자체와 그 파일·웹·MCP 호출은 샌드박스 밖에서 돈다.
- **Remote Control, Claude in Chrome, 컴퓨터 유즈가 필요한 세션.** 코드 모드 세션에서는 쓸 수 없다.
- **게이트웨이·프록시, API 키 도우미, HIPAA·ZDR 조직 계정.** 코드 모드가 열리지 않는다.

## 헤드리스 지원을 다시 확인하는 방법

코드 모드는 릴리스마다 바뀔 수 있다. CLI가 바뀌면 아래를 돌려 본다(MC-201). `True`가 나오면 헤드리스에서도 열리기 시작한 것이므로, 앱이 `REPL`을 읽게 만든 뒤(MC-198) 헤드리스 판단을 다시 정한다. 2.1.334에서는 `False`다.

```sh
cd "$(mktemp -d)" && CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=1 claude --print --verbose --output-format stream-json \
  --no-session-persistence --max-turns 1 "Reply with the single word: ok" </dev/null \
  | python3 -c 'import json,sys; print(any("REPL" in json.loads(l).get("tools", []) for l in sys.stdin if l.startswith("{")))'
```

## 아직 모르는 것

- 코드 모드 세션의 기록(JSONL) 모양. 문서에는 도구 이름 `REPL`과 `tool_input.code`만 있다.
- 코드 모드 없이 이어가려 할 때 Claude Code가 내는 거절 문구와 종료 코드.

둘 다 실물 표본이 필요하다(MC-199). 코드 모드는 처음 켤 때 Claude Code가 계정에 한 번 확인을 받으므로, 사용자가 터미널에서 직접 켠다.
