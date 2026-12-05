# v0.7.0 루프 완성 점검·일감·위키 기록

> 기준일: 2026-12-04. 관련 계약 문서: [`docs/loops-contract.md`](loops-contract.md), [`docs/automation.md`](automation.md).
> 설계 기준: 마이티 코드에서 개발자가 한눈에 **지금 어떻게 진행 중이며, 왜 이렇게 진행 중인지, 완료되어 어떤 결과를 보여 주는지** 파악하고, 다른 에이전트와 협업하며 메인 프로젝트 릴리즈까지 자연스럽게 이어지도록 루프를 완성한다.

## 1·2·3 축 점검 및 구현 요약

### 1. 사용성 (협업·가시성·메인 프로젝트/릴리즈 연계)
- **다른 에이전트 상태 메시지 전달 (비중단)**:
  - 다른 에이전트가 `ask_bot`으로 실행·일시정지 중인 루프 봇에 메시지를 보내면 `control_send`로 루프를 끊지(`stopReason: person`) 않고, `bot_guard::must_ask`·`may_ask` 권한·예산·일시정지 검사를 거친 뒤 `loops::post_agent_note()`로 전달하고 구조화된 `loopStatus`를 즉시 돌려준다(`native/tauri/src-tauri/src/bot.rs`, `native/tauri/src-tauri/src/loops.rs`).
  - `bot_answer`·`list_bots` 응답에 `loopStatus`를 포함해 다른 에이전트가 루프의 단계·기준 통과 현황·병합 대기 여부·읽지 않은 메모 수를 바로 읽을 수 있다.
  - CLI `mighty loop note <id|@bot> <message> [--from <name>]`, 데스크톱 RPC `loopAddNote`, 웹 `LoopDetail`의 에이전트 상태 메시지 카드에서 비중단으로 메모를 남길 수 있으며, 메모는 다음 수리·개선 턴 프롬프트에 비권위 `<agent-note>` 컨텍스트로 안전하게 주입된다.
- **한눈에 보이는 진행·이유·결과 (데스크톱 & 모바일 동등성)**:
  - `LoopProgressCard`와 모바일 상세 화면에 지금 무엇을 왜 진행 중인지(`whyProgressNow`)와 현재 활성 계획 단계(`in_progress`/`pending`)를 표시하고, 일시정지 상태에서는 원인별 다음 행동 안내 배너(`loop-pause-guide`)를 보여 준다.
  - 데스크톱 최종 리포트(`LoopFinalReport`)에 결과 요약 스트립(기준 통과율·새 테스트·독립 판정·반영된 추가 개선·변경 파일·병합 커밋)과 클릭 가능한 마크다운 파일 링크(`ReferenceContext`)를 추가했고, 모바일에도 MC-231 최종 리포트 카드·`rowChip`(`병합 대기`/`병합됨`)·전환 알림·에이전트 메모 목록을 반영했다.
- **메인 프로젝트·릴리즈 자연 연계**:
  - 루프 종료·일시정지·병합 시 `loop.passed`, `loop.failed`, `loop.stopped`, `loop.paused`, `loop.merged` 이벤트를 자동화 버스에 발행하고, 루프 구동 중 중간 턴의 `bot.run.done`/`bot.run.failed` 조기 연쇄를 차단했다([`docs/automation.md`](automation.md)).
  - 데스크톱 `LoopFinishBar`를 **1 병합 → 2 메인 프로젝트·릴리즈 → 3 루프 완료** 3단계로 정리해 병합 전 점검·PR과 병합 후 메인 프로젝트 **Git · 푸시/릴리즈**, **릴리즈 작업 실행**, **워크맵 보기**로 바로 이어지며, `loopForget` 뒤 원래 메인 워크스페이스로 자연 복귀한다.
  - 한도 전환·일시정지 시 실행 기록·변경 파일·비용이 빠지지 않도록, 한도에 걸린 실행을 그 턴의 `earlierRuns`(멈춘 동안은 `cutOff`)에 남긴다(MC-230).

### 2. 보안
- **검증 가드·독립 판정·호스트 하드닝**:
  - `.cargo/config.toml`/`.cargo/config`를 가드 잠금 대상에 추가해 Cargo 테스트 러너 우회를 차단.
  - `valid_loop_id()`로 `guard_path()` 경로 탐색 차단; `scan_local_file()`에서 심볼릭 링크·루트 탈출 거부 및 대용량 파일 스트리밍 SHA-256 해싱.
  - `strip_steering()`이 모든 심볼릭 링크와 추가 에이전트 지침 파일(`.windsurfrules`, `.clinerules`, `GEMINI.md`, `.gemini/`, `.aider.conf.yml` 등)까지 제거.
  - `judge_prompt_with_secrets()`, `summarize()`, `post_agent_note()`(`loop_worktree_secrets` + `sanitize_agent_note_with_secrets`)에서 `worktree.env` 커스텀 비밀값을 이중 마스킹.
  - `tests_ran()`에 포화 산술(`saturating_add`/`sub`) 적용, `ask_bot` 루프 메모 라우팅 전 `bot_guard::must_ask`·`may_ask` 강제, 완료된 루프에는 `post_agent_note` 거부.
  - `<agent-note>` 내부 닫는 태그 무력화 및 제어·Bidi 문자 제거(`sanitize_note_text`).
- **웹·모바일 보안**:
  - `escapeClosableHtmlBlocks()`의 CommonMark 0~3칸 들여쓰기·물결 펜스(`~~~`)·백틱 info-string 코드 펜스 탈출 차단.
  - 표시 텍스트 Bidi 제어문자 제거(`sanitizeDisplayText`), `WorktreeBar`·`ReportBox` 외부 링크 `safeExternalHttpUrl` 검증.

### 3. 성능 (반복 1~3 누적 보완 포함)
- **Rust 호스트·저장소**:
  - **반복 1**: `loops.json` 디스크 쓰기 락 분리, 퇴출 루프의 `loop_rounds` 파일 정리, `run_shown()` 4 KiB tail 복사, `loopDraft`·`sweep_judge_copies()` `spawn_blocking` 오프로드, `phone_loops::act()` 전체 복제 제거.
  - **반복 2**: `.rs` 파일에 언어별 skip 집계(`count_skips_for`)를 도입해 Rust `Iterator::skip` 호출이 JS/Python `.skip(` 마커로 오탐되지 않도록 교정.
  - **반복 3 (독립 판정 지적 수정)**: `StoreCell`(모노토닉 리비전 `rev` + `write` 락 획득 후 `state`에서 최신 스냅샷 재직렬화 + 이미 반영된 리비전 쓰기 병합)로 교체해, `fsync` 중 상태 조회 블로킹은 계속 피하면서도 동시 저장 시 오래된 스냅샷이 최신 `loops.json`을 덮어쓰는 순서 역전 결함을 원천 차단하고 회귀 테스트 2건을 추가.
  - **반복 4 (독립 판정 지적 수정)**: `bot.rs`의 `ASK_BOT` 분기에서 `if let` 조건의 `host.view()` 임시 뮤텍스 가드가 `may_ask`/`post_agent_note` 호출까지 살아 있어 발생하던 비재진입 뮤텍스 교착을 `bot_pane_id()` + `route_ask_to_active_loop()`로 제거하고 `status_for_agent()`의 `host.view()` 범위를 축소했으며, `post_agent_note()`에도 `worktree.env` 비밀값 이중 마스킹을 적용하고 비재진입 뮤텍스 교착·비밀값 마스킹 회귀 테스트 2건을 추가.
  - **반복 5 (독립 판정 지적 수정)**: 병합 뒤 메인 프로젝트·릴리즈 연계 버튼 두 곳의 결함을 수정 — (1) **릴리즈 작업 실행**이 `paneId: null`을 보낼 때 `Shell.tsx`(`onOpenTasks`, `LazyTaskRunnerPanel`)와 `repo_tasks.rs`(`PaneTarget::WorkspaceRoot`)가 활성 루프 봇 창으로 덮어쓰지 않고 메인 프로젝트 폴더를 대상으로 열도록 교정, (2) **워크맵 보기**(`LoopDetail.tsx`·`Sidebar.tsx`)가 `closeLoopDetail()`을 먼저 호출해 루프 상세에 가려지지 않고 워크맵이 즉시 드러나도록 수정하고 웹·Rust 동작 회귀 테스트를 추가.
  - **반복 6 (독립 판정 지적 수정)**: `LoopDetail.tsx`의 `onOpenWorkMap`이 바인딩 없는 `bridge.call`을 넘겨 실제 `Bridge` 인스턴스에서 `this.nextId` `TypeError`가 나던 결함을 `openMainProjectWorkMap(workspaceId, bridge)`로 수정하고, 실제 `new Bridge(port)` 인스턴스로 `selectWorkspace`·`openWorkMap` 호출과 순서가 동작함을 검증하는 회귀 테스트를 추가.
  - **반복 7 (독립 판정 지적 수정)**: 병합 성공 후 봇 창과 워크트리가 자동 정리된 뒤에도 최종 리포트와 릴리즈 핸드오프가 정확히 동작하도록 두 결함을 수정 — (1) `LoopRecord.merged_base_branch`(`mergedBaseBranch`)를 병합 시점에 기록·영속화(undo 시 초기화)하고 `LoopDetail`·`LoopFinishBar`·`LoopFinalReport`·마크다운 내보내기·모바일·`loop.merged` 이벤트가 실제 병합 대상 브랜치(`develop`/`master` 등)를 표시하며 미기록 구 레코드에서도 `main`으로 거짓 표기하지 않도록 `loop.ui.finish.mergedNextGeneric` 폴백 추가, (2) `openLoopReference`가 `workspaceId`를 함께 넘기고 `files::reference_root_in_snapshot`·`editor::resolve_reference_target`가 삭제된 봇 창 뒤 메인 프로젝트 폴더 폴백 및 삭제된 워크트리 절대/`file://` 경로 재매핑(경로 이탈 차단 유지)을 지원하도록 구현하고 Rust·웹·모바일 회귀 테스트를 추가.
  - **반복 8 (독립 판정 지적 수정)**: `docs/automation.md`의 `loop.merged` `.mighty.yaml` 트리거 예시와 구독 설명이 파서 규칙과 어긋나던 결함(`on: { event: ... }` 및 매핑 `where:`)을 실제 파서 규격(`triggers.<이름>` 바로 아래 `event: loop.merged`, 목록형 `where:`)으로 교정하고, 문서의 실제 YAML 블록을 그대로 추출해 `mighty_yaml::load_from_folder` 파싱·`build_loop_event_payload`·`chain::app_event`·`where` 조건 필터링·`prompt_with_event` 치환까지 끝까지 검증하는 회귀 테스트를 추가.
- **웹·모바일 UI**:
  - `useLoopLine(paneId)` 단일 창 구독, `Shell` 선택 루프 범위 구독, `LoopDetail` 단일 `shallowEqual` 셀렉터 + `now={turn.running ? now : 0}`, `LoopFinalReport`·`LoopRoundCard`·`LoopProgressCard`·모바일 `LoopRow`·`LoopRoundCard` `React.memo`.
  - `useLoopRounds` in-flight/visibility/digest 중복 억제, 모바일 `turns.indexOf` O(T²) → `turnIndexByKey` Map, 완료 루프 `<LoopsPoller>` 미마운트 및 `AppState !== 'active'` 시 4초 폴링 중단.

## 정식 전환 (2026-12-05, MC-244·MC-159)

0.7.0에서 루프는 베타를 뗀 정식 기능으로 나간다. 사용자가 2026-12-05에 "정식, 스위치는 유지"로 정했다.

- 스위치는 설정 › 실험실에서 설정 › 일반 › 에이전트 창으로 옮겼다(`settings/general.rs`). 저장 위치(`<data>/loops.json`)와 기본값(꺼짐)은 그대로라 켜 둔 사람은 켜진 채로 업데이트된다.
- 베타 표시를 없앴다: 사이드바 루프 탭, '될 때까지 반복' 시트 제목, 휴대폰 루프 상세와 봇 탭의 루프 보기, 스위치 이름과 꺼짐 안내(`loop.host.settings.toggle`, `loop.host.error.off`, 4개 언어). 봇은 그대로 베타이고 실험실에 남는다.
- 도움말에 루프 쪽(`docs/help/content/<lang>/loops.md`, 4개 언어)을 추가했고, 설정 쪽과 README의 기능 목록에서 연결한다.
- 사용 한도에 걸렸을 때 다른 에이전트로 이어가기(MC-227)는 실험실 스위치에 묶인 실험 기능으로 남는다.

## 일감 기록 (MightyWork MC)

MightyWork `MC` 프로젝트(`v0.7.0`)에서 2026-12-04 기준 직접 조회·갱신한 일감 기록이다.

| 일감 | 제목 | MightyWork id | 우선순위 | 단계 | 구분 / 상태 |
|---|---|---|---|---|---|
| MC-218 | 루프 (베타): 판정이 '판정 불가'일 때 통과로 치지 않기 (SSH 판정 사본 32 MB 상한 포함) | — | medium | qa | 기존 v0.7.0 선행 일감 |
| MC-227 | 한도 이어가기 4: 루프 (베타) 시작할 때와 도는 중에 켜고 끄기 | — | medium | qa | 기존 v0.7.0 선행 일감 |
| MC-230 | 루프 (베타): 한도에 걸린 실행이 루프 기록에서 빠짐 | `1ec70327223540d18f88e4359005e708` | low | done | `earlierRuns`·`cutOff`로 실행·비용 정합성 반영 및 회귀 테스트 추가 |
| MC-231 | 루프 (베타): 끝난 루프의 최종 리포트를 크게, 확인 → 병합 → 루프 완료 순서로 | `39f6e3584f79412a9174b6c19181932a` | high | qa | 데스크톱 결과 요약·링크 보강 및 모바일 MC-231 동등성 반영 (덧글 기록) |
| MC-232 | 루프 (베타): 다른 에이전트 상태 메시지 전달(ask_bot·mighty loop note)과 실시간 진행·이유·결과 표시 | `e1705637d3934726abf628082a6ced7c` | high | review | **이번 구현 완료** (체크리스트 5/5 완료, 검증 덧글 기록) |
| MC-233 | 루프 (베타): 통과·병합 이후 메인 프로젝트·릴리즈 자연 연계 (loop.* 이벤트 및 마무리 핸드오프) | `d7b5b01c925f4a3db3b0824940b7cff1` | high | review | **이번 구현 완료** (체크리스트 4/4 완료, `docs/automation.md` 반영) |
| MC-234 | 루프 (베타): v0.7.0 완성 보안·성능 점검 및 하드닝 | `60a5c40bfba04916a07d6f8fb9c6f5d2` | high | review | **이번 구현 완료** (반복 1~3 보안·성능·가드·`StoreCell` 순서 보장 완료) |
| MC-235 | 루프 (베타): 모바일에서도 진행 중 루프에 상태 메시지 전송 및 병합·릴리즈 확인 연계 | `1d908f5a3e0c457ca8713229c1101792` | medium | todo | **후속 개선 (1. 사용성)** — 1차 점검에서 등록 |
| MC-236 | 루프 (베타): 릴리즈 자동화 프리셋 트리거 (loop.merged → 릴리즈 체크 봇 연결) | `815da5afaf6f4eff8f69e8239f78747d` | medium | todo | **후속 개선 (1. 사용성·릴리즈 연계)** — 1차 점검에서 등록 |
| MC-238 | 루프 (베타): 에이전트 상태 메모(agentNotes) worktree.env 비밀값 이중 마스킹·발신자 속도 제한·감사 로그 | `d198d745187440468093660302081bba` | medium | todo | **후속 개선 (2. 보안)** — 2차 점검에서 등록 |
| MC-239 | 루프 (베타): loops 증분 푸시 및 loop_rounds 메모리 캐시·체크 결과 일괄 기록 | `efc8c7d178f645ba90aed2dc0ca489fd` | medium | todo | **후속 개선 (3. 성능)** — 2차 점검에서 등록 |

## 위키 기록 (MightyWork MC)

| 페이지 | 위키 id | 상위 페이지 id | 상태 | 갱신 내용 (2026-12-04) |
|---|---|---|---|---|
| 루프 설계: 검증의 확실성과 다각도 개선 | `9c6576c516e147859ee09625186deda4` | `e19fcaee975c44dba757879882adf089` | draft | v0.7.0 완성 점검: 1·2·3 축 하드닝(`.cargo/config`·`count_skips_for`·`StoreCell` 쓰기 순서 보장·`loop.*` 릴리즈 연계)과 후속 개선 일감(`MC-235`, `MC-236`, `MC-238`, `MC-239`) 반영 |
| 루프 봇: 워크스페이스에서 시작하고 봇이 자기 워크트리에서 작업 | `e252288bd3e34dcbbbf72d280570ab3a` | — | published | 다른 에이전트 비중단 상태 메시지(`ask_bot`·`mighty loop note`·`loopStatus`), 진행 이유·일시정지 안내·최종 리포트 가시성, 병합 후 메인 프로젝트·릴리즈 핸드오프 반영 |
| 다음 계획: 루프 → 파이프라인 → 눈과 손 → 일반 작업 (2026-11) | `e19fcaee975c44dba757879882adf089` | — | review | 상위 로드맵 참조 페이지 |

## 완료 후 지속 개선 목록 (1·2·3 점검 결과)

매 완료 시점마다 사용성(1)·보안(2)·성능(3)을 재점검해 도출한 다음 단계 백로그다.

1. **사용성 (`MC-235`, `MC-236`)**
   - 모바일 앱에서 `/m1/loops/:id/note` 암호화 경로로 진행 중 루프에 상태 메시지를 직접 보내고, 병합 후 릴리즈 준비 체크 요약을 바로 확인.
   - 봇 트리거 UI에 `loop.passed` / `loop.merged` 프리셋과 메인 프로젝트 체인지로그·릴리즈 체크리스트 점검 템플릿 제공.
2. **보안 (`MC-238`)**
   - (`post_agent_note()`의 `worktree.env` 비밀값 이중 마스킹은 반복 4에서 선반영 완료) 동일 발신자(`fromPaneId`/`from`)의 단시간 반복 `loopAddNote` 호출에 속도 제한을 걸어 FIFO 20개 상한에서 중요 메모가 밀려나는 것을 방지하고 감사 로그 기록.
3. **성능 (`MC-239`)**
   - `loops::push()`가 3초 진행 틱마다 최대 50개 `LoopRecord` 전체를 보내는 대신 변경 루프 델타/리비전 기반으로 푸시.
   - `loop_rounds::keep()`의 체크별 전체 파일 동기 읽기/쓰기를 루프별 메모리 캐시와 일괄 플러시로 전환.
