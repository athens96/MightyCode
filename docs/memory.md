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
- 기록은 창마다 400블록까지다. 더 오래된 블록은 버린다.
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

- **도구 출력**: 페이지로 가는 스냅숏과 delta만 `JsonOut::page()`로 쓴다. 출력이 길면 앞 2줄(최대 240자)과 `outputBytes`, `outputCut`만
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

## 한계와 다음 일

- 호스트의 400블록 상한은 그대로다. 위로 불러오기는 400블록에서 멈춘다. 페이지와 상관없이 늘릴 수 있다(디스크 정본에서 쪽 단위로
  읽기).
- 다이어그램의 실행 기록(`graphRuns`)은 창으로 자르지 않는다. Mighty 보기 투영(`mighty.rs`)은 아직 도구 출력을 전부 보낸다.
- 원격 미러 창은 호스트가 받은 80블록 안에서만 위로 불러온다.
- 큰 상태에서의 메모리 전후 측정은 아직 하지 않았다(MC-329). 잴 때는 Web Inspector의 메모리 타임라인으로 JS 힙·그림·DOM을 나눠 본다.
