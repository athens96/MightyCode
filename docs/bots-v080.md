# v0.8 봇 일감 (MC-438 묶음, MC-439~448) 구현 위치와 검증

> 기준일: 2026-12-17. 기준 커밋 `5869b5db5` 이후 이 브랜치의 커밋 `b6036a46a`, `6e615b270`, `018ec63e7`, `566f8ce2e`, `dcb777b19`와 판정 8회차(`a8567d9b8`)·9회차(`870b87584`)·10회차(`89146f61d`)·11회차(`c45f1e12c`)·12회차(`9ab3f8f60`)·13회차(`61cf0f072`)·14회차(`e266cea81`)·15회차(`253c0e1e6`)·16회차(`780de4611`)·17회차(`0ba1c6ed5`)·18회차(`bb0a2a164`)·19회차(`cb0cfe73e`)·20회차(`048621ea1`)·21회차(`209382bc1`) 수정. 22회차는 21회차와 같은 지적이라 고칠 것이 없었다. 23회차(`727d325b9`)·24회차(이번 커밋) 수정.
> 각 일감의 체크리스트 항목마다 그 일을 하는 코드와 그것을 확인하는 테스트를 적었다. 경로는 저장소 루트 기준이다.
> Rust 테스트는 `cd native/tauri && cargo nextest run --workspace`, 웹은 `cd native/windows/web && npx vitest run`, 휴대폰은 `cd mobile && npm test`로 돈다.

줄여 쓴 경로:

| 약칭 | 경로 |
|---|---|
| `host/` | `native/tauri/src-tauri/src/` |
| `core/` | `native/tauri/crates/mighty-core/src/` |
| `web/` | `native/windows/web/src/` |
| `mobile/` | `mobile/` |

## 판정 24회차(루프 반복 21)가 찾은 결함과 수정 (이번 커밋)

판정은 MC-439·440·441·442·443·444·445·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 23회차 수정이 너무 넓었다. 500줄 게시판에서 고정 공지 아래에 새 글이 올라와 501줄이 되면, 가운데를 건너뛰는 확인이 되어 위·아래 끝에 있는 줄만 새 글로 보았다. 그래서 공지 아래 새 글을 놓쳤고, 그 지문은 기억돼 이후에도 알리지 않았다 | 가운데를 건너뛴 것이 문제가 되는 때는 바로 전 확인이 건너뛴 때뿐이다. 그때만, 처음 보는 줄이 전 확인이 앞 절반에서 읽은 줄보다 위에 있거나 뒤 절반에서 읽은 줄보다 아래에 있으면 새 글로 본다. 그 사이(전에 건너뛴 가운데가 돌아온 자리)의 줄만 빼고, 전 확인이 페이지를 다 읽었으면 처음 보는 줄은 모두 새 글이다(`web_watch::fresh_lines`) | `web_watch::long_page_tests::a_post_below_pinned_notices_that_makes_the_board_long_is_new`, 23회차 테스트 유지 |

## 판정 23회차(루프 반복 20)가 찾은 결함과 수정 (커밋 `727d325b9`)

판정은 MC-439·440·441·442·443·444·445·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 개선 2의 긴 페이지 읽기(앞 250줄·끝 250줄)는 가운데 줄을 기억하지 않았다. 501줄 페이지에서 첫 줄이 지워지면 페이지 전체를 읽게 되어, 처음부터 있던 가운데 줄(키워드가 든 옛 글)이 새 글로 잡혀 알림이 갈 수 있었다. 끝 줄이 지워져 가운데 줄이 읽는 범위로 들어올 때도 같았다 | 가운데를 건너뛴 확인은 그 사실을 기억한다(첫 지문 앞의 표시, 형식은 그대로). 그 확인과 바로 다음 확인에서는, 처음 보는 줄이라도 이미 본 줄들보다 위에 있거나 모두보다 아래에 있을 때만 새 글로 본다. 짧은 페이지는 그대로라 고정 공지 아래에 끼어든 글도 새 글이다(`web_watch::fresh_lines`) | `web_watch::long_page_tests::an_old_line_from_the_middle_of_a_long_page_is_never_new`, `a_post_added_below_pinned_notices_is_new` |

## 개선 4(사용성 관점)

| 일감 | 문제 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 개선 1 뒤로, 봇이 고른 주소의 확인 카드는 이대로 시작을 눌러도 "주소를 아직 확인하고 있어요"라는 거절만 나왔고, 확인이 끝나면 다시 눌러야 했다. 누르기 전에는 시작이 주소를 먼저 연다는 말도 없었다 | 카드가 누르기 전에 "이대로 시작을 누르면 이 주소를 먼저 열어 확인하고, 문제가 없으면 바로 시작해요"라고 알린다. 누르면 "먼저 열어 확인하고 있어요"라고 답하고, 확인이 문제없이 돌아오면 그 한 번의 누름으로 시작한다. 로그인이 필요하거나 글 목록이 없으면 시작하지 않고 카드가 이유를 보인다(`host/bot_once.rs` `starts_once_looked`) | `bot_once::tests::one_press_starts_a_request_whose_address_the_bot_chose` |

## 개선 3(성능 관점)

| 일감 | 문제 | 수정 | 테스트 |
|---|---|---|---|
| MC-445 | 확인 기록이 생긴 뒤로, 모든 감시의 확인 한 번마다 자동화 상태 전체를 복사해 파일에 두 번 썼다(확인 기록 한 번, 감시 상태 한 번). 웹 감시마다 기억하는 줄(최대 2,000줄)까지 매번 복사됐고, 쓰기가 겹치면 나중에 시작한 저장이 먼저 끝나 오래된 상태가 새 상태를 덮을 수도 있었다 | 아직 시작하지 않은 저장이 있으면 새로 저장하지 않고 그 저장에 합친다. 저장은 시작할 때 상태를 읽어서, 합쳐진 변경을 모두 담는다. 저장은 한 번에 하나씩 쓴다(`automation::save_state`, `SaveQueue`) | `automation::save_queue_tests::saves_asked_while_one_waits_are_one_write` |

## 개선 2(정확성 관점)

| 일감 | 문제 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 한 번에 읽는 줄 수(500줄)를 넘는 긴 페이지에서 끝에 붙는 새 글(글타래, 기록 페이지)을 읽지 못해, 새 글이 올라와도 계속 "새 글 없음"이었다. 모든 웹 감시에 해당한다 | 긴 페이지는 앞쪽 250줄과 끝쪽 250줄을 읽는다. 위에 붙는 글도 끝에 붙는 글도 잡히고, 기억하는 줄 수는 그대로다(`web_watch::fresh_lines`) | `web_watch::long_page_tests::a_post_added_at_the_end_of_a_long_page_is_new` |
| MC-446 | 개선 1에서, 사람이 한글 질의(`?q=수영`)나 한글 도메인으로 직접 쓴 주소를 봇이 고른 주소로 잘못 보아 시작을 두 번 눌러야 했다 | 질문에 쓴 주소를 주소로 읽어(인코딩된 형태로 바꿔) 사이트와 질의가 같으면 사람이 쓴 주소로 본다(`host/bot_once.rs` `written_as_address`) | `bot_once::tests::an_address_the_person_never_wrote_is_not_opened_before_they_start` |

## 개선 1(보안 관점)

| 일감 | 문제 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 봇이 일회성 요청을 제안하면 사람이 카드를 보기도 전에 앱이 봇이 고른 주소를 열었다. 웹 페이지나 파일에 끌려간 봇이 주소의 질의(`?...`)에 정보를 실어 밖으로 보낼 수 있었다. 예전 승인 창에서는 승인 전에 아무것도 열지 않았다 | 사람이 직접 쓴 주소(사이트 이름 전체와 붙은 질의까지 질문에 있을 때)만 바로 미리 연다(`host/bot_once.rs` `named_by_person`). 그 밖의 주소는 카드에 전체 주소를 보인 채 기다리고, 사람이 이대로 시작을 누를 때 연다. 확인이 끝나면 다시 눌러 시작한다 | `bot_once::tests::an_address_the_person_never_wrote_is_not_opened_before_they_start` |

## 판정 22회차(루프 반복 19)의 지적 — 이미 고쳐짐

판정 22회차는 21회차와 같은 MC-446 결함(주소를 입력하는 사이 기한이 지나면 주소 확인이 시작되지 않는 문제)을 다시 적었다. 근거로 든 줄은 `209382bc1` 이전 코드다. 지금은 `host/bot_once.rs:322` `take_answers`가 주소가 바뀌었는지와 기한이 지났는지를 함께 돌려주고, `start`(:339)가 주소 확인을 먼저 시작한 뒤에 기한 오류를 알린다. 예전 순서(기한이 지났으면 주소를 보기 전에 돌아가기)로 잠시 되돌리면 `bot_once::tests::a_new_address_is_looked_at_even_when_the_end_went_by`가 실패하고, 지금 코드에서는 통과한다.

## 판정 21회차(루프 반복 18을 본 판정)가 찾은 결함과 수정 (커밋 `209382bc1`)

판정은 MC-439·440·441·442·443·444·445·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 18회차 수정의 순서 잘못: 주소를 입력하는 사이 기존 기한이 지나면, 새 주소는 저장되고 확인 결과는 지워졌는데 주소 확인을 시작하기 전에 기한 오류로 돌아갔다. 화면은 계속 "확인 중"이고 시작 버튼이 꺼진 채라 새 기한을 넣어도 카드를 끝낼 수 없었다 | 답을 받아들이는 일을 한곳에 모았다(`host/bot_once.rs:322` `take_answers`). 주소가 바뀌었으면 기한이 지났더라도 먼저 주소 확인을 시작하고, 그다음 기한 오류를 알린다(:339). 새 기한을 넣고 확인이 끝나면 시작할 수 있다 | `bot_once::tests::a_new_address_is_looked_at_even_when_the_end_went_by` |

## 판정 20회차(루프 반복 18)가 찾은 결함과 수정 (커밋 `048621ea1`)

판정은 MC-439·440·441·442·443·444·445·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-446 | 웹페이지의 글을 직전 확인과만 비교해서, 처음 확인 때 있던 공지가 잠시 사라졌다 다시 나타나면 새 글로 보고 일회성 알림을 잘못 보냈다 | 감시가 지금까지 페이지에서 본 모든 줄을 기억한다(`core/automation/web_watch.rs:1132` `fresh_lines`). 이번 확인의 줄을 앞에, 페이지에서 사라진 예전 줄을 뒤에 두고 최대 2,000줄까지 둔다. 한 번 본 줄은 사라졌다 돌아와도 새 글이 아니다. 진짜 새로 생긴 줄만 새 글로 보고 키워드를 맞춘다 | `tests::a_post_that_left_the_page_and_came_back_is_not_new`, `tests::only_posts_added_since_the_first_look_count_and_old_words_never_do`(기억 상한) |

## 판정 19회차(루프 반복 17)가 찾은 결함과 수정 (커밋 `cb0cfe73e`)

판정은 MC-439·440·442·443·444·445·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-441 | 다시 실행한 기록의 사유가 "다시 실행"으로 덮어써져, 그 기록을 또 다시 실행하면 원래 대상 제목과 이벤트 상세가 사라졌다 | 다시 실행은 그 기록이 되풀이한 처음 실행까지 거슬러 올라가(`host/automation/mod.rs:691` `first_run`) 처음 실행을 일으킨 이벤트를 이벤트함에서 상세 정보까지 그대로 찾아 다시 보낸다(:705 `retry_event`, `host/event_inbox.rs:198` `event_of_run`). 이벤트함에 없으면 기록에 남은 제목과 주소를 쓴다. 다시 실행한 기록의 사유도 "다시 실행" 대신 원래 대상 제목으로 남겨(:724 `retry_reason`), 처음 기록이 지워진 뒤에도 대상이 남는다. 예약 실행은 전처럼 "다시 실행"이다 | `first_run_tests::a_rerun_of_a_rerun_is_about_the_first_run`, `event_inbox::run_event_tests::the_event_a_run_came_from_is_found_whole` |
| MC-446 | "다음 주 금요일 오후 6시"를 가장 가까운 금요일로 계산해 확정했다(목요일에 부탁하면 바로 다음 날) | "다음 주"(next week, 来週, 下周)가 있으면 다음 주(월~일)의 그 요일로 읽는다(`core/automation/once.rs:300`). "next Friday"처럼 사람마다 다르게 쓰는 말은 다음 주로 제안하되 카드에서 확인을 받고, 요일 없는 "다음 주까지"는 다음 주 일요일 끝으로 제안해 확인받는다. 낱말은 `botOnce.said.nextWeek`·`nextAsked`(4개 언어)에 있다 | `tests::next_week_s_friday_is_in_the_next_week` |

## 판정 18회차(루프 반복 16)가 찾은 결함과 수정 (커밋 `bb0a2a164`)

판정은 MC-439·440·442·443·444·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-441 | 설정의 작업 기록에 있는 다시 실행이 미리보기 없이 버전 없이 실행했고, 버전이 없으면 변경 검사를 통과시켰다 | 설정의 다시 실행도 먼저 미리보기를 받아(`host/settings/jobs.rs:1015`) 맡긴 일, 대상, 작업할 곳, 바뀐 점과 막는 것을 확인 창으로 보여 준다(:780 `rerun_check`). 막는 것이 있으면 실행 버튼 없이 이유만 알린다. "예"를 눌러야 미리보기가 보여 준 버전을 실어 실행한다. 보고함과 봇 홈의 확인(`host/bot_report.rs:996`, `host/bot_home.rs:352`)도 이제 버전이 없으면 실행하지 않는다. 버전을 보내지 못하는 예전 휴대폰 앱만 전처럼 받는다 | `settings::jobs::rerun_check_tests::the_history_s_rerun_asks_first_and_carries_the_version_it_showed` |
| MC-445 | 폴더 감시가 시작하지 못하면(폴더 없음, OS 거절) 이벤트함에만 남고 확인 기록에는 남지 않았다 | 폴더 감시가 시작하지 못하면 확인 기록에 "확인 불가"로 남긴다(`host/automation/folder.rs:405` `watch_check`, :411 `watch_state`). 봇 홈의 확인 기록과 놓친 구간 안내에도 나온다 | `folder::watch_check_tests::a_folder_watch_that_could_not_start_is_noted_as_unreachable` |
| MC-446 | 새로 입력한 기한만 미래인지 검사해서, 확인 카드를 열어 둔 사이 기존 기한이 지나도 등록할 수 있었다 | 이대로 시작할 때 카드의 기한이 이미 지났으면 등록하지 않고 "끝낼 시각이 이미 지났어요. 새 기한을 정해 주세요."라고 알린다. 카드는 기한을 다시 묻는다(`core/automation/once.rs:641` `drop_past_end`, `host/bot_once.rs:321`) | `tests::an_end_that_went_by_while_the_card_was_open_is_asked_again` |

## 판정 17회차(루프 반복 15)가 찾은 결함과 수정 (커밋 `0ba1c6ed5`)

판정은 MC-439·440·442·443·444·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-441 | 미리보기 뒤에 바뀐 작업을 다시 검사하지 않아, 확인창이 열린 사이 작업이 바뀌면 확인하지 않은 내용이 실행되었다 | 미리보기가 보여 준 작업 버전을 함께 보낸다(`host/automation/mod.rs:689`). 확인에 그 버전을 되돌려 받아, 지금 버전과 다르면 실행하지 않고 "확인한 뒤에 이 작업이 바뀌었어요. 다시 실행을 다시 눌러…"라고 알린다(:695 `changed_since_shown`, :975). 보고함과 봇 홈(`web/shell/reportRules.ts` `rerunConfirmArgs`), 휴대폰(`host/phone_bots.rs:330` `shown_version`, 휴대폰 앱이 `version`을 보냄)이 모두 그렇게 한다. 버전을 보내지 못하는 예전 화면의 확인은 전처럼 받는다 | `shown_version_tests::a_job_changed_after_its_preview_is_refused`, `rerun_version_tests::a_rerun_carries_the_version_its_preview_showed`, `web/shell/rerunVersion.test.ts`, `mobile/src/__tests__/bot-rerun-version.test.ts` |
| MC-445 | GitHub가 200으로 빈 응답이나 깨진 JSON을 주면 빈 목록으로 바뀌어 "새 소식 없음"으로 기록되었다 | GitHub가 주는 목록 모양(CI 실행은 `workflow_runs`, 나머지는 목록 자체)이 아닌 2xx 응답은 읽지 못한 것으로 본다(`host/automation/github.rs:132` `readable`). 감시(`host/automation/triggers.rs:467`)는 그 응답을 실패로 세어 "확인 불가"로 기록하고 ETag도 남기지 않는다. 빈 목록 `[]`는 진짜 "새 소식 없음"이다 | `github::readable_tests::an_empty_or_broken_answer_is_not_nothing_new` |
| MC-446 | "내일 오전 12시"를 정오로 읽고 확정 시각으로 처리해, 부탁보다 12시간 늦게 끝났다 | 오전 12시(12 a.m., 午前12時)는 그날을 여는 자정으로 읽고, 사람마다 다르게 쓰는 말이라 확정하지 않고 카드에서 확인을 받는다(`core/automation/once.rs:271`). 오후 12시·12 p.m.은 그대로 정오다 | `tests::twelve_in_the_morning_is_midnight_proposed_for_confirming` |

## 판정 16회차(루프 반복 14를 본 판정)가 찾은 결함과 수정 (커밋 `780de4611`)

판정은 MC-439·440·441·442·443·444·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-445 | GitHub·Linear 감시의 결과가 재시도 간격 계산에만 쓰이고 확인 기록에 남지 않아, 확인 실패와 변경 없음을 구분할 수 없었다 | 두 감시도 확인할 때마다 기록한다(`host/automation/triggers.rs:357` `tracker_check`, :367 `noted`). 작업 공간이 없거나, 로그인이 안 됐거나, 목록을 읽지 못하면 "확인 불가"로 남긴다. GitHub에서 일부 항목만 답하고 나머지가 아무것도 가져오지 않았을 때도 "확인 불가"다. 모두 답하고 새것이 없으면 "새 소식 없음", 새것이 있으면 "찾음"이다 | `look_checks_tests::a_github_or_linear_look_tells_a_failed_look_from_one_with_nothing_new` |
| MC-446 | 주소와 지난 기한을 함께 보내면 주소부터 바뀐 뒤 기한이 거절되어, 새 주소를 확인하지 않은 채 시작 버튼이 계속 꺼져 있었다 | 답을 모두 검사한 뒤에만 반영한다(`core/automation/once.rs:660-666`). 하나라도 거절되면 주소도 그대로 남는다. 다음에 새 주소가 받아들여지면 주소가 바뀐 것이므로 바로 확인을 시작한다 | `tests::a_refused_end_does_not_keep_the_new_address_beside_it` |

## 판정 15회차(루프 반복 14)가 찾은 결함과 수정 (커밋 `253c0e1e6`)

판정은 MC-439·440·441·442·443·444·447·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-445 | 상시 점검과 MCP 감시는 실패나 변경 없음을 확인 기록에 남기지 않아, 정상 확인과 확인 실패를 구분할 수 없었다 | 두 감시도 웹 감시처럼 확인할 때마다 기록한다. 상시 점검(`host/automation/triggers.rs:338` `standing_check`, :376)은 폴더가 없거나 명령이 실행되지 않으면 "확인 불가", 출력이 같거나 처음이면 "새 소식 없음", 바뀌면(하루 한도로 미뤄진 것 포함) "찾음"으로 기록한다. MCP 감시(:347 `mcp_check`, :593)는 호출 실패나 목록 없음이면 "확인 불가", 변경이 없으면 "새 소식 없음", 있으면 "찾음"으로 기록한다 | `look_checks_tests::a_standing_order_and_an_mcp_watch_tell_a_look_that_failed_from_one_with_nothing_new` |
| MC-446 | 키워드를 입력한 뒤 "새 글이면 모두"를 골라도 입력해 둔 키워드가 먼저 전송·등록되었다 | 화면(`web/shell/onceRequestRules.ts:141`)은 "새 글이면 모두"를 고르면 그것만 보내고, 흐리게 된 입력란의 키워드는 보내지 않는다. 호스트(`core/automation/once.rs:673`)도 키워드 없는 요청에서 "새 글이면 모두"가 오면 함께 온 키워드보다 그것을 따른다. 처음부터 키워드가 있던 요청은 넓히지 않는다 | `tests::any_new_post_chosen_is_what_is_registered_not_the_words_beside_it`, `web/shell/onceAnyNew.test.ts` |

## 판정 14회차(루프 반복 13)가 찾은 결함과 수정 (커밋 `e266cea81`)

판정은 MC-439·440·441·443·444·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-442 | 전송 전에 실행 기록에 창을 붙여 두어서, 창이 전송을 거절해 시작하지 못한 실행도 "진행 중 실패"로 보였다 | 창이 요청을 받지 않으면 `host/automation/fire.rs:474`가 `not_started`(:138 → `core/automation/engine.rs:150`)로 기록에서 창을 떼고 실패로 닫는다. 화면(`web/shell/botHomeRules.ts` `runPhase`)과 휴대폰(`host/phone_bots.rs` `run_phase`)은 창이 없는 실패를 "시작하지 못함"으로 부르므로, 이런 실행은 시작 실패로 보이고 같은 이유와 다시 실행이 제시된다. 시작한 뒤 실패한 실행은 창이 그대로 남는다 | `engine::tests::a_request_its_window_refused_is_a_start_that_failed` |
| MC-445 | 모두 멈춤 동안 웹 감시(와 상시 점검·MCP 감시)는 60초씩 기다리기만 하고 확인 기록을 남기지 않았다 | `host/automation/triggers.rs:203`이 멈춘 동안 그 감시의 원래 간격마다 한 번씩 "멈춤으로 확인 못 함"(`Paused`)을 기록한다(`PausedLooks` :143). 1분마다가 아니라 원래 확인 간격으로 세므로 놓친 횟수가 맞고, 다음 보고의 놓친 구간에도 나온다. 멈춤이 풀리면 다시 센다 | `paused_looks_tests::a_paused_watch_notes_each_look_it_missed_once` |
| MC-446 | 시작 전 페이지 확인 결과를 기준으로 보관하지 않아, 시작 후 20초 뒤 첫 감시가 기준을 새로 만들면서 그 사이 올라온 글을 기존 글로 처리했다 | 시작 전 확인(`host/bot_once.rs:149` `seen_of`)이 읽을 수 있는 페이지면 그때 본 내용을 감시의 출발점(`core/automation/web_watch.rs:1278` `WebWatchState::baseline`, ETag 포함)으로 초안에 보관하고(`core/automation/once.rs:562`), 이대로 시작 때 그 트리거의 감시 상태로 넣는다(`host/bot_once.rs:357`). 그래서 확인 뒤 올라온 글은 첫 감시에서 새 글이다. 주소를 고치면 출발점도 버리고, 로그인 페이지처럼 읽지 못한 페이지는 출발점을 만들지 않는다 | `look_tests::the_look_before_the_start_is_the_watch_s_starting_point` |
| MC-447 | 감시 작업을 꺼도 등록 여부만 보아 대기 카드가 계속 "감시 중"이고 이전 다음 확인 시각도 보였다 | 요청 상태(`core/automation/once.rs:840` `status`)가 감시가 실제로 도는지(`on`)를 받아, 꺼진 트리거, 잠든 봇, 모두 멈춤이면 "멈춤"(`Paused` :763)이 된다(`host/bot_once.rs:241` `status_of`). 카드는 다음 확인 시각을 감시 중일 때만 보내고(:230), 화면(`web/shell/onceRequestRules.ts:113`)은 "감시가 지금 꺼져 있어 확인하지 않아요"라고 말하며 취소는 그대로 할 수 있다 | `tests::a_request_whose_watch_is_off_is_paused_not_watching`, `web/shell/onceRequestPaused.test.ts` |

## 판정 13회차(루프 반복 12)가 찾은 결함과 수정 (커밋 `61cf0f072`)

판정은 MC-439·440·441·442·443·444·448을 충족으로 보았다.

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-445 | 감시 도중 로그인 페이지가 HTTP 200으로 오면 비어 있지 않은 정상 페이지로 처리해, 접근 불가가 "새 소식 없음"이나 "새 글 발견"으로 기록될 수 있었다 | 시작 전 확인과 감시가 같은 규칙(`core/automation/web_watch.rs:1228` `asks_to_sign_in`: 비밀번호 입력란이 있고 줄이 적은 페이지)을 쓴다. 감시(`host/automation/web.rs:314`, :333)는 이런 페이지를 "확인 불가"(`Unreachable`)로 기록하고, 문제 상태를 "페이지가 로그인을 요구해서 지켜보던 내용을 읽지 못했어요"(`web.poll.login`)로 세운다. 새 글 판정과 기준 내용, ETag·Last-Modified 저장은 하지 않는다. 시작 전 확인(`core/automation/once.rs:383` `assess`)도 이 함수를 쓴다 | `judged_tenth_tests::a_sign_in_page_met_while_watching_is_told_apart` |
| MC-446 | 승인 카드에 실제로 등록되는 CSS 선택자와 실행 프롬프트가 보이지 않았고, 등록 후 비교에서도 프롬프트와 감시 모드가 빠져 있었다 | 카드와 등록이 함께 지키는 조건(`core/automation/once.rs` `OnceTerms`)에 감시 모드와 프롬프트(:416)를 더했다. 등록된 트리거에서 읽는 쪽(`of` :424)과 카드 쪽(`terms` :679)이 모두 이것을 채우므로, 등록 후 비교(`host/bot_once.rs:317`)는 프롬프트·모드·선택자가 하나라도 다르면 등록을 지우고 실패한다. 봇이 프롬프트를 주지 않았으면 앱의 기본 요청을 제안할 때 미리 정해(`host/bot_once.rs:94`) 카드에 그대로 보인다. 카드 사실 목록에 "지켜보는 부분: {선택자}"(:477), 피드로 읽을 때 "읽는 방식: RSS·Atom 피드", "찾으면 봇에게 맡길 일: {프롬프트}"(:487)를 더했다 | `tests::what_the_card_says_is_what_is_registered` (프롬프트·모드·선택자가 다른 등록 거부, 카드 문장) |
| MC-447 | 로그인 페이지의 문구가 새 글로 판정되면 일회성 요청이 잘못 완료되었다 | 위 MC-445 수정으로 로그인 페이지에서는 새 글이 나오지 않으므로 요청이 완료되지 않는다. 대기 카드는 문제 상태 때문에 "확인하지 못했어요"로 보인다 | 위 MC-445 테스트 |

## 판정 12회차(루프 반복 11)가 찾은 결함과 수정 (커밋 `9ab3f8f60`)

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-440 | 이 요청 취소가 대상이 그 봇의 실행인지 볼 때 작업 종류를 비교하지 않아, 다른 봇의 같은 이름 예약·트리거 실행도 취소할 수 있었다 | `host/bot_home.rs:95` `is_of`가 `job_of_record`(:101, 작업 공간·출처·이름·종류)로 판단한다. 취소(`botHomeCancelWaiting`), 실행 목록, 지표, 처음 화면이 모두 이것을 쓴다. 다시 실행의 `own_record`(:306)도 같다 | `job_of_record_tests::a_job_of_the_same_name_and_another_kind_is_not_the_bots` |
| MC-442 | 봇 홈 실행 목록이 종류 없이 걸러졌고, 화면은 작업 번호가 없으면 이름으로 작업을 찾았다 | 호스트 목록은 위 `is_of`로 거른다. 화면(`web/shell/botHomeRules.ts:343` `jobOf`, :354)은 작업 번호로만 묶고 찾으며, 번호가 없는 실행은 혼자 서고 다시 실행을 내지 않는다. 휴대폰 지금 실행(`host/phone_bots.rs:595`)도 이름이 한 작업만 가리킬 때만 실행한다 | `web/shell/botHomeNow.test.ts` (같은 이름 두 작업, 번호 없음), 위 테스트 |
| MC-444 | 대기열에서 꺼낸(취소한) 요청은 시작 기록이 없어, 그 뒤 같은 문구로 직접 보낸 요청의 답을 자기 답으로 가져갈 수 있었다 | 대기열 항목이 시작될 때마다 기록한다: 대화 항목을 알면 그 항목(`item_started`), 모르면 시작만(`host/send_dedupe.rs:203` `item_began`: 출발 :`host/composer.rs:635`, 끼워 넣기 :1319, 새 작업 트리 :1335, 휴대폰 `host/phone.rs:861`, :1029, :1144). `host/bot.rs:820`은 항목이 대기열을 떠났는데 시작 기록이 없으면(꺼낸 것) 답을 정하지 않고 "확인할 수 없음"으로 둔다 | `request_tests::a_request_taken_out_of_the_queue_never_takes_a_later_answer_of_its_words`, `send_dedupe::tests::an_item_that_began_is_told_from_one_taken_out` |
| MC-445 | 확인 기록의 작업 키와 이전 실행을 찾을 때 종류를 비교하지 않았다 | `host/automation/mod.rs:138` `Job::is_run`(종류까지)으로 `checks.rs:49` `key_of`, 정책의 실행 중 수(`policy.rs:133`)와 대기 해제를 찾고, `last_of`(`mod.rs:944` → `core/automation/records.rs:183`)는 종류를 받는다. 건너뜀 묶기(`core/automation/engine.rs:97`)도 종류를 본다 | 위 테스트(`History::last_of` 종류별) |
| MC-446 | 새 글 전체에서 키워드를 찾은 뒤 앞 1,500자만 보내, 조건을 만족한 글이 결과에서 빠질 수 있었다 | `core/automation/web_watch.rs:1102` `matching_lines_first`가 키워드에 맞는 줄을 앞에 두고(:1293) 자른다 | `judged_tenth_tests::the_line_that_met_the_words_leads_what_is_carried` |
| MC-447 | 원래 봇 대화가 없어지면 웹 감시가 끝나 보고함으로 보내지 못했고, 여러 줄이 추가되면 조건과 상관없는 첫 줄을 결과로 저장했다 | `host/automation/folder.rs:346` `bot_watch_active`가 아직 기다리는 일회성 요청(`bot_once::waits` :49, `OnceRecord::waiting`)은 대화 없이도 감시를 이어 가게 한다(잠든 봇은 멈춤). 결과 줄(`bot_once.rs:360` `found_line`)은 위 순서 덕에 조건에 맞는 줄이다 | `watch_goes_on_tests::a_waiting_request_watches_on_without_its_chat`, 위 MC-446 테스트 |

## 판정 11회차(루프 반복 10)가 찾은 결함과 수정 (커밋 `c45f1e12c`)

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-442 | 지금 상황 카드가 실행을 작업 이름으로만 묶어, 같은 이름의 예약과 트리거가 있으면 한쪽의 성공이 다른 쪽의 실패를 가렸다 | 호스트가 실행 줄마다 그 실행의 작업 번호를 붙인다(`host/bot_home.rs:183` → `job_of_record` :101, 작업 공간·출처·이름·종류까지 대조, 다시 실행의 `retry_target`과 같은 규칙). 화면(`web/shell/botHomeRules.ts:342` `jobOf`)은 이 번호로 묶고 다시 실행할 작업도 이 번호로 고른다. (12회차부터 번호 없는 실행은 이름으로 찾지 않는다) | `job_of_record_tests::a_run_row_names_its_own_job_among_two_of_the_same_name`, `web/shell/botHomeRerunSkip.test.ts` (MC-442 같은 이름 묶음 2개) |
| MC-444 | 저장된 프롬프트 전송은 전송 번호 없이 보내 응답 유실 뒤 다시 보내면 두 번 실행될 수 있었다 | 휴대폰(`mobile/app/host/[hostId]/session/[sessionId].tsx:724`)이 저장된 프롬프트마다 전송 번호(`savedPromptKey`, `mobile/src/lib/send.ts:124`)를 보내고, 호스트 `prompt-send`(`host/phone.rs:1412`)가 일반 전송과 같은 `submit_once`로 한 번만 실행한다. 이미 받은 전송이면 `repeat`을 돌려주고(`crates/mighty-remote/src/phone/router.rs:2097`) 휴대폰은 "이미 받은 요청" 안내를 보인다 | `mobile/src/__tests__/send-once.test.ts` (저장된 프롬프트 묶음 2개) |
| MC-445 | 빈 응답을 확인 불가로 기록하면서 ETag를 저장해, 같은 빈 페이지가 304로 오면 새 소식 없음으로 기록됐다 | 빈 응답이면 ETag·Last-Modified를 저장하지 않는다(`host/automation/web.rs:328` → `empty_look` :250). 다음 확인은 마지막 정상 페이지의 값을 보내므로 빈 페이지는 다시 통째로 받아 또 확인 불가가 된다 | `empty_look_tests::an_empty_page_keeps_the_last_good_validators` |
| MC-446 | 일회성 요청으로 바꿀 때 트리거의 추가 조건을 버려 원래 요청보다 넓게 실행될 수 있었다 | `core/automation/once.rs:546` `is_once`가 카드가 다 말할 수 있는 트리거(조건 없음, 봇에게 묻기만, 다른 정책·단계 없음)만 일회성 요청으로 받는다. 그 밖의 것은 그대로 승인 창으로 가서 모든 조건이 보인다 | `wider_terms_tests::a_trigger_with_more_than_the_card_says_is_no_one_time_request` |
| MC-447 | 빈 페이지나 감시 영역이 사라져도 문제 상태를 지워 대기 카드가 "감시 중"으로 보였다 | 빈 응답이면 문제 상태를 "읽을 내용이 없거나 지켜보던 부분이 사라졌어요"(`web.poll.empty`)로 세우고(`host/automation/web.rs:328`), 정상 페이지일 때만 지운다. 카드는 `once.rs:810` `status`에서 "확인하지 못했어요"로 보인다 | `empty_look_tests`, `judged_tenth_tests::a_page_that_says_nothing_is_no_answer` |

## 판정 10회차가 찾은 결함과 수정 (커밋 `89146f61d`)

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-440 | 앱이 꺼진 동안 시각이 지난 예약(`Due::Skip`)은 이번만 건너뛰기를 보지 않고 놓친 예약으로 기록했다 | `host/automation/mod.rs:752` `skipped_by_person`이 실행할 예약과 지나간 예약 모두 건너뛰기 표시를 확인하고, 스케줄러(:854)는 둘 다 사람이 고른 건너뜀으로 기록한다. 표시는 한 번만 쓰이고, 그 다음 지나간 예약은 그대로 놓친 예약이다 | `skipped_while_closed_tests::a_skip_asked_for_holds_when_its_time_passed_while_closed` |
| MC-441 | 휴대폰의 다시 실행은 미리보기와 확인 없이 바로 실행했다 | 호스트에 `bot-reports/{id}/rerun-preview`(`host/phone_bots.rs:568`, 아무것도 실행하지 않음, 기능 이름 `rerunPreview` :270)를 더하고, 데스크톱 보고함과 같은 `host/bot_home.rs:279` `report_rerun_preview`로 답한다. 휴대폰(`mobile/src/components/bots.tsx:367`)은 먼저 이것을 물어 `rerunAsk`(`mobile/src/lib/bots.ts:389`)로 무엇을 시작하는지·바뀐 점·막는 것을 확인 창에 보여 주고, "예"를 눌러야 실행한다. 막는 것이 있으면 실행 버튼이 없다. 미리보기를 모르는 예전 데스크톱에도 작업 이름을 보여 주며 먼저 묻는다 | `rerun_preview_tests::the_phone_asks_what_a_rerun_would_start_first`, `mobile/src/__tests__/bot-rerun-ask.test.ts` |
| MC-445 | 정상 응답이라도 빈 페이지나 감시 영역이 사라진 페이지를 "새 소식 없음"으로 기록했다 | `core/automation/web_watch.rs:1197` `says_nothing`(글 없는 페이지, 선택자 영역 없음, 항목 없는 피드)이면 `host/automation/web.rs:328`이 "응답 없음"(`NoAnswer`, 확인 불가)으로 기록하고, 이전에 본 내용을 기준으로 그대로 둔다 | `judged_tenth_tests::a_page_that_says_nothing_is_no_answer` |
| MC-446 | 새 글을 1,500자로 자른 뒤 키워드를 찾아, 그 뒤에 나온 조건을 놓쳤다 | `core/automation/web_watch.rs:1275`가 새로 생긴 글 전체(`added_text` :1105)에서 키워드를 찾고, 이벤트에 담을 글만 자른다 | `judged_tenth_tests::a_word_past_the_first_characters_still_counts` |
| MC-447 | 접속 실패가 이어지면 실제 재확인은 늦어지는데 대기 카드의 다음 확인 시각은 기본 간격 그대로였다 | `host/automation/web.rs:249` `poll`이 확인을 마친 뒤 실제로 기다릴 시간(실패 뒤 늘어난 간격 포함)으로 `bot_once::looked`(:260)를 불러 카드의 다음 확인 시각을 정한다 | `next_look_tests::the_card_s_next_look_is_the_wait_after_failed_looks` |

## 판정 9회차가 찾은 결함과 수정 (커밋 `870b87584`)

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-441 | 봇 홈의 다시 실행 버튼은 미리보기·확인 없이 바로 실행했다 | 봇 홈의 다시 실행도 `web/shell/BotHome.tsx:474` → 호스트 `botHomeRerunPreview`(`host/bot_home.rs:324`, 그 봇의 실행 기록만, `own_record` :278)로 무엇을 시작하는지·달라진 점·막는 것을 먼저 받아 보고함과 같은 `RerunConfirm`으로 보여 주고, 예를 눌러야 `botHomeRerun`(:331 → `retry`, 막히면 거절)이 실행한다. 버튼은 더 이상 `onRun`(지금 실행)을 부르지 않는다 | `web/shell/botHomeRerunSkip.test.ts` (MC-441 묶음 4개) |
| MC-442 | 사람이 일부러 건너뛴 예약도 시작 실패로 보이고 다시 실행을 권했다 | 이번만 건너뛰기(`host/automation/mod.rs` 스케줄러), 모두 멈춤·잠든 봇(`host/automation/fire.rs`), 이전 실행이 이미 한 따라잡기(`host/automation/checks.rs` `skip_covered`)로 남긴 건너뜀 기록은 `note_chosen_skip`(:616)으로 표시되고(상태 파일 `chosenSkips`), 실행 줄에 `chosen`(`host/bot_home.rs:76`)이 붙는다. 화면(`web/shell/botHomeRules.ts:309` `runPhase`)과 휴대폰(`host/phone_bots.rs:449`)은 이것을 `건너뜀`으로 부르고, 지금 카드도 다시 실행도 만들지 않으며, 앞선 실패를 지우지도 않는다. 켜져 있지 않아 놓친 예약·예산 초과는 그대로 시작 실패다 | `botHomeRerunSkip.test.ts` (MC-442 묶음 4개), `chosen_skip_tests::a_chosen_skip_is_skipped_not_could_not_start`, `chosen_skips_tests::the_chosen_skips_are_kept_with_the_state` |
| MC-444 | 첨부를 이름·크기로만 구별해, 같은 이름·크기의 다른 파일이 이전 전송으로 처리될 수 있었다 | 호스트 `host/phone.rs:662` `send_fingerprint`가 각 파일을 이름·형식·**내용 해시**로 구별한다. 휴대폰 `mobile/src/lib/send.ts:124` `filesKey`는 고른 파일의 위치(`uri`)까지 넣어, 다른 파일이면 새 전송 번호를 받는다 | `send_fingerprint_tests::two_files_of_the_same_name_and_size_are_two_sends`, `mobile/src/__tests__/send-once.test.ts` |
| MC-446 | 사전 확인은 전체 페이지를 자동 모드로 읽고, 실제 감시는 지정된 모드·CSS 선택자로 읽었다 | `host/bot_once.rs:97` `look_later`·`look_of`(:121)가 초안의 `mode`·`selector`로 읽는다(감시 `host/automation/web.rs`와 같은 `parse_response(mode, selector, …)`). 결과는 주소·모드·선택자가 그대로일 때만 초안에 붙는다 | `look_tests::the_look_reads_only_the_part_the_watch_watches`, `look_tests::a_feed_watch_is_looked_at_as_a_feed` |
| MC-447 | 원래 질문 보기는 이미 그려진 줄만 찾아, 긴 대화에서 화면 밖 질문으로 가지 못했다 | 새 `web/conversation/reveal.ts`: 이동 요청을 창별로 남기고, `web/conversation/Conversation.tsx:299`가 그려졌는지와 상관없이 전체 목록에서의 위치(높이 누적)로 스크롤한다. 호스트가 아직 보내지 않은 더 오래된 줄이면 `extendLogWindow`로 더 받아 온 뒤 간다. 봇 홈·대화 위 카드 둘 다 이것을 쓴다 | `web/conversation/reveal.test.ts` |

## 판정 8회차가 찾은 결함과 수정 (커밋 `a8567d9b8`)

| 일감 | 판정이 찾은 결함 | 수정 | 테스트 |
|---|---|---|---|
| MC-441 | 다시 실행이 `asked: true`로 모두 멈춤·잠든 봇 검사를 건너뛰었다 | `host/automation/mod.rs` `retry`가 실행 전에 `retry_look`·`rerun_refusal`로 미리보기와 같은 검사(모두 멈춤, 잠든 봇, 꺼진·미승인 작업, 폴더 없음, 예산)를 하고, 막히면 아무것도 시작하지 않고 이유를 돌려준다 | `rerun_refusal_tests` `a_rerun_is_refused_while_paused_asleep_or_over_budget` |
| MC-442 | 휴대폰의 지금 실행(`phone_bots.rs` → `run_now`)이 예산 초과·시작 실패도 성공으로 바꿨다 | `run_now`가 `started`로 결과를 확인해, 시작하지 못하면 그 이유를 오류로 돌려준다 | `started_tests` `a_run_asked_for_is_a_success_only_when_it_started` |
| MC-444 | 첨부가 있는 전송은 전송 번호를 빼서 중복 방지가 안 됐다 | 호스트는 업로드 번호가 아니라 파일 이름·형식·크기로 전송을 알아보므로(`host/phone.rs` `send_fingerprint`), 휴대폰이 첨부가 있어도 번호를 보낸다. 같은 글과 다른 파일은 다른 번호(`filesKey`). 이미 받은 전송이면 새로 올린 파일을 놓아준다 | `mobile/src/__tests__/send-once.test.ts` |
| MC-446 | 주소 확인 중에도 시작할 수 있었고, 확인 결과가 없으면 로그인 필요·새 글 구분 불가 검사를 건너뛰었다 | `host/bot_once.rs` `start_refusal`: 확인이 끝나기 전, 주소가 아닌 경우, 로그인 필요·새 글 구분 불가면 등록하지 않는다. 주소를 고치면 이전 확인을 버린다. 화면의 시작 버튼도 확인 중에는 꺼진다 | `start_refusal_tests` `nothing_starts_before_the_look_or_on_a_blocking_one`, `web/shell/onceStartLooking.test.ts` |
| MC-447 | 실행 정책 승인 전에 결과를 기록해, 실행되지 않아도 완료로 표시되고 다시 전달되지 않았다 | 원래 대화에서 알려 줄 실행이 정책 건너뛰기·예산 초과·잠든 봇·사람의 건너뛰기로 시작되지 않으면 `host/bot_once.rs` `not_run` → `OnceRecord::told_elsewhere`가 결과를 봇 보고함으로 옮겨 한 번 알린다(`host/automation/policy.rs`의 `act`·`start`·`decide`) | `once::not_run_tests` `a_result_whose_run_did_not_start_goes_to_the_reports_once` |

## 한눈에: 일감별 핵심 코드, 실제로 불리는 자리, 테스트

| 일감 | 하는 코드 | 실제 동작에 연결된 자리 | 대표 테스트 |
|---|---|---|---|
| MC-439 | `host/bot_report.rs:268` `same_run`, `:750` `rerun_record` | `botReportRerun` 메서드 → `rerun_record` | `two_jobs_saying_the_same_stay_two_reports_each_with_its_own_rerun` |
| MC-440 | `host/automation/mod.rs:769` `skip_once`, `:790` `cancel_waiting`, `:761` `skipped_by_person`, `host/bot_home.rs:95` `is_of`(종류까지) | 스케줄러 `skipped_once` 분기, `host/composer.rs:623` 대기열 출발 | `taking_out_one_of_two_same_requests_is_that_one_alone` |
| MC-441 | `host/automation/mod.rs:660` `retry_preview`, `:988` `started` | `web/shell/ReportBox.tsx:605`, `web/shell/BotHome.tsx:474`, 휴대폰 `mobile/src/components/bots.tsx:367`이 미리보기를 먼저 부른다 | `a_rerun_tells_what_changed_and_what_blocks_it` |
| MC-442 | `web/shell/botHomeRules.ts:311` `runPhase`, `:338` `nowCards` | `host/bot_home.rs:86` `mark_queued`, `:76` `chosen`, `host/phone_bots.rs:449` `run_phase` | `a_run_s_phase_is_the_desktop_s`, `botHomeNow.test.ts` |
| MC-443 | `host/bot_report.rs:696` `newest_of`, `:704` `digest` | `host/phone_bots.rs:139` `onComputer` | `a_result_counted_again_after_fifty_others_is_still_the_newest` |
| MC-444 | `host/send_dedupe.rs:78` `Sends::claim` | `host/phone.rs:673` `submit_once`, `host/bot.rs:820` 꺼낸 대기 요청, `mobile/src/lib/send.ts:97` `SendIds` | `the_same_send_twice_at_once_runs_once_and_both_get_its_answer` |
| MC-445 | `core/automation/checks.rs:73` `of_answer`, `:240` `already_covered` | `host/automation/mod.rs:863,873` 스케줄러, `:138` `Job::is_run`, `host/automation/web.rs:328` 빈 페이지, `host/bot_home.rs:49` `"checks"` | `an_empty_answer_is_no_answer_and_only_a_said_nothing_is_nothing_new` |
| MC-446 | `core/automation/web_watch.rs:1129` `fresh_lines`, `:1102` `matching_lines_first`, `host/bot_once.rs:271` `start` | `host/bot.rs:36` → `bot_once::propose` | `what_the_card_says_is_what_is_registered` |
| MC-447 | `core/automation/once.rs:835` `arrive`, `host/bot_once.rs:368` `arrived`, `host/automation/folder.rs:346` 대화 없이 감시 계속 | `host/automation/triggers.rs:218`, `web/pane/PaneView.tsx:166` | `the_same_notice_is_one_result_and_a_gone_chat_keeps_it_in_the_reports` |
| MC-448 | `core/bot_memory.rs` `Notes::told`, `APPLIED_BYTES` | `host/bot_memory.rs:203`(실제 전달)와 `:581`(미리보기)이 같은 `told`를 쓴다 | `chosen_notes_are_told_first_and_never_crowded_out` |

### 핵심 코드 발췌 (MC-444~448, 커밋 `dcb777b19` 기준. `/* … */`는 줄인 부분)

MC-444: 같은 전송 번호는 첫 실행의 답을 기다리거나 되받고, 새로 실행하지 않는다 (`host/send_dedupe.rs:78`).

```rust
match self.slots.get_mut(&key) {
    Some(Slot::Running { words: was, .. } | Slot::Done { words: was, .. }) if *was != words => Claim::Conflict,
    Some(Slot::Running { waiters, .. }) => { /* 첫 실행의 답을 기다린다 */ Claim::Wait(told) }
    Some(Slot::Done { answer, .. }) => Claim::Repeat(answer.clone()),
    None => { self.slots.insert(key, Slot::Running { words, waiters: vec![] }); Claim::First }
}
```

MC-445: 빈 답은 "답 없음"이고, 봇이 `NO_REPLY`로 끝낸 답만 "새 소식 없음"이다. 끝나지 않았거나 이미 그 시각을 처리한 이전 실행이 있으면 따라잡기를 하지 않는다 (`core/automation/checks.rs:73,240`).

```rust
if text.is_empty() { return CheckKind::NoAnswer; }
if said_nothing { CheckKind::NothingNew } else { CheckKind::Found }
// already_covered
if !previous.state.finished() { return true; }
previous.scheduled_for.as_deref().and_then(parse).is_some_and(|handled| handled >= at)
```

MC-446: 처음 본 줄을 기준으로 삼고, 그 뒤 새로 생긴 줄만 돌려준다. 등록 뒤 실제 등록 내용이 카드와 다르면 지우고 실패한다 (`web_watch.rs:1129`, `bot_once.rs:313`).

```rust
if !before.contains(hash.as_str()) { fresh.push(line); }
// start
if registered.as_ref() != Some(&draft.terms()) {
    crate::automation::remove_own(host, &job.workspace, true, job.name());
    return Err(l.get("botOnce.error.mismatch"));
}
```

MC-447: 같은 결과는 한 번만 전달하고, 원래 대화가 없으면 같은 봇의 보고함에 둔다 (`host/bot_once.rs:368`).

```rust
match arrival {
    Arrival::ToChat => None,                                   // 원래 대화에서 실행된다
    Arrival::Duplicate => Some(l.get("botOnce.skip.duplicate")), // 같은 공지는 건너뛴다
    Arrival::Closed => Some(l.get("botOnce.skip.closed")),
    Arrival::ToReports => { keep_in_reports(host, &record, job, &title, url.as_deref()); /* ... */ }
}
```

MC-448: 고른 메모가 먼저 들어가고, 미리보기와 실제 전달이 같은 함수를 쓴다 (`core/bot_memory.rs` `told`, `host/bot_memory.rs:203,581`).

```rust
for note in self.0.iter().filter(|n| applied(n)) { /* 고른 메모를 먼저, 한도 안에서 통째로 */ }
// host: 전달  read(host, pane, |n| n.for_prompt_keeping(&|note| refs.applies(note)))
// host: 미리보기  "sent": all.told(&|n| refs.applies(n))
```

아래는 일감마다 체크리스트 항목별 상세다.

## MC-439 다른 작업의 같은 결과를 따로 보관하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 같은 내용이라도 다른 작업·다른 실행의 보고는 합치지 않는다 | `host/bot_report.rs` `same_run`(268행). `repeats`는 같은 기록일 때만 묶는다 | `bot_report` `two_jobs_saying_the_same_stay_two_reports_each_with_its_own_rerun` |
| 다시 실행은 그 카드의 작업만 실행한다 | `host/bot_report.rs` `rerun_record`(750행). 기록의 작업 이름이 카드와 다르면 `bot.report.rerunMismatch`로 거절한다 | `a_rerun_fires_the_card_s_own_job_or_says_why_it_cannot` |
| 같은 이름의 다른 종류 작업을 고르지 않는다 | `core/automation/engine.rs` `retry_target`(234행). `kind`까지 비교한다 | `a_retry_never_fires_another_kind_of_job_with_the_same_name` |
| 화면에서만 묶어 보여 준다 | `web/shell/reportRules.ts` `foldSameResults`(163행), `web/shell/ReportBox.tsx` `SameResultsLine`(185행) | `web/shell/reportSameResults.test.ts`, `reportSameResultsView.test.ts` |

## MC-440 기다리는 일 중 고른 한 건만 취소하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 같은 문구의 직접 요청과 예약이 섞여도 고른 한 건만 빠진다 | 대기열 항목 번호로 기억한다. `host/automation/fire.rs` `drop_queued`(433행), `STARTING_ITEM`(401행). `host/composer.rs` 623행이 어느 항목이 시작되는지 알린다 | `automation::fire` `taking_out_one_of_two_same_requests_is_that_one_alone`, `a_queue_start_is_the_record_whose_item_it_is` |
| 이번만 건너뛰기: 다음 예약 한 번만, 되돌리기 가능, 재시작 후에도 유지 | `host/automation/mod.rs` `skip_once`(730행), `skipped_once`(716행). 스케줄러 분기는 `state.skipOnce`에 저장한다. 화면은 `web/shell/BotHome.tsx` `bot-home-skip`·`bot-home-skip-confirm`·`bot-home-skip-undo` | `skip_once_tests` `a_skipped_fire_is_that_one_alone`, `a_mark_for_a_fire_gone_by_skips_nothing_later`. `web/shell/botHomeSkipCancel.test.ts` |
| 이 요청 취소. 취소 직전에 시작됐으면 취소됐다고 하지 않는다 | `host/automation/mod.rs` `cancel_waiting`(751행). 이미 시작됐으면 `botHome.cancel.started`. 호스트 메서드는 `host/bot_home.rs` `botHomeCancelWaiting`, 화면은 `BotHome.tsx` `bot-home-now-cancel` | `botHomeSkipCancel.test.ts` |
| 번호를 못 찾으면 다른 항목을 대신 고르지 않는다 | `skip_once`는 다음 실행 시각이 다르면 `botHome.skipOnce.gone`. `cancel_waiting`은 그 봇의 기록인지 `is_of`로 확인한다 | 위와 같음 |

## MC-441 다시 실행 전에 대상과 달라진 조건 확인하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 실행할 때의 작업 버전만 보관한다(원본·비밀은 저장하지 않음) | `host/automation/mod.rs` `job_version`(602행): 작업 명세와 폴더의 sha256 앞 12자리. `state.runVersions`에 기록마다 저장한다 | `retry_preview_tests` `a_rerun_tells_what_changed_and_what_blocks_it` |
| 바뀐 점·막는 이유를 누르기 전에 보여 준다 | `host/automation/mod.rs` `retry_preview`(629행), `retry_changes`(695행): 작업 변경, 버전 모름, 창 없음, 폴더 없음 | 위와 같음 |
| 확인한 뒤에만 실행한다 | `web/shell/ReportBox.tsx`가 `botReportRerunPreview`(605행)를 먼저 부르고, `RerunConfirm`에서 확인해야 `botReportRerun`을 부른다 | `web/shell/rerunConfirm.test.ts` |
| 다시 실행할 때 예산·잠듦·모두 멈춤을 다시 확인한다 | `host/automation/mod.rs` `started`(947행). 시작하지 못하면 성공 대신 이유를 돌려준다 | `started_tests` `a_run_asked_for_is_a_success_only_when_it_started` |

## MC-442 봇 홈에서 지금 상황과 다음 행동 바로 알기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 접수·순서 대기·진행 중·내 확인 필요·완료·시작 실패·진행 중 실패·중지를 구분한다 | `web/shell/botHomeRules.ts` `runPhase`(306행), `nowCards`(333행). 호스트 `host/bot_home.rs` `mark_queued`(84행) | `web/shell/botHomeNow.test.ts`, `bot_home` `a_run_waiting_in_its_queue_is_marked_queued` |
| 예산 초과·시작 실패를 성공으로 알리지 않는다 | `host/automation/mod.rs` `started`(947행) | `started_tests` |
| 휴대폰도 같은 문구 | `host/phone_bots.rs` `run_phase`(443행)가 `phase`를 보낸다. `mobile/src/lib/bots.ts` `runWord`, `mobile/app/host/[hostId]/bot/[botId].tsx` | `mc442_phase_tests` `a_run_s_phase_is_the_desktop_s`, `mobile/src/__tests__/bot-run-phase.test.ts` |
| 고칠 수 있는 예문. 눌러도 보내지 않는다 | `web/shell/BotHome.tsx` `bot-home-examples`(176행), `onExample`은 입력창만 채운다 | `botHomeNow.test.ts` |

## MC-443 휴대폰에서 방금 받은 결과와 원문 바로 열기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 다른 보고 50개 뒤에 같은 결과가 와도 최신에 보인다. 늦게 온 비용·시간도 반영한다 | `host/bot_report.rs` `newest_of`(696행): 범위를 거른 뒤 시각순으로 정렬하고 자른다. `digest`(704행)는 모든 보고를 해시한다 | `bot_report` `mc443_tests` `a_result_counted_again_after_fifty_others_is_still_the_newest`, `the_newest_are_ordered_by_activity_not_by_place`, `the_scope_is_applied_before_the_limit`, `a_late_cost_or_time_moves_the_digest` |
| 제목 있는 링크와 맨 주소가 모두 열리고 중복되지 않는다 | `host/bot_report.rs` `from_answer`(169행) | `titled_and_bare_links_both_open_and_none_twice`, `at_most_three_links_in_their_order` |
| 컴퓨터에서만 열리는 결과는 그렇다고 알린다 | `host/phone_bots.rs` `onComputer`(139행), `mobile/src/components/bots.tsx` 434행 | `phone_bots` `mc443_tests` `an_item_only_the_computer_opens_says_so_without_its_path`, `the_phone_gets_its_own_bots_newest_activity_first` |
| 휴대폰 목록은 활동 시각순, 새 보고 표시 | `mobile/src/lib/bot-report-view.ts` | `mobile/src/__tests__/bot-report-view.test.ts` |

## MC-444 연결이 끊겨도 같은 부탁이 두 번 실행되지 않게

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 같은 전송을 동시에·늦게 다시 보내도 실행은 한 번. 같은 문구의 새 일은 따로 | `host/send_dedupe.rs` `Sends::claim`(78행). 휴대폰 경로는 `host/phone.rs` `submit_once`(669행) | `send_dedupe` `the_same_send_twice_at_once_runs_once_and_both_get_its_answer`, `a_late_retransmission_repeats_the_answer_until_it_is_forgotten`, `a_new_send_of_the_same_words_is_its_own`, `a_send_id_reused_with_other_words_is_a_conflict`, `a_refused_or_abandoned_send_may_come_again` |
| 휴대폰이 실제로 전송 번호를 붙이고, 다시 보낼 때 같은 번호를 쓴다 | `mobile/src/lib/send.ts` `SendIds`(97행). `[sessionId].tsx` 650행. 호스트가 `sendOnce`를 알릴 때만 붙인다 | `mobile/src/__tests__/send-once.test.ts`, `capability_tests` `the_host_says_it_takes_a_send_id` |
| 되보낸 전송에는 첫 실행의 번호와 `repeat`로 답한다 | `native/tauri/crates/mighty-remote/src/phone/router.rs` `mobile_submit_reply` | `mc444_reply_tests` `a_resent_submit_says_it_was_a_repeat`, `send_receipt_tests` |
| 두 요청의 답이 섞이지 않는다(봇 요청별 답) | `host/bot.rs` `ask`가 `request`를 돌려주고, `bot_answer`가 `request`로 그 답을 고른다(`pick_request` 775행). 대기열에서 시작된 요청은 `host/composer.rs` 634행 `item_started` | `bot.rs` `request_tests` `the_answer_stays_the_requests_own_when_the_next_request_comes`, `two_requests_of_the_same_words_each_get_their_own_answer`, `a_queued_request_is_never_guessed_onto_another_answer`, `only_the_asker_reads_its_request` |

## MC-445 새 소식이 없던 날과 확인하지 못한 날 구분하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 새 소식 없음·접근 불가·예산 초과·멈춤·답 없음을 구분한다. 빈 답을 정상으로 보지 않는다 | `core/automation/checks.rs` `CheckKind`(27행), `of_answer`(73행) | `core` `automation::checks::tests` `an_empty_answer_is_no_answer_and_only_a_said_nothing_is_nothing_new`, `every_reason_a_look_did_not_go_through_is_its_own_kind` |
| 각 확인의 결과를 실제 기록으로 남긴다 | 스케줄러 `host/automation/mod.rs` 848행(놓침), `fire.rs`(멈춤·사전 점검·예산), `web.rs`(접근 불가·304·답 없음) | `host` `automation::checks::tests` `a_report_says_what_its_look_came_to` |
| 마지막 정상 확인과 놓친 구간을 보여 준다. 확인 기록은 보기 전용이다 | `host/bot_home.rs` `"checks"`(49행). 화면은 `web/shell/BotHome.tsx` 238행 `JobChecksView` | `the_bot_home_reads_a_job_s_looks`, `web/shell/botHomeChecks.test.ts` |
| 놓친 구간은 다음 보고에 한 번만 알린다. 횟수를 모르면 시간 범위만 | `CheckLog::take_untold`(210행), `host/bot_report.rs` `checked_report`(539행) | `a_missed_window_is_told_once_with_its_range_and_no_guessed_count`, `a_window_says_its_range_and_a_count_only_when_known` |
| 재시작 때 이전 실행을 먼저 대조해 되풀이하지 않는다 | `core/automation/checks.rs` `already_covered`(240행), 스케줄러 832행 | `a_catch_up_after_a_restart_does_not_repeat_the_previous_run` |

## MC-446 평소 말로 딱 한 번 부탁하고 시작 전에 조건 확인하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 분명한 시각은 다시 묻지 않고, "금요일 저녁"은 날짜·시간을 확인받는다 | `core/automation/once.rs` `read_when`(186행), `OnceDraft::gaps`(605행) | `core` `automation::once::tests` `a_time_said_exactly_needs_no_asking`, `a_vague_time_is_proposed_for_confirming_and_no_time_is_unknown`, `a_once_draft_asks_only_what_it_does_not_know` |
| 승인 전에는 감시하지 않는다. 취소·닫기는 아무것도 등록하지 않는다 | `host/bot.rs` 36행이 봇의 한 번짜리 웹 감시 제안을 `host/bot_once.rs` `propose`(77행)로 보내 카드로 띄운다. 등록은 `start`(267행)에서만 | `bot_once` `only_a_bot_s_own_one_time_web_wait_becomes_a_chat_draft` |
| 처음 볼 때 있던 글과 새 글을 구분한다. 옛 단어로 알리지 않는다 | `core/automation/web_watch.rs` `fresh_lines`(1113행): 처음 본 줄을 기준으로 삼고 새로 생긴 줄에만 키워드를 맞춘다 | `only_posts_added_since_the_first_look_count_and_old_words_never_do`, `a_feed_counts_only_items_after_the_first_look` |
| 로그인 필요·새 글 구분 불가면 이유를 알리고 시작을 막는다 | `core/automation/once.rs` `assess`(379행) | `a_look_tells_a_list_from_a_sign_in_or_an_empty_page`, `a_draft_card_asks_only_what_is_open_and_warns_before_the_start` |
| 화면과 실제 등록 내용이 같다. 컴퓨터가 꺼지면 늦을 수 있다고 알린다 | `start`가 등록 뒤 `OnceTerms`를 카드와 비교하고, 다르면 지우고 실패한다. 경고는 `botOnce.warn.computer`. 화면은 `web/shell/OnceRequests.tsx` | `what_the_card_says_is_what_is_registered`, `web/shell/onceRequests.test.ts` |

## MC-447 기다리는 일을 찾아 취소하고 부탁한 대화에서 답 받기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 봇 홈과 원래 대화에 같은 대기 카드. 원래 질문으로 이동 | `host/bot_home.rs` `"once"`, `web/shell/BotHome.tsx` `bot-home-once`(163행), `web/pane/PaneView.tsx` 166행 `OnceRequests` | `web/shell/onceRequests.test.ts`, `bot_once` `a_waiting_card_says_how_its_request_stands` |
| 조건 충족·취소·기한 지남·확인 못 함을 구분한다. 등록 안 된 부탁을 감시 중으로 보이지 않는다 | `core/automation/once.rs` `OnceRecord::status`(801행) | `a_request_tells_how_it_stands` |
| 같은 공지가 여러 번 와도 결과는 한 번. 하나를 취소해도 다른 부탁과 예약은 유지 | `OnceRecord::arrive`(826행)가 찾은 항목의 해시로 중복을 거른다. `host/automation/triggers.rs` 218행. 취소는 `host/bot_once.rs` `cancel`(321행)이 그 트리거만 지운다 | `the_same_notice_is_one_result_and_a_gone_chat_keeps_it_in_the_reports` |
| 원래 대화가 없으면 같은 봇의 보고함에 둔다. 다른 대화로 보내지 않는다 | `host/bot_once.rs` `arrived`(359행) | 위와 같음, `ended_requests_are_kept_a_week` |

## MC-448 새 대화에서도 지킬 취향을 직접 고르고 해제하기

| 체크리스트 | 구현 | 테스트 |
|---|---|---|
| 기존 고정 메모를 자동으로 쓰지 않는다. 봇별로 구분하고 끌 수 있다 | `core/bot_memory.rs` `applied`(고정과 별개), `host/bot_memory.rs` `apply`·`unapply`·`clearApplied`(627행) | `choosing_a_note_for_new_conversations_is_separate_from_the_pin` |
| 메모가 많아도 고른 규칙이 밀려나지 않는다. 미리보기가 실제 전달과 같다 | `core/bot_memory.rs` `told`: 고른 메모를 먼저 통째로 넣는다(고를 수 있는 양은 3KB `APPLIED_BYTES`, 전체 전달은 6KB `PROMPT_BYTES`) | `chosen_notes_are_told_first_and_never_crowded_out`, `chosen_notes_outlive_newer_notes_and_a_tidy`, `a_tidy_draft_keeps_the_chosen_notes` |
| 한도를 넘으면 저장 전에 알린다 | `web/shell/BotMemory.tsx` 136행(`check.fits`가 아니면 적용 버튼이 꺼진다) | `web/shell/botMemoryApplied.test.ts` |

## 남은 일 (이번 범위 밖)

- 휴대폰에는 한 번만 부탁하기·대기 카드·확인 기록 화면이 없다. 놓친 구간 안내는 보고 항목으로 휴대폰에 간다.
- MC-442: 예산 초과 카드에 "사용 내역 보기" 버튼이 없다.
- MC-444: 웹 원격(`web.rs`), 미러 봇, 요청별 비용은 아직이다.
- MC-441: 사라진 폴더를 그 자리에서 다시 고르지 못하고, 봇 설정에서 고르라고 안내한다.
- MC-445: 끝나지 않은 이전 실행이 놓친 예약을 기한 없이 보류한다. 지운 작업의 확인 기록이 정리되지 않는다.
- MC-446·447: 실제 앱을 띄운 통합 테스트는 없고, 순수 로직과 화면 렌더 테스트만 있다.
