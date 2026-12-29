# 예약과 트리거 (자동 실행)

> MC-32, 0.6.0(앱이 꺼져 있을 때의 예약은 MC-39). 순수 부분은 `native/tauri/crates/mighty-core/src/automation/`(cron·RRULE 계산, 정의, 계획, 실행 기록, 트리거 상태, 실행 단계), `.mighty.yaml` 키는 `crates/mighty-delegation/src/mighty_yaml.rs`, 앱 쪽은 `native/tauri/src-tauri/src/automation/`(타이머, 실행, 트리거 감시, 웹훅 리스너, 파일)과 `src-tauri/src/settings/jobs.rs`(설정 상자). MC-9의 이벤트 버스·훅·웹훅, MC-25의 `.mighty.yaml` 신뢰 승인, MC-31의 Linear 연결, MC-11의 사용량 장부와 하루 예산, MC-29의 실행 비용 추정을 그대로 쓴다.

설정 › Mighty Pet과 알림 › **예약과 트리거** 상자에서 워크스페이스마다 예약(cron/RRULE)과 이벤트 트리거를 두고, 정한 때에 에이전트 작업을 시작한다. 반복해서 손으로 요청하던 일(의존성 점검, 깨진 테스트 정리, 들어온 PR 검토)을 맡긴다.

## 앱이 닫혀 있을 때

> MC-39. 순수 부분은 `crates/mighty-core/src/automation/wake.rs`(깨울 시각, plist·작업 XML 글자, `schtasks` 인자, 등록 결정, 유휴 시계), 앱 쪽은 `src-tauri/src/automation/wake.rs`(LaunchAgent·작업 스케줄러 등록, `wake.json`, 유휴 종료, launchd에서 빠져나오기).

설정 › Mighty Pet과 알림 › 예약과 트리거 상자의 **앱이 꺼져 있어도 예약·트리거 실행**(기본 꺼짐, `settings.json`의 `wakeWhenClosed`)을 켜면 앱이 꺼져 있어도 **예약**을 실행하고 **트리거**를 확인한다(MC-103). 웹훅만 그렇지 않다(아래).

- **OS 깨우기 하나**: 켜져 있고 켜진(승인된) 예약이 하나라도 있으면, 모든 예약 중 가장 이른 다음 실행 시각(트리거는 아래)에 OS가 앱을 창 없이 `--server --for-schedules [--profile]`로 시작하도록 등록한다. 앱이 기계를 바꿀 수 있을 때만(`may_change_machine`, 스모크 제외).
  - **맥**: `~/Library/LaunchAgents/<identifier>.schedule.plist`(`--profile`이면 레이블 끝에 경로의 FNV-1a 16자리, 로그인 항목과 같은 표시). `ProgramArguments` = 앱 실행 파일과 인자, `StartCalendarInterval` = 그 시각의 월·일·시·분(이 컴퓨터의 시간대; launchd는 잠든 동안 지나간 달력 작업을 깨어난 뒤 한 번 실행한다), `EnvironmentVariables`에 `MIGHTY_CODE_SCHEDULE_WAKE=1`, `ProcessType` Interactive, `KeepAlive`·`RunAtLoad` 없음. 임시 파일에 쓰고 rename(0644)한 뒤 `/bin/launchctl bootout gui/<uid>/<레이블>`(없으면 그냥 넘어감)과 `/bin/launchctl bootstrap gui/<uid> <파일>`로 다시 로그인하지 않아도 적용한다. 이 레이블만, 셸 없이 인자 그대로, 호출마다 15초 제한, sudo 없음. bootstrap이 한 번 실패하면(이전 작업을 아직 내리는 중) 0.5초 뒤 한 번 더 한다. 끄면 bootout하고 파일을 지운다.
  - **Windows**: 현재 사용자의 작업 스케줄러 작업 `Mighty Code schedule`(프로필이면 `Mighty Code schedule <16 hex>`). `%SystemRoot%\System32\schtasks.exe /Create /TN <이름> /XML <파일> /F`로 등록한다. `/SC ONCE /SD /ST /TR` 대신 XML을 쓰는 이유: `/SD`의 날짜 형식이 시스템 로캘을 따르고, `/TR`은 261자까지라 긴 경로·프로필이 잘린다. 작업 XML(UTF-16, BOM): `TimeTrigger`의 `StartBoundary` = 지역 시각(오프셋 없음), `StartWhenAvailable`(꺼져 있거나 잠들어 지나간 시각은 켜진 뒤 실행), `ExecutionTimeLimit` PT0S(오래 돌아도 멈추지 않음), 배터리에서도 실행, `MultipleInstancesPolicy` IgnoreNew, `LogonType` InteractiveToken·`RunLevel` LeastPrivilege(관리자 권한 없음, 사용자 이름·암호 없음). `Exec`의 `Arguments`는 MC-35의 규칙(`CommandLineToArgvW`가 다시 나누는 대로: 공백·따옴표가 있으면 따옴표, 닫는 따옴표 앞 역슬래시 두 배)으로 쓴다. 파일은 `<data>/automation/wake-task.xml`에 쓰고 등록 뒤 지운다. 끄면 `schtasks /Delete /TN <이름> /F`(이미 없으면 성공으로 본다).
  - 리눅스에는 없다(상자에 "지원하지 않음").
- **언제 다시 등록하나**: 스케줄러가 한 바퀴 돌 때마다(앱 시작, 정의·설정이 바뀜, 승인, 실행 뒤, 깨어남, 늦어도 30분) 원하는 깨우기와 `wake.json`의 등록을 비교한다(`wake::decide`). 없거나 OS 항목이 사라졌거나, 명령(앱 위치·프로필)이 바뀌었거나, 등록된 시각이 원하는 시각과 다르면 다시 등록한다. 단 등록된 시각이 이미 지난 경우(방금 실행됨)는 10분에 한 번까지만 — 매분 예약이 매분 launchctl을 부르지 않도록. 앱이 끝날 때(`RunEvent::Exit`)는 이 10분 제한 없이 맞춰 둔다. 설정을 끄거나 켜진 예약이 없으면 지운다. 상자의 **지금 다시 등록**은 같아 보여도 다시 등록한다. OS 항목이 있는지는 프로세스에서 처음 한 번과 지금 다시 등록·종료 때만 실제로 보고(Windows는 `schtasks /Query`), 그 사이에는 기록을 믿는다.
- **깨어난 앱**(`--server --for-schedules`):
  - 프로필에 앱이 이미 돌고 있으면(창이 있든 없든) MC-3의 넘겨주기대로 바로 0으로 끝난다 — 그 앱의 타이머가 같은 예약을 실행한다.
  - 맥에서 launchd가 띄운 프로세스(`MIGHTY_CODE_SCHEDULE_WAKE`가 있음)는 같은 인자로 detached 복사본(새 세션, 그 변수만 뺀 환경)을 띄우고 0으로 끝난다. 다음 깨우기를 등록하는 `launchctl bootout`이 실행 중인 작업 프로세스를 끝내기 때문이다. 복사본을 띄우지 못하면 그 자리에서 돌되 깨우기를 등록하지 않는다(다음 앱이 등록).
  - 그 밖에는 MC-3의 헤드리스 서버로 돈다. 스케줄러의 첫 바퀴가 놓친 예약을 평소 규칙대로 처리한다(`catchUp: once`/`skip`, 2분 유예, 하루 예산, 실행 기록, 승인·질문 대기의 OS 알림과 휴대폰 푸시).
  - **유휴 종료**: 15초마다 보고, 아래가 하나도 없이 **5분**(트리거 확인에서 아무것도 못 찾았으면 1분)이 지나면 다음 깨우기를 등록한 뒤 `server::stop`으로 평소처럼 끝난다: 에이전트 실행(원격·위임 포함), 승인·질문·계획 카드, 대기열의 입력, 작성 중인 글, 명령을 돌리는 터미널·에이전트 터미널·설치·로그인, CLI 업데이트·플러그인 작업, 휴대폰 업로드, 다른 컴퓨터를 위해 돌리는 실행, 열린 대화 상자·설정, 최근 3분 안의 에이전트 활동(앱 업데이트의 유휴 판단과 같은 사실, `app_update::work_facts`), 보이는 창, 진행 중이거나 1분 안에 끝난 휴대폰 요청, 진행 중인 예약 실행과 첫 바퀴. 사람의 키보드 입력(다른 앱에서)과 워크스페이스 공유 설정만으로는 남지 않는다.
  - **로그인할 때 창 없이 시작**이 켜져 있으면 끝나지 않고 그 서버로 계속 돈다(기록에 "계속 실행"). 끝날 때 백그라운드 봇의 작업은 `mighty server stop`과 같다(앱을 닫아도 작업 계속이 켜져 있으면 백그라운드 봇에 남긴다; 유휴이므로 보통 없다).
  - 그 사이 사람이 앱을 열면 넘겨주기로 이 서버의 창이 열린다. 창이 보이는 동안은 끝나지 않고, 창을 닫으면(숨김) 다시 5분을 센다.
- **트리거도 깨운다**(MC-103): GitHub·Linear, 상시 점검, MCP 폴링, 웹 페이지, 폴더 감시. 같은 깨우기 하나를 예약과 함께 쓴다.
  - **언제**: 각 트리거의 다음 확인 시각과 백오프를 `state.json`의 `looks`에 남긴다. 앱이 끝날 때 그중 가장 이른 시각(종료 후 **적어도 15분 뒤**, `TRIGGER_WAKE_LEAST`)과 다음 예약 중 먼저 오는 것으로 등록한다. 앱 전체를 띄우는 비용 때문에 간격이 더 짧은 트리거도 15분에 한 번이다. 폴더 감시는 15분마다. 모두 멈춤이거나 트리거의 봇이 자고 있으면 그 트리거로는 깨우지 않는다.
  - **앱이 도는 동안**에는 앱이 직접 확인하므로, 종료 처리 없이 끝난 경우에 대비한 2시간 뒤의 깨우기만 두고 가까워지기 전(40분)에 뒤로 옮긴다(`standby`). 15분마다 두 번째 앱을 띄우지 않기 위해서다.
  - **깨어난 앱**은 때가 된 트리거만 본다(3분 안에 때가 되는 것은 함께). 나머지는 자기 간격을 지킨다. 확인이 도는 동안(하나에 5분까지)은 닫히지 않고, 찾은 것이 없으면 **1분** 뒤, 이벤트·실행·건너뜀이 있었으면 5분 뒤에 닫힌다. 승인·정책·예산·알림·휴대폰 푸시는 앱이 열려 있을 때와 같다. 정책의 승인 대기는 남아서 다음에 앱이 돌 때도 답할 수 있다.
  - **폴더**: 앱이 끝날 때 감시하던 폴더의 파일 목록과 내용 해시를 `<data>/automation/folders.json`에 남기고, 다음 시작에서 비교해 그 사이 들어오거나 바뀐 파일로 실행한다(폴더 안에서 옮긴 파일은 제외). 봇이 실행 중이거나 막 끝났을 때(데몬에서 이어지는 실행 포함) 앱이 끝났거나(봇이 쓴 파일과 구분할 수 없음), 비정상 종료였거나, 파일이 4,096개 이상이면 남기지 않고 전처럼 있는 것을 배우기만 한다. 목록은 한 번 읽고 지운다. 폴더가 없었거나 시작하자마자 끝나 비교하지 못한 목록과, 읽지 못한 곳(`unread`)에 대해 알던 것은 다음 종료 때 그대로 이어 남긴다.
  - **웹훅은 깨우지 않는다**: 요청을 받을 프로세스가 떠 있어야 한다. 앱이 닫혀 있을 때도 받으려면 "로그인할 때 창 없이 시작"으로 서버를 늘 띄워 둔다.
- **기록**: `<data>/automation/wake.json` — 등록(대상 실행 시각, 레이블·작업 이름, 명령, 등록한 시각), 마지막 실패, 마지막 깨우기(시작·끝, 그동안 실행·건너뛴 수, 결과: 실행 중·할 일이 없어 닫힘·계속 실행·멈춤). 상자는 이것으로 "OS 깨우기 등록됨 · 다음 깨우기 MM-DD HH:MM", 실패 이유, "마지막 깨우기 …"를 보인다.
- **서머타임과 달 끝**: 깨울 시각은 예약 계산(`recurrence`)이 낸 순간의 벽시계 분이다. 건너뛴 02:30은 03:00, 두 번 오는 01:30은 첫 번째, 31일은 31일이 있는 달, 2월 29일은 윤년. launchd 달력에는 연도가 없으므로 1년보다 먼 실행(2월 29일)은 그 전 해의 같은 날에도 깨어날 수 있는데, 그때는 할 것이 없어 다음 깨우기를 등록하고 5분 뒤 닫힌다.
- **꺼 두었을 때**(기본): 앱을 닫으면 타이머와 감시가 함께 멈춘다. MC-3 백그라운드 봇(앱을 닫아도 작업 계속)은 이미 실행 중인 에이전트 실행과 터미널만 이어 가고 새 실행은 시작하지 않는다. 앱이 닫혀 있던 동안 놓친 예약은 다음에 앱을 열 때 처리한다: `catchUp: once`(기본)는 **가장 최근에 놓친 한 번만** 실행하고, `catchUp: skip`은 실행하지 않고 "건너뜀" 기록만 남긴다. 컴퓨터가 잠들어 있던 동안 놓친 예약도 깨어날 때 같은 규칙을 따른다(2분 넘게 늦으면 놓친 것으로 본다).

## 예약

- **cron**: 5칸(`분 시 일 월 요일`). 각 칸은 `*`, 숫자, `a-b`, `*/n`, `a-b/n`, 쉼표 목록; 월·요일은 이름(`JAN`, `MON`)도 되고 7도 일요일이다. 일과 요일이 둘 다 정해지면 둘 중 하나만 맞아도 실행한다(cron 규칙). `@hourly`, `@daily`, `@weekly`, `@monthly`도 읽는다.
- **RRULE 일부**: `FREQ=DAILY|WEEKLY|HOURLY`, `BYHOUR`, `BYMINUTE`, `BYDAY`(`MO,TU,…`), 앞에 `RRULE:`가 있어도 된다. 시작 시각(DTSTART)이 없으므로 `BYMINUTE` 기본은 0, DAILY·WEEKLY의 `BYHOUR` 기본은 0이고, WEEKLY는 `BYDAY`가 있어야 한다. `COUNT`, `UNTIL`, `INTERVAL`(1 제외)은 받지 않는다.
- **시간대**: 이 컴퓨터의 시간대. 서머타임으로 건너뛴 시각(예: 02:30)은 바뀐 직후 첫 시각에 한 번, 두 번 오는 시각(예: 01:30)은 처음에 한 번만 실행한다. 31일 예약은 31일이 있는 달에만, 2월 29일은 윤년에만 돈다. 5년 안에 오지 않는 줄(`0 0 30 2 *`)은 다음 실행이 없다.
- **타이머 하나**: 스케줄러는 다음 실행까지 잠든다(폴링하지 않는다). 설정이 바뀌거나 승인하거나 컴퓨터가 깨어나면 바로 다시 계산하고, `.mighty.yaml`을 앱 밖에서 고친 것을 읽으려고 늦어도 30분마다 한 번 깨어난다.

## 트리거

| 종류 | 확인 방법 | 중복 거르기 |
|---|---|---|
| GitHub `pr_opened` | `gh api repos/<repo>/pulls?state=open&sort=created…` | PR 번호 |
| GitHub `review_requested` | `gh api repos/<repo>/notifications?participating=true`, reason이 `review_requested` | 알림 id와 갱신 시각 |
| GitHub `ci_failed` | `gh api repos/<repo>/actions/runs?status=failure` | 워크플로 실행 id |
| Linear | MC-31 Linear 연결로 최근 이슈 50개를 읽어 고른 상태로 **들어온** 이슈 | 이슈별 이전 상태 |
| 웹훅 | `127.0.0.1:<포트>/hooks/<id>`로 온 서명된 POST | 전달 id(없으면 본문 해시) |
| 상시 점검(standing order) | 셸 명령을 N분마다 워크스페이스 폴더에서 실행(60초 제한) | 출력(종료 코드 포함)의 해시 |

- 로컬 앱은 GitHub 웹훅을 받을 수 없으므로 `gh api`(사용자의 로그인)로 본다. **GitHub·Linear 트리거가 있는 워크스페이스만**, 가장 잦아도 5분에 한 번 본다. 바뀐 것이 없으면 5→10→20→30분, 실패(오프라인, 로그아웃)하면 10→20→40→60분으로 간격을 늘리고, 새 것이 오면 5분으로 돌아간다. GitHub는 지난 `ETag`를 `If-None-Match`로 보내 304(사용량 한도를 쓰지 않음)를 받는다.
- 감시의 첫 확인은 지금 있는 것을 배우기만 하고 실행하지 않는다. 한 번 확인에 새 이벤트는 최대 3개만 실행하고 나머지는 본 것으로 기억한다(트리거마다 최근 1,000개).
- 상시 점검은 출력이 처음과 달라질 때만 에이전트를 깨우고, 하루 `dailyCap`번(기본 5)까지만 깨운다. 상한에 닿으면 그 변화는 다음 날로 미룬다.
- 트리거의 프롬프트 뒤에는 이벤트(제목, 링크, 점검 출력이나 웹훅 본문의 앞 4,000자)를 `<event source="mighty-automation">…</event>`로 감싸 붙인다. 바깥에서 온 글이므로 에이전트에게 데이터로 보이게 한다.

### 웹훅 리스너

- 기본 꺼짐. 켜면 `127.0.0.1`(루프백)에만 묶고, 루프백이 아닌 연결은 받지 않는다. 포트는 1024 이상(기본 47823). 동시에 8개 연결까지.
- 트리거마다 주소 `http://127.0.0.1:<포트>/hooks/<트리거 키 SHA-256 앞 16자>`와 비밀 키(64 hex)가 있다(바꾸기는 아래 MC-144). 비밀 키는 처음 필요할 때 만들어 OS 키체인(`automation.webhook.<id>`)에만 둔다. 상자의 **비밀 키 복사**는 가능하면 클립보드 기록에서 빠지는 방식으로 복사한다.
- 요청은 `POST`, `Content-Length` 필수(청크 전송 거부), 본문 256KB 이하(넘으면 읽기 전에 413), 헤더 16KB 이하, 10초 안에 다 와야 한다. `X-Mighty-Signature-256: sha256=<본문의 HMAC-SHA256 hex>`(GitHub의 `X-Hub-Signature-256`도 됨)를 상수 시간으로 비교하고, 틀리면 401. 같은 `X-Mighty-Delivery`(또는 `X-GitHub-Delivery`)는 200 "duplicate"로 답하고 버린다. `X-Mighty-Event`/`X-GitHub-Event`는 기록의 제목이 된다.
- 바깥(GitHub, 다른 서비스)에서 받으려면 사용자가 직접 ngrok, Cloudflare Tunnel 같은 터널을 앞에 둔다. 앱은 터널을 열지 않는다.

## 실행

- 정의의 공통 필드: `prompt`, `agent`(기본 `claude`), `model`, `worktree`(true면 새 창을 자기 워크트리에서), `mode`(`new` 새 창 / `heartbeat` 이름이 `pane`인 기존 창을 깨워 같은 대화로 보냄; 그 창이 없으면 그 이름으로 한 번 만든다), `enabled`.
- 새 창은 예약 이름을 제목으로 고정해 연다(자동 제목이 바꾸지 않음). 프롬프트는 휴대폰·`mighty agent send`와 같은 작성기 경로로 보내므로, 바쁜 창이면 대기열에 들어가고 그 창의 스타일과 "보낼 대상" 설정이 적용된다.
- **하루 예산**: 사용량 장부의 오늘 사용액 + 이 에이전트(와 모델)의 최근 30일 평균 실행 비용(MC-29 추정, 기록이 없으면 $1)이 하루 예산을 넘으면 시작하지 않고 "건너뜀"과 이유를 기록한다.
- **알림**: 자동 실행한 창이 승인이나 질문을 기다리면 OS 알림과 휴대폰 푸시(permission/question 종류)로 바로 알린다. 나머지(완료, 실패, 건너뜀)는 실행 기록과 상자의 "오늘 자동화" 요약에 모은다.
- **이벤트 버스**: 실행마다 `automation.fired`, `automation.skipped`, `automation.blocked`, `automation.finished` 이벤트(이름, 종류, 기록 id, 상태, 비용, 결과 링크; 프롬프트와 이벤트 본문은 싣지 않음)를 MC-9 버스에 올린다. `mighty events --type automation.finished`로 받을 수 있고, 자동화 상자의 "알릴 상태"에서 **자동화 실행 결과**를 켜면(기본 꺼짐) 웹훅과 상태 명령이 끝남·건너뜀을 따른다. 상태 명령은 `MIGHTY_EVENT=automation.finished|automation.skipped`, `MIGHTY_AUTOMATION_NAME`, `MIGHTY_AUTOMATION_KIND`, `MIGHTY_AUTOMATION_URL`, `MIGHTY_STATE`를 받는다. `.mighty.local.yaml`의 `hooks.on`에도 `automation`을 쓸 수 있다.

## 실행 기록

- `<data>/automation/history.json`: 실행마다 무엇이(이름, 종류, 출처 app/yaml), 언제(실행·예정 시각), 어느 창에서, 상태(실행 중, 승인·질문 대기, 완료, 실패, 멈춤, 건너뜀), 비용(창의 실행이 끝날 때 장부가 기록한 값, heartbeat처럼 여러 번이면 합), 결과 링크(창의 마지막 글 40개에서 찾은 마지막 GitHub PR 또는 GitLab MR 주소), 오류, 다시 실행한 원래 기록.
- 최대 300개, 512KB. 넘으면 끝난 기록부터 오래된 순으로 지운다. 이유는 300자, 오류는 500자에서 자른다.
- **다시 실행**: 그 기록의 예약·트리거를 지금 다시 실행한다(트리거는 기록에 남은 이벤트 제목과 링크로). 정의가 없어졌거나 꺼졌거나 승인되지 않았으면 할 수 없다. **이어서 하기**: 설정을 닫고 그 창을 연다. **지금 실행**: 예약 시각과 상관없이 한 번 실행한다.

## 정의 위치와 신뢰

- **앱 설정**: `<data>/automation/settings.json`, 워크스페이스 id별 `schedules`, `triggers`와 리스너 설정. 사용자가 직접 넣은 것이므로 승인 없이 실행한다. 상자의 폼으로 더하고 고친다(워크스페이스마다 각 32개까지).
- **`.mighty.yaml` / `.mighty.local.yaml`**: `schedules:`, `triggers:`(이름이 키). 다른 키처럼 정규화한 설정이 내용 해시에 들어가므로 프롬프트나 점검 명령이 한 글자만 바뀌어도 다시 승인해야 한다. 승인 전에는 상자에 "승인 필요"와 **승인** 단추가 나오고, 읽기 전용이다. 개인 파일의 같은 이름은 공유 파일의 것을 대신한다. 두 키가 없는 파일은 해시가 그대로다.
- 상태는 `<data>/automation/state.json`: 예약별 마지막 실행 시각과 처음 본 시각, 트리거별 본 id, ETag, 상시 점검 출력 해시와 오늘 깨운 횟수, Linear 이슈 상태. 없어진 정의의 상태는 지운다. 처음 본 예약은 그때부터 세므로 새로 넣은 예약이 과거 것을 따라잡지 않고, 꺼 두었던 예약은 켠 때부터 센다.

```yaml
schedules:
  deps-check:
    cron: "0 9 * * 1-5"
    prompt: 의존성을 점검하고 필요하면 PR을 여세요.
    worktree: true
    catchUp: once
triggers:
  fix-ci:
    github: [ci_failed]
    prompt: CI 실패를 고치세요.
  flaky-tests:
    standing: npm test 2>&1 | tail -5
    everyMinutes: 30
    dailyCap: 3
    prompt: 테스트 결과가 바뀌었습니다.
```

## 한계(0.6.0)

- 앱이 닫혀 있을 때 예약과 트리거는 "앱이 꺼져 있어도 예약·트리거 실행"을 켰을 때만 OS가 앱을 깨워 실행하고, 웹훅은 앱 프로세스가 돌 때만 받는다(위). 백그라운드 봇이 타이머를 맡지는 않는다.
- OS 깨우기는 이 Mac에서 실제 `launchctl`로, Windows에서 실제 `schtasks`로 돌려 보지 않았다(검사는 가짜 명령 실행기와 임시 폴더). Windows의 `/Create /F`가 이미 실행 중인 같은 작업 인스턴스를 끝내지 않는다는 것, `/XML`에 `UserId`가 없을 때 현재 사용자로 등록된다는 것은 확인이 필요하다.
- 큐에 들어간 heartbeat 프롬프트는 그 창의 다음 실행이 시작될 때부터 기록이 따른다. 창을 사람이 같이 쓰면 비용과 상태가 섞일 수 있다.
- GitHub `review_requested`는 사용자의 알림에 기대므로, 알림을 끈 저장소에서는 오지 않는다. GitLab·Jira 트리거, Slack/메신저 멘션 트리거(MC-1)는 없다.
- 결과 링크는 창의 글에서 찾은 주소다. 에이전트가 PR 주소를 출력하지 않으면 비어 있다.
- 실제 GitHub·Linear·외부 웹훅으로는 확인하지 않았다(검사는 모두 픽스처와 루프백).

## 검사

- `cargo test -p mighty-core --lib automation`: cron·RRULE(필드 형식, 일·요일 OR, 월말·윤년, 서머타임 건너뜀·겹침, 로컬 시간대), 놓친 예약(once·skip·유예·꺼짐·오래된 기록), 정의 검사와 JSON 모양, 실행 기록(개수·크기 상한, 파일 왕복, 요약, 결과 링크), 실행 단계(예산 건너뜀, 다시 실행 대상), 트리거 상태(중복, 첫 확인, 백오프, ETag, 상시 점검 변화와 하루 상한, Linear 상태 진입, 이벤트 프롬프트).
- `cargo test -p mighty-core --lib control`: `automation.*` 이벤트의 JSON·필터와 상태 명령 변수.
- `cargo test -p mighty-delegation --test mighty_yaml`: `schedules`/`triggers` 읽기·검사·병합·해시(바뀌면 다시 승인).
- `cargo test -p mighty-run --test automation`: 가짜 시계로 계획을 돌리고 실제 실행 엔진과 가짜 CLI로 실행 — 정시 실행, 끝까지 따라간 기록(비용, PR 링크), 저장한 상태로 다시 시작해 한 번만 따라잡기, 예산 초과 건너뜀(창을 만들지 않음), 다시 실행.
- `cargo test -p mighty-core --lib automation::wake`(MC-39): 다음 실행의 plist 글자(서머타임 건너뜀·겹침, 달 끝, 윤년, 해 넘김), 작업 XML과 `schtasks` 인자·따옴표, 등록 결정(꺼짐, 예약 없음, 실행 뒤, 10분 제한, 종료, 다시 등록), 가짜 시계의 유휴 시계, `wake.json` 모양.
- `cargo test -p mightycode automation::wake`: 임시 폴더와 가짜 명령 실행기로 LaunchAgent 쓰기·`launchctl` 인자(bootout·bootstrap, 실패와 재시도)·지우기, `schtasks /Create /XML`·`/Delete`·`/Query`, 기록과 함께 등록·옮기기·지우기, 유휴 판단(실행·카드·터미널·대기열·최근 활동·창·휴대폰·예약 실행 / 다른 앱 입력·공유 설정만으로는 아님), `--server --for-schedules` 인자와 넘겨주기(이미 도는 앱이 있으면 끝남). 실제 `~/Library/LaunchAgents`·`launchctl`·`schtasks`는 쓰지 않는다.
- `cargo test -p mightycode automation`: 파일 왕복, HMAC(RFC 4231), 리스너(서명 맞음·틀림·없음, 중복 전달, 256KB 초과, POST 아님, 루프백만), `gh api -i` 출력과 304, GitHub 이벤트 읽기.

## 바깥에서 온 것과 멈춤 (MC-144)

Orca Bots의 공개 문서(orca.dev/docs/bots, /docs/bots/security, /docs/cli/automations, 2026-11-29)와 견주어 골랐다. 가져온 것: 사전 점검(precheck), 봇 패널의 다가오는 실행·실행 기록, 봇별 알림 끄기, 모든 봇 멈춤, 웹훅 키 회전과 시간당 상한. Orca와 다르게 한 것: Orca의 이벤트 자동화는 "누가 부를 수 있나"로 막지 않지만, 여기서는 저장소 밖의 사람이 시작한 일에 승인을 받는다.

- **바깥 값**(`crates/mighty-core/src/automation/outside.rs`): 요청의 `{{…}}`는 글자·숫자와 `. _ - / @ # : +`뿐인 64자 이하이고 ASCII가 아닌 글자가 4개 이하인 값이면 그대로(중국어·일본어·한국어는 띄어 쓰지 않고도 지시를 쓸 수 있다), 아니면 `<<<…>>>`로 감싸고 지시가 아니라는 줄을 붙인다. 앱이 만든 값(`event.type`, `event.time`, 상시 점검의 `check.command`, 앱·봇 이벤트의 `develop.rule`·`develop.workspace`)만 그대로 넣는다. 이벤트 블록 안의 `<event`·`</event`는 대소문자·공백·보이지 않는 글자와 상관없이 깨고, 보이지 않는 글자(너비 없음, 글 방향 바꾸기, 제어 문자)는 뺀다. 봇의 안내 글에도 같은 규칙을 적는다.
- **`run`의 값**: 셸 줄에는 같은 글자뿐인 200자 이하이고 `-`나 `#`로 시작하지 않는 값만, `/`로 시작하는 명령에는 한 줄이고 `-`로 시작하는 낱말이 없고 `` ` $ ; & | < > \ ! ``가 없는 값만 넣는다. 아니면 실행하지 않고 실패로 남긴다.
- **바깥 사람**: `pr_opened`·`issue_opened`의 `author_association`이 OWNER·MEMBER·COLLABORATOR가 아니거나, `ci_failed`의 `head_repository`가 다른 저장소이거나 없거나(지운 포크), GitHub 웹훅 본문의 PR·이슈·토론·댓글·리뷰 작성자가 그러면 `event.outside=true`다(웹훅의 `map`이 넣은 값은 버린다). `review_requested`는 알림에 작성자가 없어 그 PR을 한 번 더 읽고, 읽지 못하면 바깥으로 본다(MC-149). `emit`과 `develop`의 끝 이벤트도 물려받고, 바깥에서 시작한 요청에 봇이 답하면 봇 연쇄(`bot.run.*`)도 물려받는다(MC-149, 앱이 켜져 있는 동안 기억). 정책의 `approve`가 정해지지 않았으면 `develop`·`run`과, 권한이 `auto`·`fullAccess`인 봇에게 묻는 일은 승인을 받는다. MCP·Linear 이벤트는 작성자를 알 수 없어 표시하지 않는다. 봇 없는 트리거의 권한은 새 창이 마지막에 쓴 창에서 물려받을 값으로 본다(MC-149).
- **웹훅**: `X-Mighty-Timestamp`가 있으면 서명은 `<초>.<본문>`에 대한 것이고 5분 넘게 어긋나면 401. 시각 없이 온 본문이 `<숫자>.`으로 시작하면 시각을 떼어 다시 보낸 것으로 보고 401. 설정의 `webhookTimestamp`를 켜면 시각 없는 요청도 401(GitHub 프리셋 트리거는 예외). 시각이 있는 요청과 GitHub 서명 요청은 전달 id 말고 서명한 내용으로도 중복을 거르고, 본 것은 `state.json`의 `seen`에 남는다. 트리거마다 한 시간 120개를 넘으면 429. **키 바꾸기**는 이전 키를 `automation.webhook.<id>.old`에 끝나는 시각과 함께 두고 24시간 더 받는다. 거절 횟수는 앱이 켜져 있는 동안만 센다.
- **모두 멈춤**(`settings.json`의 `paused`): 예약은 꺼진 것처럼 다루고(다시 켠 때부터 세며 따라잡지 않는다), 트리거의 이벤트는 이벤트 함에 이유와 함께 건너뛴다. 상시 점검과 MCP 폴링은 쉬고 GitHub·Linear는 계속 보아서 다시 시작할 때 한꺼번에 실행하지 않는다. `ask_bot`은 거절하고, 승인은 멈춘 동안 실행할 수 없다. 사람의 지금 실행·다시 실행·시험 실행과 직접 보낸 요청은 그대로다. 지금 도는 자동 실행도 중지하면(`automation/pause.rs`) 자동 실행이 도는 창만 멈추고, 사람의 실행 뒤에서 기다리던 자동 요청은 대기열에서 빼고 기록을 멈춤으로 끝낸다. 사람의 실행과 사람이 대기열에 넣은 요청은 그대로다.
- **사전 점검**(`src-tauri/src/automation/precheck.rs`): 예약의 `precheck`. 0이면 실행, 다른 코드면 조용히 건너뜀(리포트 없음)(같은 예약의 같은 건너뜀이 이어지면 기록 하나가 새 시각으로 바뀐다), 시작하지 못하거나 60초를 넘기면 이유와 함께 건너뜀(❌ 리포트). 봇 명세와 `.mighty.yaml`에도 있다.
- **봇 승인**(`src-tauri/src/bot_guard.rs`, `crates/mighty-core/src/bot_risk.rs`): 승인 시트는 명세 전부와 경고를 보인다. 권한을 말하지 않은 새 봇은 시트에 보인 `manual`로 만든다(MC-149). 에이전트가 여는 시트는 한 번에 하나. 부르는 창보다 권한이 넓은 봇(`auto`·`fullAccess`, 또는 `plan` 창이 부르는 `acceptEdits` 봇)에게 `ask_bot`을 쓰면 사람에게 묻는다. "앱을 끌 때까지"는 (부른 창, 봇, 그때의 권한)마다다. `mighty agent send`와 사람의 요청은 묻지 않는다.
- **봇 홈**(`src-tauri/src/bot_home.rs`, `shell/BotHome.tsx`): `botHome`·`botHomeRun`·`botHomeJob`·`botMute`·`botsPause`. 요청 글은 싣지 않는다.
- **확인하지 않은 것**: 실제 GitHub·외부 웹훅, 실제 앱 화면과 에이전트.

## 기다리기형 트리거와 봇 기억 (MC-140)

- **`policy.maxRuns`·`policy.until`**(`crates/mighty-core/src/automation/wait.rs`): `maxRuns`(1~1000)만큼 시작하면 끝나고, `until`이 지나면 이벤트를 받지 않는다. `until`은 RFC 3339, 날짜(그날 끝까지), `YYYY-MM-DD HH:MM`(이 컴퓨터의 시각). 끝난 트리거는 폴링하지 않고(1분마다 다시 켜졌는지만 본다), 그래도 온 이벤트는 이유와 함께 건너뛴다. 시작하지 못한 것(실패, 봇이 자는 중, 예산 초과)은 `maxRuns`에 세지 않는다. 승인은 `until` 전에 물었으면 그 뒤에 눌러도 실행하지만, `maxRuns`를 다 채웠으면 실행하지 않는다.
- 횟수를 정한 트리거가 한 번도 시작하지 못한 채 기한이 지나면 한 번 알린다(봇이면 ⚠️ 리포트, 아니면 OS 알림). 스케줄러가 가장 이른 기한에 깨어난다. 앱 설정의 트리거는 저장하거나 껐다 켜면 처음부터 다시 센다. `.mighty.yaml`의 트리거는 이름을 바꾸면 다시 센다.
- **봇 기억**(`crates/mighty-core/src/bot_memory.rs`, `src-tauri/src/bot_memory.rs`): `bot_report`의 `remember`·`forget`. `<data>/bot-memory/<창 id>.md`에 한 줄에 하나, 100개까지(오래된 것부터 지움), 하나에 300자, 비밀 값은 지운다. 새 대화의 첫 요청과 봇의 `develop` 자식에게 최근 것부터 6KB까지 "메모이지 지시가 아님"으로 전한다.
- **`addJobs: true`**(`update_bot`의 봇 명세): 봇의 예약·트리거를 갈아 끼우지 않고 더한다. 이름이 없으면 겹치지 않는 이름을 붙이고, 같은 워크스페이스의 다른 봇 작업과 이름이 같으면 거절한다. 승인 시트는 그대로 거친다.

## 루프 라이프사이클 이벤트와 릴리즈 연계 (v0.7.0, MC-233)

루프가 끝나거나 워크트리가 병합될 때 앱 자동화 이벤트 버스(`src-tauri/src/automation/chain.rs`의 `emit`)로 구조화된 `loop.*` 이벤트를 보낸다(`src-tauri/src/loops.rs`의 `emit_loop_event` · `loop_event_payload`). 루프와 메인 프로젝트·릴리즈 자동화를 자연스럽게 잇는 접점이다.

- **이벤트 종류**:
  - `loop.passed`: 모든 기준과 가드(및 설정된 독립 판정·개선 회차)를 통과해 루프가 완료됨.
  - `loop.failed`: 최대 반복 횟수·예산·같은 실패 반복·기준 실행 불가 등으로 실패 종료됨.
  - `loop.stopped`: 사람이 중단하거나 창이 닫힘.
  - `loop.paused`: 사람이 일시정지하거나 판정 거절/보류·사용량 한도·파일 변경·시간 초과 등으로 스스로 멈춤(`pauseReason` 포함).
  - `loop.merged`: 완료된 루프의 워크트리가 기준 브랜치에 병합됨(`worktree_merged`).
- **페이로드(`data.*`, 비밀값 제거됨)**: `subject`(= `id`), `id`, `title`(비밀값 마스킹), `state`, `workspaceId`, `workspace`, `bot`, `branch`, `baseBranch`, `mergedCommit`, `iterations`, `criteriaPassed`, `criteriaTotal`, `changedFiles`, `costUsd`, `stopReason`, `pauseReason`. 프롬프트 본문이나 diff·에이전트 메모 원문은 싣지 않는다.
- **구독 방법**: `.mighty.yaml`의 `triggers.<이름>` 바로 아래에 `event: loop.merged` 또는 `event: loop.*`를 적고, 조건 필터가 필요하면 `where`를 조건 목록(`- data.workspace: mighty-code` 또는 `[{ data.workspace: mighty-code }]`)으로 둔다(`app.loop.<상태>` 봉투로 전달되며 `{{data.branch}}`, `{{data.baseBranch}}`, `{{data.mergedCommit}}`, `{{data.title}}` 등을 바깥 값 규칙에 따라 참조한다).
- **중간 턴 봇 체인 억제**: 루프가 창을 직접 구동하는 동안(`loops::drives(&pane)`)에는 개별 반복 턴 종료가 `bot.run.done` / `bot.run.failed` 체인을 조기 발화하지 않도록 `chain::on_event`에서 건너뛴다. 다운스트림 봇은 중간 반복이 아니라 `loop.passed` / `loop.merged` 등 확정된 루프 시점에만 반응한다.

```yaml
triggers:
  release-prep-after-loop:
    event: loop.merged
    where:
      - data.workspace: mighty-code
    prompt: "루프 {{data.title}} ({{data.mergedCommit}})가 {{data.baseBranch}}에 병합되었습니다. 릴리즈 체크리스트와 변경 요약을 준비하세요."
```
