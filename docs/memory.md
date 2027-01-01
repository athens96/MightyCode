# 메모리 구조: 창이 많아도, 대화가 길어도

Mighty Code는 에이전트 창을 많이 띄우고 오래 쓰는 도구다. 그래서 메모리가 **창 수 × 대화 길이**만큼 늘어나지 않게 만들었다. 이 문서는
그 구조 전체를 한곳에 모은다. 세부 규칙은 각 절에 적은 문서와 코드에 있다.

- 관련 일감: MC-12(상태 저장·보존), MC-298(성능 A안), MC-303(화면 가상화·캐시), MC-328(숨은 창), MC-329(페이지 대화 기록 창),
  MC-330(큰 문자열 빼기), MC-331(이 문서)
- 자세한 문서: [메모리 정책 및 상태 저장](memory-policy.md), [성능](performance.md), [Tauri 구조](tauri-architecture.md)

## 한 줄로

**원본은 한 곳(호스트와 디스크)에만 두고, 위로 갈수록 필요한 만큼만 잘라서 들고 있는다.** 화면 프로세스(WebView 페이지)는 창마다 정해진
수의 블록만 들고 있고, 더 필요하면 그때 호스트에 달라고 한다.

## 왜 이렇게 했나

웹 기술로 만든 채팅 화면은 보통 대화 전체를 화면 프로세스의 JS 메모리에 들고 있다. 그러면 대화가 길어지고 창이 늘수록 화면 프로세스가
계속 커진다. 예를 들어 VS Code의 Copilot Chat에는 긴 세션에서 렌더러가 1.5–2 GB까지 커진다는 보고가 열려 있다
([microsoft/vscode#297349](https://github.com/microsoft/vscode/issues/297349)). Mighty Code는 한 사람이 에이전트 창 수십 개를 띄우는 것을
전제로 하므로, 처음부터 각 층에 상한을 두었다.

## 네 층

```
 디스크  ─ sessions/<stem>.json (창 본문의 정본) · image-cache/ · 저널(.jsonl)
   ▲ 내리기(유휴 5분 / 비활성 뜨거운 창 8개 초과)   ▼ 다시 불러오기(창을 열 때)
 호스트  ─ 뜨거운 창: 기록 최대 400블록 · 차가운 창: 요약(마지막 8블록)
   ▼ 페이지로 보낼 때만 자름 (delta.rs Bridge)
 페이지  ─ 창별 기록 창: 보이는 창 120블록 · 화면 밖 창 24블록/256 KiB
           도구 출력은 2줄 미리보기 · 썸네일은 주소만 · 캐시마다 상한
   ▼ 보이는 행만 DOM으로
 화면    ─ 가상 목록(보이는 블록 + 위아래 여유분만 그림)
```

| 층 | 무엇을 들고 있나 | 상한 | 코드 |
|---|---|---|---|
| 디스크 | 창 본문의 정본, 그림, 실행 중 저널 | 파일당 8 MiB, 그림 캐시 200 MiB 등 | `mighty-core/src/retention.rs`, [memory-policy.md](memory-policy.md) §4 |
| 호스트 · 뜨거운 창 | 기록 전부(텍스트 128 KiB/32 KiB, 도구 출력 8 KiB로 자른 것) | 창마다 400블록 | `mighty-run/src/apply.rs` `MAXIMUM_ENTRIES` |
| 호스트 · 차가운 창 | 요약과 마지막 8블록(출력·그림 없음) | 비활성 뜨거운 창 8개, 유휴 300초 | `mighty-core/src/model.rs` `DIGEST_TAIL`, `retention.rs` |
| 페이지 · 기록 창 | 창마다 마지막 블록 몇 개와 `logsBefore` | 보이는 창 120, 화면 밖 24·256 KiB, 한 번에 100씩 늘림 | `src-tauri/src/delta.rs` `VISIBLE_WINDOW` 등 |
| 페이지 · 큰 문자열 | 도구 출력 미리보기(2줄·240자), 그림 주소 | 펼친 출력 2 MiB LRU | `mighty-core` `output_preview`, `conversation/activityOutput.ts` |
| 페이지 · 캐시 | Markdown 파싱, 코드 색칠 | 512개·4 MB, 200개·2 MB | `conversation/markdown.ts`, `conversation/codeHighlight.ts` |
| 화면 | 보이는 블록의 DOM | 화면 높이 + 위아래 800 px | `conversation/virtual.ts` |

## 호스트: 뜨거운 창과 차가운 창 (MC-12)

- 지금 워크스페이스의 창, 실행 중인 창, 권한을 기다리는 창, 대기열이 남은 창은 늘 뜨겁게 둔다.
- 나머지는 5분 동안 쓰지 않거나 비활성 뜨거운 창이 8개를 넘으면, 정본을 디스크에 쓰고 요약만 남긴다(`body_on_disk`). 다시 열면
  디스크에서 그대로 불러온다.
- 호스트가 메모리에 두는 기록은 창마다 400블록까지다. 쓰기가 가능한 로컬 에이전트 창은 밀려난 블록을 프로필의 `older-log.sqlite`에 보관한다(MC-346).
- 자세한 규칙(고정 조건, 저널, 보존 기한)은 [memory-policy.md](memory-policy.md)에 있다.

## 페이지: 창별 기록 창 (MC-329)

페이지는 창마다 기록의 **마지막 몇 블록(창)**만 받는다. 새 동기화 방식을 만들지 않고, 호스트가 페이지로 보낼 때만 자른다. 그래서
기존의 변경분(delta) 보내기와 다시 맞추기(resync)가 그대로 창을 다룬다.

- **크기**: 화면에 보이는 창은 120블록, 불러왔지만 화면 밖인 창은 24블록이면서 글자 256 KiB 이하(마지막 블록은 늘 넣음).
- **`logsBefore`**: 창보다 오래된, 호스트에 남은 블록 수. 페이지는 이 값으로 맨 위에 "이전 블록 N개"를 보인다.
- **위로 스크롤**: 맨 위에서 화면 하나 안쪽에 오면 `extendLogWindow {paneId, count?}`를 부른다(기본 100, 최대 1000, 한 번에 하나).
  답은 null이고, 블록은 다음 delta의 `prepended`로 온다.
- **제자리 유지**: 블록이 앞에 붙거나 앞에서 빠져도 읽던 블록은 화면의 같은 자리에 있다(`virtual.ts` `AnchorKeeper`). 읽던 블록이
  실제로 움직인 그림에서만 스크롤 위치를 쓰므로 트랙패드 관성 스크롤을 끊지 않고, 뒤 블록만 자라는 delta는 스크롤을 되돌리지 않는다(MC-333). 바닥 따라가기는 그대로다.
- **줄이기**: 늘린 창은 그 창이 화면에서 사라지면 기본 크기로 돌아간다. 화면 밖 창은 늘어나지 않는다.
- **전체가 필요한 일은 호스트가**: 창 메뉴의 "실행 기록 복사"는 호스트가 전체 기록으로 글을 만들어 클립보드에 넣는다(`paneLogText`).

### 흐름

| 일 | 페이지가 받는 것 |
|---|---|
| 에이전트가 새 블록을 냄(창이 꽉 참) | 앞에서 1개 빠지고(`drop`) 뒤에 1개 붙음, `logsBefore` +1 |
| 위로 스크롤 | `extendLogWindow` → 다음 delta에 `prepended` 100개, `logsBefore` −100 |
| 창이 화면 밖으로 | 창이 24블록으로 줄어듦(앞에서 `drop`) |
| 창이 다시 화면에 | 120블록으로 커짐(`prepended`) |
| 창 닫기 | `removed`. 페이지의 창별 상태를 모두 지움(`store.ts` `forgetPanes`) |
| 처음 연결·다시 맞추기 | 모든 창이 창 크기만큼만 든 스냅숏 |

## 페이지: 큰 문자열 빼기 (MC-330)

- **도구 출력**: 페이지로 가는 스냅숏, delta와 Mighty 이전 실행을 `JsonOut::page()`로 쓴다. 출력이 길면 앞 2줄(최대 240자)과 `outputBytes`, `outputCut`만
  보낸다. 블록을 펼치면 `activityOutput {paneId, entryId}`로 전체를 받아 2 MiB LRU에 둔다. 실패한 도구 호출의 출력은 줄이지 않는다
  (페이지가 그 안에서 승인 거부를 찾는다).
- **그림**: data URL 문자열 대신 호스트의 커스텀 스킴 `mightyimage`가 바이트를 바로 내보낸다. 페이지는 주소(`<imageBase>/<paneId>/<hash>`)만
  든다. 처리기는 앱 창의 요청만 받고, 그 창의 기록이 그 해시로 가리키는 그림만 읽는다. data URL은 원본보다 약 2.7배 큰 JS 문자열이어서,
  예전 썸네일 캐시(24 MiB)가 통째로 없어졌다.

## 숨은 창: 그리지 않고, 덜 깬다 (MC-328)

메모리와 함께 CPU도 창이 보이지 않으면 줄인다. 앱 창이 가려지거나 디스플레이가 잠들면 호스트 시계는 1초에 한 번만 깨고, 터미널 시계는
256 ms로 늦춘다. 펫은 보이지 않으면 그리지 않고, 같은 그림은 다시 그리지 않는다(최근 8장, 12 MiB). 수치는 [performance.md](performance.md)
"호스트 유휴 CPU와 시계"에 있다.

## 다른 받는 쪽

페이지의 창은 페이지에만 적용된다. 아래는 호스트 상태에서 따로 만든다.

| 받는 쪽 | 받는 것 |
|---|---|
| 휴대폰 | 창마다 최근 80블록, 위로 넘기면 50개씩(`entries?before=`) |
| 원격 미러 | 창마다 최근 80블록과 `has_older` |
| CLI `read`, 대화 검색 | 호스트의 전체 기록, 에이전트의 세션 파일 |

## 코드를 고칠 때 지킬 것

1. **페이지는 `logs`가 전체라고 가정하지 않는다.** 기록이 있는지는 `hasLog()`(`logs.length > 0 || logsBefore > 0`)로 본다.
2. **전체 기록이 필요한 기능은 호스트에서 만든다.** 페이지에서 `logs` 전체를 훑어 결과를 내는 코드를 새로 만들지 않는다(예:
   `paneLogText`처럼 호스트 메서드로).
3. **페이지로 보내는 JSON은 `JsonOut::page()`로 쓴다.** 휴대폰·미러·CLI·저장은 `JsonOut::new()`로 전체를 쓴다.
4. **앞에 붙은 블록은 새 블록이 아니다.** `prepended`나 순서상 앞에 온 블록을 새 요청·새 출력으로 다루지 않는다(`store.ts` `queuedStarts`).
5. **창 밖으로 나간 블록은 "없음"이 아니라 "창보다 오래됨"이다**(`pending/requests.ts` `userEntriesSince`).
6. **스크롤 위치는 읽던 블록이 움직인 그림에서만 쓴다**(`AnchorKeeper`). 새 offsets 표만으로는 쓰지 않는다(MC-333).
7. **창 크기·캐시 상한은 상수 한곳에서 바꾼다**(`delta.rs`, `markdown.ts`, `codeHighlight.ts`, `activityOutput.ts`).

## 테스트

- 호스트(`src-tauri/src/delta.rs`): `a_snapshot_carries_only_the_windows`, `a_hidden_window_keeps_to_its_bytes`,
  `windows_grow_and_shrink_through_the_deltas`, `a_full_window_slides_as_entries_come`, `only_a_pane_on_screen_is_extended`,
  `random_window_changes_reach_every_windowed_snapshot`(창이 화면을 오가고 늘고 밀리는 무작위 순서에서 페이지와 호스트의 창이 같은지),
  `tool_outputs_reach_the_page_as_previews`, `diff_fast_paths_match_all_list_transitions`의 앞에 붙이기 경우.
- mighty-core: `the_page_gets_a_tool_output_preview_and_its_size`, `a_projected_pane_is_the_pane_with_its_log_cut`.
- `page_logs.rs`: 출력 찾기, 그림 주소 검사(경로 넘기기, 잘못된 해시·길이), 그림 찾기. `log_window.rs`: `the_log_text_names_each_role`.
- 페이지: `store/delta.test.ts`(prepended), `store/store.test.ts`(옛 블록은 새 요청이 아님), `pending/requests.test.ts`(창 밖 요청),
  `conversation/virtual.test.ts`(제자리 유지, 스크롤 중에는 쓰지 않음), `conversation/olderRow.test.ts`, `conversation/activityOutput.test.ts`.

## 이전 기록과 대화 요약

### 열린 창의 이전 기록 (MC-346)

- 일반 대화에서 맨 위까지 이동하고 **이전 기록 불러오기**를 누르면 `olderLogPage`가 현재 첫 블록에 이어지는 기록을 한 번에 최대 64개 가져온다. 화면에서 창을 숨기면 읽은 과거 블록을 놓는다.
- 디스크 기록은 프로필 전체에서 원문 기준 64 MiB 또는 10,000블록까지다. 1 MiB를 넘는 개별 블록과 쓰기 대기열이 가득 찼을 때 도착한 블록은 건너뛴다. 기록이 끊기면 그 지점에서 조회를 멈춘다. 창을 닫으면 해당 기록을 정리한다. 업데이트 전에 버린 블록은 복구되지 않는다.
- 다이어그램은 최근 32개 실행을 먼저 표시한다. 진행 중인 실행과 연결된 알림은 함께 유지한다. 더 보기를 누르면 보관된 실행을 32개씩 추가한 뒤 기존 CLI 기록을 조회한다. 긴 도구 출력은 미리보기로 보내고 펼치면 `activityOutput`이 원문을 찾는다.

### 닫은 창의 대화 요약 (MC-344)

- 봇 메모리의 **USER.md (모든 봇)** 탭에서 **대화 요약**을 켠 경우에만 저장한다. 기본값은 꺼짐이다. 일반 에이전트 창을 닫거나 새 대화를 시작할 때 마지막 요청, 응답과 변경 파일 경로 일부에서 비밀값을 가려 별도 로컬 검색 색인에 기록한다. 도구 출력과 이미지는 수집하지 않는다.
- 보관 한도는 30일과 색인 본문 합계 8 MiB다. SQLite 인덱스와 여유 페이지는 별도다. 끄면 저장과 검색을 중지하며, 기존 요약은 보관 정책에 따라 정리한다.
- 검색 탭에서는 프로젝트 전체를 검색할 수 있다. `search_bot_memory`는 호출한 에이전트의 워크스페이스에 속한 요약만 반환한다. 특정 봇으로 필터링하면 일반 대화 요약은 제외한다. 공유 메모리로 옮길 때는 검색 발췌문을 초안으로 열고 사람이 검토해 저장한다.

## 공유 메모리의 첫 항목 (MC-630)

공유 메모리(`<data_dir>/shared-memory.json`, MC-13)는 처음 설치한 사람에게 사용자 공통 항목 `multi-agent` 하나를 담아 시작한다. 일을 하위 창에
맡기고 검사해 병합하라는 안내이고, 사람이 고치거나 지우는 보통 항목이다. 문구는 `sharedMemory.default.multiAgent`다.

- **넣는 때**: main.rs가 상태를 읽은 직후 한 번(`shared_memory::seed_first_install`). 창이 있는 실행과 `--server`가 같은 길을 지난다.
  `--daemon`은 상태를 읽지 않아 지나지 않는다.
- **첫 설치의 조건**: 상태를 오류 없이 읽었고, `workspace-state.json`과 그 `.bak`, 이름 바꾸기 전 데이터, `shared-memory.json`과 그 `.bak`이
  모두 없다. 읽을 수 없거나 손상된 파일은 있는 것으로 본다. 쓰지 않는 실행(`--read-only` 등)과 스모크(도움말 촬영과 perf 포함)는 넣지 않는다.
- **다시 넣지 않는다**: 넣으면 바로 저장하므로 다음 실행부터 파일이 있다. 저장이 실패하면 로그에 남기고 계속 뜬다.
- **동기화**: 이 항목은 어느 컴퓨터에서나 같은 id(`default-multi-agent`)와 고정된 시각을 가진다. 고치기·충돌 해결은 모두 그때의
  시각을 쓰므로, 고정된 시각이 남아 있으면 아무도 손대지 않은 것이다(`is_untouched_default`). 손대지 않은 항목은 다른 컴퓨터로 보내지
  않고 `remote-cache/`에도 넣지 않으며, 다른 컴퓨터가 같은 id나 키의 항목(지운 것도)을 보내면 시각과 관계없이 충돌 없이 자리를 내준다.
  손대지 않은 채 지우면 삭제 기록 없이 이 컴퓨터의 책에서만 빠진다(MC-633). 기록을 남기면 사람이 다른 컴퓨터에 쓴 `multi-agent`까지
  지워지기 때문이다. 한 번 고치면 지우기까지 보통 항목과 같다.

## 긴 대화 8개 창의 초기 표시 비용 (MC-346)

2026-12-12에 Apple Silicon 맥에서 0.7.11(`9bd9563f`)과 MC-346 적용 후(`b4273007`)의 초기 스냅샷을 비교했다.
창마다 로그 400개, 완료된 실행 200개를 넣고 실행마다 16 KiB의 도구 출력을 붙였다. 같은 조건으로 세 번씩 측정한 중앙값이다.

| 항목 | 적용 전 | 적용 후 |
| --- | ---: | ---: |
| Rust 테스트 프로세스 RSS | 101,760 KiB | 92,384 KiB |
| 8개 창의 스냅샷 JSON | 585,704 B | 151,960 B |
| WebKit JS 힙 | 8,696,275 B | 5,877,757 B |
| 문서의 DOM 요소 | 2,209 | 361 |
| 표시한 창의 실행 그룹 | 200 | 32 |

호스트 측정은 `native/tauri`에서 `MC_GRAPH_SAMPLE=/tmp/graph.json cargo test -p mightycode graph_memory_fixture -- --ignored --nocapture`로 재현한다.
비교할 이전 버전에도 같은 테스트를 넣는다. 원본 상태와 전송 문자열을 유지한 채 스냅샷 직후 `ps`로 RSS를 읽었다.

화면 측정에는 Playwright WebKit 27.2를 사용했다. 매번 새 페이지의 Store에 JSON을 보내고 첫 창의 실행별로
접힌 그룹 하나씩을 만들어 같은 React Timeline에 표시했다. 500 ms 뒤 가비지 컬렉션을 실행하고 WebKit 힙 스냅샷의
객체 크기 합계와 문서의 전체 요소 수를 셌다. 다른 패널, 이미지, 실제 에이전트 실행은 제외했다.
장시간 누적된 기록을 모사한 초기 표시 실험이므로 전체 앱의 장시간 상주 메모리나 누수 여부는 알 수 없다.

## 한계와 다음 일

- 원격 미러 창은 호스트가 받은 80블록 안에서만 위로 불러온다.
- 실제 앱에서 이미지를 포함해 장시간 창을 전환할 때의 메모리 추이는 별도로 확인해야 한다.
