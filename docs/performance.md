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
예산을 넘은 지표마다 `::warning`이 붙는다.

- **지표**(두 바퀴 모두): 탭 전환·창 추가·스트리밍·보내기의 `opMedian`·`opP95`, 유휴 호스트·웹 CPU와 RSS, 스트리밍의 UI 스레드 지연 합과 push 양,
  그리고 100 ms 넘는 페이지 long task 수. 모두 클수록 나쁘다.
- **판정**: 이번 중앙값이 기준선 중앙값보다 **20% 넘게, 그리고 지표별 최소 폭보다 크게** 나빠지면 '나빠짐'이다. 최소 폭은 시간 10 ms(p95 15 ms),
  CPU 1%p, RSS 15 MB, 지연 합 500 ms, push 10 KB/s다. 보내기 p95는 예산이 35%다. long task는 하나라도 늘면 알린다.
- **흔들림 폭**(MC-304에서 잰 값): 같은 코드·같은 이미지의 3회 대 3회(대조군 48648729228 대 48648735706)에서 56개 지표 중 맥 보내기 p95 하나만
  +24%로 넘었다(예산을 35%로 둔 까닭). 1회만 비교하면 같은 코드에서도 경고가 1~4개 났다(맥 보내기, Windows 시작 직후 유휴 CPU 등).
  그래서 릴리스 PR도 OS마다 3회 돈다. 맥은 잡마다 다른 VM에서 돌아 **잡 사이** 흔들림이 더 크다. MC-315 수정 뒤 같은 코드·같은
  이미지의 1회(48698826449)를 3회 기준선(48699378107)과 비교하자 맥은 탭 전환 +51%, 보내기 p95 +293% 등 7개가 넘었고 Windows는 0개였다.
  그래서 **맥에서만 난 경고는 `perf.yml`을 다시 돌려 또 나올 때만** 나빠진 것으로 본다.
- **러너 이미지**: 기준선과 이번의 `runner-image.txt`가 다르면 표 위에 알린다. 그때의 차이는 이미지 탓일 수 있다(MC-314).
- **기준선 갱신**: 수치를 옮기려고 만든 변경이 병합됐을 때만, 그 커밋에서 `runs=3`으로 돈 결과로 갱신한다.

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

줄에 ` ms `가 없으므로 시나리오의 `perfLogSteps`가 이 줄을 단계로 읽지 않는다.

push 수는 `host.rs`의 메시지 스레드와 `surface.rs`의 push에서 센다: 메시지마다 잠금 한 번과 맵 조회 한 번이고, 처음 본 종류가 아니면
할당이 없다.

## 큰 문자열 빼기 (MC-330)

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
  "그림을 더 이상 찾을 수 없음"을 보인다. 그림 보기도 같은 주소를 쓴다. 예전의 `imageData` RPC와 페이지의 data URL 캐시(64개)는 없앴다.
  페이지 CSP의 `img-src`에 `mightyimage: http://mightyimage.localhost https://mightyimage.localhost`를 더했다.
