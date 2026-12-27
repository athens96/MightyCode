# 성능 측정 (MC-299)

앱이 얼마나 빠르고 가벼운지 재는 두 가지: GitHub 호스티드 러너에서 도는 **성능 시나리오**와, 앱이 평소에 `perf.log`에 남기는
**평소 사용 기록**. 기준값 잡기(MC-300), 병목 고치기(MC-301~303), CI 성능 예산(MC-304)은 이 두 기록을 쓴다.

## 성능 시나리오 (`src-tauri/src/perf.rs`)

`MightyCode --smoke-test --perf-scenario --smoke-exit --profile <빈 폴더>`가 스모크 대신 돈다. 빈 프로필에 Claude 창 4개(창마다 기록
300개, 끝난 요청 15개)를 만들고 페이지에서 단계마다 시간을 잰다. AI에는 아무것도 보내지 않는다(보내기는 앱 자신의 `--help-demo-cli`가
바로 답한다). 결과는 프로필의 `perf-result.json`, 단계 표시와 호스트의 느린 단계는 `perf.log`.

### 돌리는 법

- **CI**: `.github/workflows/perf.yml`. Actions 탭에서 *Perf scenario*를 직접 실행(`runs`: OS마다 몇 번)하거나, `release/*` 브랜치에서
  `main`으로 여는 릴리스 PR에서 돈다. `macos-latest`(Apple silicon)와 `windows-2025`에서 릴리스 빌드(`npm run tauri build -- --no-bundle`,
  기본 기능의 `dev-harness` 포함)를 만들어 돌리고, 결과를 아티팩트 `perf-result-macos`, `perf-result-windows`로 남긴다. 필수 검사가 아니다.
  self-hosted Mac 러너는 쓰지 않는다(그 Mac에서는 앱을 하나 더 띄우면 안 된다).
- **손으로**: `pwsh scripts/perf-scenario.ps1 -Executable <MightyCode 실행 파일> [-Runs N] [-State <폴더>] [-Out <폴더>]`. 실행마다 새
  프로필에서 돌리고 `perf-result.json`, `perf.log`, 앱 로그를 `<Out>/<시각>-tauri-page-<n>/`(기본 `release/perf/`)에 모아 표로 보인다.
  `-State`는 `workspace-state.json`이 있는 폴더로, 그 창들을 복사본에서 읽어 잰다(`MIGHTY_PERF_STATE`). 창이 열리므로 도는 동안 컴퓨터를
  만지지 않는다. 개발 Mac에서는 앱을 하나 더 띄우지 않으므로 돌리지 않는다.

### 순서

한 바퀴는 `idle` → `switchTabsMighty` → `addPane` → `streamMighty` → `sendBlockMighty`. 각 단계 앞에 2초 쉰다. 첫 바퀴가 끝나면
**큰 상태**를 띄우고 같은 바퀴를 한 번 더 돈다(`bigState`).

- 큰 상태: 긴 대화 창 4개(첫 바퀴와 같은 창), 루프 20개, 알림 200개. 루프는 앱이 처음 읽기 전에 프로필의 `loops.json`에 써 둔 끝난
  루프 20개(`perf::seed_profile`)다. 루프 스위치가 기본처럼 꺼져 있어 첫 바퀴에는 페이지에 보이지 않고, 큰 상태에서 켠다. 루프마다 창과
  워크스페이스는 만든 id라 어떤 창도 루프를 돌리지 않는다. 알림은 시나리오의 창들에 붙은 끝난 요청 알림 200개(3개 중 1개는 안 읽음).
  모두 시나리오의 빈 프로필 안에만 쓴다. 사용자의 상태 파일은 건드리지 않는다.

### `perf-result.json`

C# 0.4.59와 같은 키를 같은 순서로 쓰고(`native/contracts/fixtures/perf-result-csharp-0.4.59.json`, 테스트가 확인), MC-299의 키를 덧붙인다.

| 키 | 뜻 |
|---|---|
| `completed`, `startedAt`, `finishedAt`, `errors` | 끝까지 돌았는지, 시각, 페이지·호스트 오류 |
| `paneCount`, `tabCount`, `totalLogEntries`, `activePaneLogEntries`, `graphRuns`, `windowSize` | 잰 상태 |
| `phases.<단계>` | 첫 바퀴의 단계들 |
| `phases.<단계>.ops`, `opMedian`, `opP95`, `opMax`, `capped` | 동작마다 동작에서 DOM이 결과를 보인 다음 프레임까지(ms). 30초에 걸린 동작 수 |
| `phases.<단계>.stall` | 앱 UI 스레드에 16ms마다 보낸 틱이 늦은 정도: `lateBeyond33SumMs`, `maxLateMs`, `over100`, `over250` |
| `phases.<단계>.pageLongTasks` | 페이지의 long task(`observed`: 엔진이 Long Tasks API를 지원하는지. WebKit은 `false`라 Mac에서는 0) |
| `phases.<단계>.memory` | 단계가 끝날 때 상주 메모리: `hostRssMB`(앱 프로세스), `webRssMB`(페이지 엔진 프로세스 합), `webProcesses` |
| `phases.<단계>.pushVolume` | 단계 동안 호스트 → 페이지 메시지: `pushes`, `bytes`, `bytesPerSecond`, `top`(바이트가 많은 종류 8개: `kind`, `pushes`, `bytes`). 호출의 답은 `result` 종류로 센다 |
| `phases.idle` | 30초 동안 아무것도 하지 않은 상태(멈춤 탐지 틱도 멈춘다). `seconds`, `host`·`web`마다 `cpuMs`, `cpuPercent`(코어 하나 기준), `wakeups`, `wakeupsPerSecond`, `idleWakeups`, `web.processes`, 그리고 `pageLongTasks`, `memory`, `pushVolume` |
| `bigState.seeded` | 큰 상태: `panes`, `logEntries`, `loops`, `loopsEnabled`, `notices` |
| `bigState.phases.<단계>` | 큰 상태에서 다시 잰 단계들(모양은 `phases`와 같다) |
| `everydayLine` | 시나리오 전체에 대한 평소 사용 기록 한 줄(아래) |
| `perfLog`, `perfLogSteps` | `perf.log` 경로와 단계별로 더한 호스트의 느린 단계(16ms 이상) |
| `fullRenders`, `tabSwitchesInPlace`, `paneAddsInPlace`, `gc` | C# 호스트에만 있던 값. Rust 호스트에서는 늘 0 |

**페이지 엔진 프로세스**: Mac은 WKWebView의 `com.apple.WebKit.*`(WebContent, Networking, GPU) 중 시스템이 앱에 책임을 묻는 것
(`responsibility_get_pid_responsible_for_pid`. launchd가 띄우므로 앱의 자식이 아니다), Windows는 앱 아래의 `msedgewebview2.exe` 전부.
Mac에서는 `.app` 번들로 띄울 때와 달리 셸·CI 러너(`pwsh`, GitHub Actions)에서 바이너리를 직접 띄우면 책임 프로세스가 앱 자신이 아니라
상위 러너·셸(`responsible(own)`)로 상속되므로, WebKit 프로세스의 책임 체인이 앱 자신 또는 `responsible(own)`(단, `pid > 1`)과 같으면
같은 앱의 프로세스로 집계하고 `proc_name`이 비거나 잘릴 때는 `proc_pidpath`의 실행 파일 이름까지 확인한다(MC-311).
이 Mac 함수는 SDK에 없으므로 링크하지 않고 처음 쓸 때 `dlsym`으로 찾는다. 없는 macOS에서도 앱은 뜨고, 그때 웹 쪽 값은 알 수 없음으로
남는다: `memory.webRssMB`·`webProcesses`와 `idle.web`이 `null`, perf.log 줄은 `web unknown`.

**시나리오 안정화 (MC-311)**:
- `addPane`: 이미 에이전트 창이 열린 워크스페이스에 새 Claude 창을 추가하면 워크트리 선택 시트(`paneWorktreeChoice`)가 열리므로,
  시나리오가 `[data-testid=pane-worktree-same]`(또는 필요 시 `[data-testid=resume-choice-new]`)를 눌러 같은 폴더에서 새 창을 연다.
- `sendBlockMighty`: 호스트가 다음 애니메이션 프레임 전에 응답하고 `Motion.pendingShowAfter` 안에서 임시 블록(`[data-pending-request]`)을
  정리하더라도, 시나리오가 실제 요청 블록(`.mighty-block[data-kind="request"]`, `[data-testid=timeline-group]`, 사용자 항목)까지 함께
  감지한다. 또한 각 턴마다 `--help-demo-cli`의 마커 파일과 실행 상태·컴포저 idle 상태(`mode-send`)를 모두 확인한 뒤 다음 턴을 보낸다.
- `.github/workflows/perf.yml`: `addPane`·`sendBlockMighty` 30초 상한은 해소됐다. 묶지 않은(`--no-bundle`) 빌드 옆에는
  `claude-mods`가 없어 보내기 20번이 모두 `Mighty bridge Mod` 오류로 실패하고 턴마다 30초를 기다렸다. 그래서 한 번 실행에
  Windows 약 14분, Mac 약 19분이 걸렸다(MC-314). 이제 실행 단계가 `mods/mighty-bridge`를 exe 옆 `claude-mods`로 복사하므로
  보내기 단계는 Windows 약 2초, Mac 약 8초이고, 한 번 실행은 두 OS 모두 약 2분이다(MC-315). 이 수정 전의 `sendBlockMighty`
  수치는 실패한 보내기를 잰 것이라 그 뒤 수치와 비교하지 않는다.
- **러너 이미지**: 같은 `macos-26-arm64` 라벨에서도 이미지(`ImageVersion`)가 바뀌면 수치가 흔들린다(MC-314: `20261207` 이미지의
  Mac 창 추가가 `20261130` 이미지보다 약 90 ms 빨랐다). 결과 폴더의 `runner-image.txt`를 보고 **같은 이미지끼리만** 비교한다. 전후 비교는
  두 브랜치를 같은 시각에 함께 돌리는 것이 가장 낫다.

**null이 되는 값**: Windows에는 프로세스별 깨어남 횟수를 싸게 읽을 길이 없어(문맥 전환은 스레드별, `NtQuerySystemInformation`) `wakeups`,
`wakeupsPerSecond`, `idleWakeups`가 `null`이다. Mac의 `wakeups`는 `ri_interrupt_wkups`, `idleWakeups`는 `ri_pkg_idle_wkups`
(활성 상태 보기의 "유휴 깨우기")다. 메모리는 Mac은 `ri_resident_size`, Windows는 작업 집합(working set)이다.

## 성능 예산 (MC-304)

릴리스 PR에서 `perf.yml`이 돈 뒤, 잡 `Perf budget`이 두 OS의 결과를 저장소의 기준선 `perf/baseline-{macos,windows}.json`과 비교한다
(`scripts/perf-budget.mjs`). **경고만 하고 막지 않는다.** 결과는 실행 요약과 PR 덧글 하나(`<!-- perf-budget -->`로 찾아 매번 고쳐 쓴다)에 표로 남고,
재측정 결과에 따라 경고 수준을 정한다.

- **자동 재측정(MC-351)** 릴리스 PR은 OS별 5회, 수동 실행은 지정한 `runs`만큼 먼저 측정한다. 예산을 넘은 OS만 같은 잡에서 같은 빌드로
  5회 더 측정한다. 매회 새 프로필을 쓰고 추가 측정은 한 번으로 제한한다. 두 묶음은 각각 중앙값(long task는 최댓값)을 구하고
  최초 결과와 별도로 `perf-recheck-macos` 또는 `perf-recheck-windows`에 재측정 결과를 보관한다.
  두 번 모두 초과하면 **재현**, 두 번째에만 초과하면 **재측정에서만 초과**로 경고한다. 최초에만 초과하면 **재현 안 됨**으로 알림을 남긴다.
  측정 누락이나 두 묶음 간 이미지 불일치는 판정을 보류한다. 내려받은 결과는 다음 명령으로 다시 비교할 수 있다.
  `node scripts/perf-budget.mjs compare /tmp/perf-run --runs 5 --recheck 5` (수동 실행은 `--runs`를 최초 횟수에 맞춘다).

- **지표**(두 바퀴 모두): 탭 전환·창 추가·스트리밍·보내기의 `opMedian`·`opP95`, 유휴 호스트·웹 CPU와 RSS, 스트리밍의 UI 스레드 지연 합과 push 양,
  그리고 100 ms 넘는 페이지 long task 수. 모두 클수록 나쁘다.
- **판정**: 이번 중앙값이 기준선 중앙값보다 **20% 넘게, 그리고 지표별 최소 폭보다 크게** 나빠지면 '나빠짐'이다. 최소 폭은 시간 10 ms(p95 15 ms),
  CPU 1%p, RSS 15 MB, 지연 합 500 ms, push 10 KB/s다. 보내기 p95는 예산이 35%다. long task는 하나라도 늘면 알린다.
- **흔들림 폭**(MC-304에서 잰 값): 같은 코드·같은 이미지의 3회 대 3회(대조군 48648729228 대 48648735706)에서 56개 지표 중 맥 보내기 p95 하나만
  +24%로 넘었다(예산을 35%로 둔 까닭). 1회만 비교하면 같은 코드에서도 경고가 1~4개 났다(맥 보내기, Windows 시작 직후 유휴 CPU 등).
  맥은 잡마다 다른 VM에서 돌아 **잡 사이** 흔들림이 더 크다. MC-315 수정 뒤 같은 코드·같은
  이미지의 1회(48698826449)를 3회 기준선(48699378107)과 비교하자 맥은 탭 전환 +51%, 보내기 p95 +293% 등 7개가 넘었고 Windows는 0개였다.
  같은 VM에서 경고가 재현돼도 VM 자체의 영향은 남는다. 원인을 좁힐 때는 같은 이미지의 다른 VM에서도 기준 커밋과 비교한다.
- **러너 이미지**: 기준선과 이번의 `runner-image.txt`가 다르면 표 위에 알린다. 그때의 차이는 이미지 탓일 수 있다(MC-314).
- **VM 차이**(MC-327): 0.7.8 PR의 맥 탭 전환 경고(43→58 ms)는 같은 이미지(`macos26 20261130.0538.1`)에서 기준선 커밋 a0174ca9와
  bde3db44를 3회씩 다시 돌리자(48770472832 대 48770467979) 68→58 ms로 오히려 줄었다. 기준선을 잰 VM이 빨랐던 것이다. 같은 비교에서
  창 추가는 -50%(MC-292·303), 보내기 p95는 -38%라 기준선을 bde3db44의 결과로 갱신했다.
- **이미지 차이**(MC-550): 0.8.13 PR의 Windows 창 추가 p95 경고(94.7→116 ms)는 이미지 탓이었다. 새 이미지(`win25-vs2026 20261213.340.1`)에서
  10회씩 다시 재자 기준선 커밋 bde3db44(0.7.8)도 108.7 ms였고 0.8.9는 104.3, 0.8.12는 106.8, 0.8.13은 105.5 ms였다
  (52068870718, 52063618579, 52063621020, 52063624512). 그래서 Windows 기준선을 0.8.13의 결과로 갱신했다. 맥은 넘은 지표가 없어 그대로 뒀다.
- **기준선 갱신**: 수치를 옮기려고 만든 변경이 병합됐을 때, 또는 기준선 커밋을 새 이미지에서 다시 재서 차이가 이미지 탓임을 확인했을 때만 갱신한다.
  앞의 경우 그 커밋에서 `runs=3`, 뒤의 경우 두 커밋 모두 `runs=10`으로 돈 결과를 쓴다.

  ```bash
  gh run download <run id> --dir /tmp/perf-run
  node scripts/perf-budget.mjs baseline /tmp/perf-run/perf-result-macos --os macos --commit <sha> --run <run id>
  node scripts/perf-budget.mjs baseline /tmp/perf-run/perf-result-windows --os windows --commit <sha> --run <run id>
  ```

  손으로 비교: `node scripts/perf-budget.mjs compare /tmp/perf-run`. 테스트: `node --test scripts/tests/perf-budget.test.mjs`.

## 평소 사용 기록 (`src-tauri/src/perf_meter.rs`)

앱이 평소에 5분마다 `<데이터>/perf.log`에 한 줄을 남긴다. 진단 묶음이 이미 이 파일을 넣으므로(`logs/perf.log`) 사용자의 실제 수치를
앱을 하나 더 띄우지 않고 얻는다. 어디로도 보내지 않는다. 1MB를 넘으면 `perf.log.1`로 옮기고 새로 쓴다. 스모크에서는 쓰지 않는다(스모크는
프로필의 파일을 하나하나 비교한다). 성능 시나리오는 끝에 한 줄을 직접 쓴다.

```
2026-12-09T14:05:00.123     usage   over 300 s | host rss 212.4 MB cpu 0.80% wake 12.1/s | web x3 rss 388.0 MB cpu 1.20% wake 30.2/s | push 1.2 KB/s 3.4/s | long tasks 2 max 180ms sampled
```

- `host`, `web xN`: 앱 프로세스와 페이지 엔진 프로세스 N개의 상주 메모리, 그동안의 CPU(코어 하나 기준), 초당 깨어남(Windows는 `-`)
- `push`: 호스트 → 페이지 메시지의 초당 바이트와 초당 개수
- `long tasks`: 그동안 페이지의 100ms 이상 작업 수와 가장 긴 것. 페이지(`app/longTasks.ts`)가 10초에 한 번까지 `perfLongTasks`로
  알린다. WebView2는 Long Tasks API로 모두 센다. WebKit에는 그 API가 없어 1초 타이머가 늦은 정도를 재며(100ms 이상이면 그 길이의 작업
  하나), 타이머가 돌 때 걸친 작업만 보이므로 수와 최댓값이 실제보다 작거나 같다. 이때 줄 끝에 `sampled`가 붙는다. 창이 가려져 있을 때와
  10초 넘게 늦은 경우(잠자기)는 세지 않는다.
- **가려진 창의 long task (MC-328)**: 맥에서 창이 완전히 가려지거나 최소화되거나 다른 Space에 있거나 디스플레이가 잠들면 WebKit이
  `document.hidden`을 false로 둔 채 타이머를 약 2초로 늦춘다. 그래서 0.7.7의 41시간 기록에서 153줄(디스플레이가 잠든 2026-12-11
  05:28~06:18 등)이 `long tasks 150 max ~1180ms sampled`였다. 실제 작업이 아니라 측정 오류다. 이제 두 겹으로 버린다.
  - 호스트(`perf_meter.rs`): 메인 창의 `NSWindow.occlusionState`(Visible 비트)와 디스플레이 잠자기·세션 전환
    (`mighty-platform-macos/src/window_visibility.rs`)를 따라, 보고가 덮을 수 있는 13초(보고 지연 10초 + 탐침 1초 + 여유) 내내 창이 보인
    경우에만 센다. 창이 다시 보인 직후 13초의 보고는 버린다.
  - 페이지(`app/longTasks.ts`): 페이지에 포커스가 없고 0.8~1.4초 늦은 탐침이 3번 넘게 이어지면 스로틀로 보고 세지 않는다. 그런 탐침
    1~2번 뒤에 제때 온 탐침이 오면 앞의 것들은 실제 작업으로 센다.

줄에 ` ms `가 없으므로 시나리오의 `perfLogSteps`가 이 줄을 단계로 읽지 않는다.

push 수는 `host.rs`의 메시지 스레드와 `surface.rs`의 push에서 센다: 메시지마다 잠금 한 번과 맵 조회 한 번이고, 처음 본 종류가 아니면
할당이 없다.

## 호스트 유휴 CPU와 시계 (MC-328)

0.7.7 평소 기록(약 41시간, 5분 줄 501개)에서 호스트 CPU 중앙값은 19.8%(p90 40%), push가 1 KB/s 미만인 조용한 구간(153개)도 5.6%,
깨어남 58/s였다(웹은 0.05%). 실행 중인 0.7.7 앱을 `sample <pid> 5`로 본 결과(에이전트가 돌던 때) 대기가 아닌 표본은 `mighty-pet`
스레드가 13%(펫 프레임을 CoreGraphics로 그리기: 진행 카드의 흐린 줄마다 창 크기 투명 레이어, 프레임마다 CoreText 배치), 메인 스레드가
6%(그중 약 5%는 Core Animation이 새 펫 이미지마다 장치 RGB를 화면 색 공간으로 바꾸는 일), `state-saver` 4.6%(저장, 활동 중에만),
`pane-clock` 1.8%(Mighty 투영, 활동 중에만)였다. 다른 시계들은 깨어나기만 하고 CPU는 거의 쓰지 않는다.

펫이 유휴에서도 1초에 약 5.5번(유휴 줄 6프레임이 1.1초에 한 바퀴) 새 그림을 그리므로 조용한 구간 CPU의 대부분은 펫으로 본다(추정).
고친 것:

- **펫이 보이지 않으면 그리지 않는다**: 펫 패널의 occlusion 상태(디스플레이 잠자기, 화면 잠금)를 따라 보이지 않는 동안 프레임을 그리지 않고
  들고 있다가 다시 보이면 그린다. 그동안 펫 시계는 1초에 한 번만 깨어나 창 상태만 읽는다(`PetWindow::visible`).
- **같은 그림은 다시 그리지 않는다**: 렌더러가 최근 프레임 8개(최대 12 MiB)를 그림(위치 제외)으로 기억한다(`pet/draw.rs` `Frames`). 유휴
  줄의 그림 6개는 한 번씩만 그리고 같은 `CGImage`를 다시 보인다. 렌더 스레드에서 유휴 프레임 0.18 ms → 0.002 ms(릴리스, 이 Mac,
  `idle_loop_frame_cost`). Core Animation은 이미지마다 색 맞춘 복사본을 두므로 메인 스레드의 색 변환도 그림마다 한 번이 될 것으로
  본다(앱을 띄워 재지 못한 추정. 설치 뒤 `sample`로 확인).
- **흐린 그룹은 제 크기의 레이어로**: 진행 카드의 끝난 줄(불투명도 0.75)마다 창 전체 크기 투명 레이어를 만들던 것을 그룹 사각형(+2 DIP)으로
  줄였다. 흐린 줄 5개인 프레임 4.7 ms → 0.58 ms(`faded_lines_frame_cost`, 3회씩).
- **보이지 않는 창에서는 시계를 늦춘다**: 메인 창이 보이지 않으면(occlusion, 디스플레이 잠자기) MC-301의 숨은 페이지처럼 다룬다(push 페이싱).
  `bridge-poll`·`pane-clock`·`shell-clock`은 숨은 동안 1초를 통째로 자고(전에는 10·33·4번 깨어 건너뛰었다), 다시 보이면 곧바로 깬다.
  강제 git 읽기(자식 프로세스)는 10초 → 숨은 동안 60초, `terminal-clock`은 32 ms → 256 ms. 스모크(시나리오 포함)에서는 창 상태를 따르지
  않는다.

| 스레드 | 주기 (보일 때 → 숨었을 때) | 아무것도 바뀌지 않을 때 하는 일 |
|---|---|---|
| `host-message`, `host-flush`, `state-saver` | 일이 올 때만 | 기다림 |
| `bridge-poll` | 100 ms → 1 s | 리비전 비교, 0.5초마다 git 키 비교, 10초(숨으면 60초)마다 git 강제 읽기 |
| `pane-clock` | 30 ms(Mighty 120 ms) → 1 s | 창마다 더러움 표시 비교 |
| `shell-clock` | 250 ms → 1 s | 셸 모델 키 비교, 네이티브 뷰 |
| `terminal-clock` | 터미널 창이 있으면 32 ms → 256 ms, 없으면 256 ms | 창마다 출력·꼬리말 비교 |
| `shell-activity` | 터미널 창이 있을 때 500 ms | 셸 활동 읽기 |
| `status-line-clock` | 상태 줄을 켠 뒤 500 ms | 창마다 상태 줄 갱신 차례 확인 |
| `ouroboros-dashboard` | 200 ms | 지켜보는 창마다 읽을 차례 확인 |
| `background-output-clock` | 1 s | 백그라운드 출력 꼬리 |
| `style-watcher` ×3 | 500 ms(바뀐 뒤 125 ms) | 스타일 폴더 읽기 |
| `pane-ports` | 창이 보일 때 10 s | 포트와 PR 읽기 |
| `main-watchdog` | 1 s | 메인 큐 핑 |
| 펫 시계(tokio) | 1/12 s → 패널이 안 보이면 1 s | 장면 비교, 바뀌었으면 그리기 |
| `retention-gc` / `perf-usage` | 60 s / 5분 | 정리 / 기록 한 줄 |

전후 수치: 보일 때의 시계 깨어남은 그대로이고, 숨은 동안 세 호스트 시계는 47/s → 3/s, 터미널 시계 31/s → 4/s(코드로 센 값). 펫은
위의 프레임 비용. 조용한 구간 전체 CPU의 전후는 이 빌드를 설치한 뒤의 `perf.log`로 확인한다. 남은 것: 보일 때의 30 ms `pane-clock`과
32 ms `terminal-clock`은 출력 지연과 맞바꾸는 값이라 그대로 두었다(이벤트로 깨우려면 터미널 크레이트의 출력 경로를 바꿔야 한다).

## 페이지 메모리 상한 (MC-298 5단계)

층별 상한과 흐름을 한곳에 모은 설명은 [메모리 구조](memory.md)에 있다.

- 닫힌 창: 델타의 `removed`와 이제 통째 스냅숏(재동기화)에서 사라진 창의 페이지 기록을 모두 지운다(`store.ts` `forgetPanes`: 활동, 요청,
  컴포저, 카드, 초안 채움, Mighty 모델, 영수증, 미리보기, 자기 보내기 수, 놓은 대기열 항목). 코드 색칠 캐시·객체 URL·접힘 상태
  (`pictures/paneCleanup.ts`)는 이제 셸에서도 정리해 Mighty 보기가 없을 때도 지운다.
- 캐시 상한: Markdown 파싱 512개·4 MB, 코드 색칠 200개·2 MB(MC-303), 대화의 그림 썸네일은 MC-330부터 data URL을 들지 않고
  주소만 든다(아래 '큰 문자열 빼기'), 펫 프레임 8개·12 MiB.
- 창마다 대화 기록 상한은 하지 않았다. 페이지는 스냅숏의 `logs`를 그대로 들고 있고, 호스트에는 오래된 블록을 쪽으로 달라는 RPC가
  없다(배경 워크스페이스의 본문은 이미 디스크로 내린다, `body_on_disk`). 쪽 RPC와 페이지의 블록 상한은 델타·재동기화·Mighty 투영이
  모두 전체 `logs`를 가정하므로 따로 일감으로 한다. MC-329에서 했다(아래 "페이지 대화 기록 창").

## 메인 스레드 멈춤 기록 (MC-324, `src-tauri/src/hang_watch.rs`)

Mac에서 앱이 응답하지 않을 때 다음 멈춤의 원인을 증거로 찾기 위한 장치다. `main-watchdog` 스레드가 1초마다 메인 디스패치 큐에 빈 작업(핑)을
넣고, 핑이 5초 넘게 처리되지 않으면 멈춤으로 본다. 그때 한 번:

1. `/usr/bin/sample <자기 pid> 3 -mayDie -file <로그>/hangs/hang-<현지 시각>.txt`로 3초 동안 모든 스레드의 스택을 샘플링한다
   (`<로그>`는 `host.log`가 있는 `tauri-logs`, 보통 `~/Library/Application Support/MightyCode/tauri-logs/`).
2. `host.log`에 `main thread: no answer for 5.0 s; sampling it to hangs/hang-20261211-153759.txt` 한 줄을 남긴다.
3. 메인 스레드가 다시 답하면 `main thread: answered again after 35.2 s` 한 줄을 남긴다. 그 뒤에야 다음 멈춤을 다시 기록한다.

- `hangs/`에는 가장 최근 보고서 10개만 남긴다. 진단 묶음이 `logs/hangs/hang-*.txt`로 넣는다(각각 마지막 2MB).
- 메인 스레드가 첫 핑에 답하기 전(앱 시작 중)은 멈춤으로 보지 않는다. 감시 스레드 자신이 3초 넘게 늦게 깨면(잠자기, App Nap) 그
  핑의 시간을 다시 센다.
- 스모크와 앱 종료 중에는 돌지 않는다. Windows에는 없다.
- 보고서에서 `com.apple.main-thread` 스레드의 가장 깊은 공통 프레임이 메인 스레드가 기다리던 곳이다.

## 큰 문자열 빼기 (MC-330)

층별 상한과 흐름을 한곳에 모은 설명은 [메모리 구조](memory.md)에 있다.

페이지의 JS 힙에 큰 문자열을 들고 있지 않는다. 휴대폰·원격 미러·CLI는 호스트 상태에서 따로 만들므로 지금처럼 전체를 받는다.

- **도구 출력**: 페이지로 가는 스냅샷과 델타만 페이지용 `JsonOut::page()`로 쓴다(`delta.rs`). 이 writer는 `activity.output`이
  미리보기보다 길면 앞 2줄(최대 240자, `mighty-core` `output_preview`)만 쓰고 `outputBytes`(전체 바이트 수)와 `outputCut: true`를 붙인다.
  뒤에 공백만 남으면 자르지 않는다. 블록을 펼치면 페이지가 `activityOutput {paneId, entryId}`로 전체를 받는다(`page_logs.rs`, 창의 로그와
  실행 기록의 항목에서 찾는다. 창이나 항목이 없으면 null이고, 디스크에 있는 본문은 읽지 않는다). 받는 동안은 미리보기와 "불러오는 중"
  줄을, 실패하면 "불러오지 못했습니다"와 다시 시도 버튼을 보인다(`conversation/Entry.tsx` `WholeOutput`). 받은 출력은 창·항목·크기를
  키로 2 MiB(UTF-16 기준) LRU에 두고 창을 닫으면 버린다(`conversation/activityOutput.ts`, `pictures/paneCleanup.ts`). 접힌 블록은
  예전과 같다.
- **썸네일**: 호스트의 비동기 커스텀 스킴 `mightyimage`가 그림 바이트를 바로 내보낸다(`page_logs.rs` `image_protocol`). 주소는
  `<imageBase>/<paneId>/<hash>`이고 맥은 `mightyimage://localhost/…`, Windows는 페이지의 스킴을 따라 `http(s)://mightyimage.localhost/…`다.
  페이지는 `imageBase` RPC로 앞부분을 한 번 받고 주소만 든다(`pictures/logImages.ts`). 처리기는 `main` 웹뷰에만 답하고, 해시(16진 64자)와
  창 id(영문·숫자·`-`·`_`, 128자 이하)를 검사한 뒤 그 창의 로그가 그 해시로 가리키는 그림만 그림 캐시에서 읽는다. 주소의 경로는 파일
  시스템에 닿지 않는다. 그 밖은 404다. SVG는 PNG로 그리고 8 MB를 넘으면 404, 동시에 8개까지 읽고 `nosniff`,
  `Cache-Control: private, max-age=86400`(해시가 내용을 가리킴)을 붙인다. `<img>`는 `loading="lazy"`, `decoding="async"`이고 실패하면
  "그림을 더 이상 찾을 수 없음"을 보인다. 그림 보기도 같은 주소를 쓴다. 예전의 `imageData` RPC와 페이지의 data URL 캐시(64개·24 MiB, `conversation/thumbnails.ts`)는 없앴다.
  페이지 CSP의 `img-src`에 `mightyimage: http://mightyimage.localhost https://mightyimage.localhost`를 더했다.

## 페이지 대화 기록 창 (MC-329)

층별 상한과 흐름을 한곳에 모은 설명은 [메모리 구조](memory.md)에 있다.

페이지는 창마다 대화 기록의 마지막 블록 몇 개(창)만 들고 있다. 창이 많고 대화가 길어도 페이지 메모리는 창 크기 × 창 수를 넘지 않는다.
호스트는 기록을 다 들고 있고, 휴대폰·원격 미러·CLI `read`·대화 검색은 그대로 호스트 상태에서 만든다.

- 크기(`src-tauri/src/delta.rs`): 화면에 보이는 창 120개(`VISIBLE_WINDOW`), 화면 밖의 불러온 창 24개(`HIDDEN_WINDOW`)이면서 글자
  256 KiB(`HIDDEN_WINDOW_BYTES`) 이하(마지막 블록은 늘 넣는다). 본문이 디스크에 있는 창은 지금처럼 요약의 블록만 보낸다.
- 페이지가 받는 창에는 `logsBefore`(창보다 오래된 호스트 블록 수)가 붙는다. `Bridge`가 창끼리 비교하므로 창이 밀리고(앞에서 빼고 뒤에
  붙이고), 커지고(새 목록 변경 `prepended`), 줄어드는 것이 모두 보통 delta로 간다. 스냅샷과 재동기화도 창만 보낸다.
- 위로 스크롤해 화면 하나 안쪽에 오면 페이지가 `extendLogWindow {paneId, count?}`(기본 100개, `log_window.rs`)를 한 번에 하나씩
  부른다. 답은 null이고 블록은 다음 delta로 온다. 늘린 창은 그 창이 화면에서 사라지거나 닫히면 기본 크기로 돌아간다. 블록이 앞에
  붙거나 앞에서 빠져도 화면의 첫 블록 자리는 그대로다(`virtual.ts` `AnchorKeeper`: 읽던 블록이 실제로 움직인 그림에서만 스크롤 위치를 써서
  트랙패드 관성 스크롤도, 뒤 블록이 자라는 delta도 독자의 스크롤을 되돌리지 않는다; MC-333).
- 창 메뉴의 실행 기록 복사는 호스트가 전체 기록으로 만들어 클립보드에 넣는다(`paneLogText`).
- 호스트의 기록 상한(`mighty-run` `apply.rs` `MAXIMUM_ENTRIES` 400개)은 그대로다. 그보다 오래된 블록은 위로 스크롤해도 오지 않는다.
