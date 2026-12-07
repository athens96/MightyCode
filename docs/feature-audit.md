# Mighty Code 기능별 전체 점검 결과 (`feature-audit`)

> 루프의 에이전트(@루루)가 쓴 기록이다. 모든 항목을 사람이나 실제 앱에서 확인한 것은 아니다. 0.6.8 릴리스 때 다음은 되돌리거나 고쳤다(MC-154): 작업 폴더 안 심볼릭 링크 열기·저장, 취소한 로그인의 `busy`, 폰 전송의 `starting`, 업데이트 주소 입력 중 확인, 백그라운드 봇 세대, 실행 기록의 순서, 한국어 대화 검색의 사전 거르기, 큰 diff의 부분 스테이지, 휴대폰 페어링 중 뒤로 가기.

이 문서는 [`README.md`](../README.md)에 기술된 모든 주요 기능, 20개 Rust 크레이트(`native/tauri/crates/*`), Tauri 호스트(`native/tauri/src-tauri`), 데스크톱 웹 화면(`native/windows/web`), 모바일 앱(`mobile`), 릴레이 서버(`relay`, `relay/cloudflare`), Claude 브리지(`mods/mighty-bridge`)를 코드 단위로 하나씩 직접 점검하고 수정·검증한 사실 기록입니다.

---

## 1. README 주요 기능별 점검 현황

| 기능 영역 (`README.md`) | 점검 파일 | 발견·수정한 실제 결함 및 검증된 불변식 | 회귀 테스트 |
| --- | --- | --- | --- |
| **시작하기 · 워크스페이스 생성 · 필요한 도구** | `mighty-tools/src/setup/*`, `mighty-native/src/{surface,ui,reader,act}.rs`, `src-tauri/src/{setup,native,workspace_create}.rs` | `Surfaces::open` 중복 등록/ID 경합 수정(`surface.rs:87-108`), `DialogSurface::enabled` 빈 버튼 오허용 수정(`surface.rs:367`), `setup::request_install` D10 중복 다이얼로그 방지 `CONFIRMING` 가드 추가(`setup.rs:425-437`). 설치 허용 호스트·PowerShell 인용·심볼릭 링크 차단 건전성 확인 | `mighty-native/tests/audit_fixes.rs` (`dialog_surface_refuses_missing_primary_and_secondary_buttons`, `surfaces_open_replaces_existing_id_without_leaving_duplicates`) |
| **화면 구성 · 작업 현황** | `web/src/shell/{Shell,Chrome,BotHome,ReportBox}.tsx`, `mighty-workmap/src/summary.rs` | `Shell` 명시적 `null` `paneId` 보존, `BotHome` `data-page-overlay` 표시, 자동화 `ReportBox` 일시정지 시 실행 차단 및 `ok===true` 가드, `WorkMapSummaryStore` 손상 버전 1건 건너뛰기(`summary.rs:295`) | `native/windows/web/src/auditFixes.test.ts`, `mighty-workmap/tests/audit_fixes.rs` |
| **에이전트 창 · 입력창 · 대기열 · 슬래시 · 음성(PTT)** | `mighty-composer/src/*`, `src-tauri/src/{composer,saved_prompts,voice,ask}.rs`, `web/src/composer/{VoiceInput,voiceModel,Composer}.*` | PTT(`voiceStart` 진행 중 해제/취소) 경쟁 상태를 웹 `createVoiceController`(`voiceModel.ts:164-395`)와 호스트 `VoiceState`(`voice.rs:15-133, 462-570`) 양쪽에서 수정, 음성 코드 용어 치환 UTF-8 경계 수정(`voice.rs:194-230`), `drain_queue` 헤드 제거 시 잔여 항목 고아화 수정(`composer.rs:470-482`), `InsertPrompt` `DRAFT_LIMIT` 클램프(`composer.rs:1330`), 저장 프롬프트 직렬화(`saved_prompts.rs:154-181`), `open_file` 최종 심볼릭 링크 거부 복구(`mighty-composer/src/files.rs:59`), `AgentImageCache::evict` 상대 경로 삭제 수정(`images.rs:507`). `ask.rs` 보낼 대상 탐색·락 순서 건전성 확인 | `native/windows/web/src/auditFixes.test.ts` (`VoiceController` 3개 테스트), `src-tauri/src/audit_fixes_tests.rs` (`voice_state_defers_stop_and_cancel_arriving_during_port_start`, `voice_apply_code_term_hints_handles_utf8_case_expansion_without_panicking`), `mighty-composer/tests/audit_fixes.rs` |
| **에이전트별 지원 (Claude · Codex · Antigravity · pi · opencode · Hermes)** | `src-tauri/src/{antigravity,runs,composer}.rs`, `mighty-run/src/{plan_mode,phase_models,phase_section,providers,service,acp,pi_dialogs,antigravity/*,parser/*}.rs`, `mighty-history/src/{codex_sessions,antigravity,pi,acp}.rs`, `mighty-graph/src/{antigravity,tracker/*}.rs` | **Claude:** 실시간 `task_notification` XML 인젝션 제거(`tracker/claude.rs`, `tracker/notices.rs`). **Codex:** `ultra` 사고 강도 전 경로 지원(`phase_models.rs`, `phase_section.rs:525`, `providers.rs`, `normalize.rs`, `validation.rs`), 롤아웃 `maximum_line_bytes` off-by-one 수정(`codex_sessions.rs:809`). **Antigravity(`gemini`):** 리스 저장 실패 롤백 시 `created` 항목 잔존으로 `agy`의 `settings.json`을 삭제하던 결함 수정(`leases.rs:429-444, 916-955`), `antigravity::answer` `AnswerGuard`/`StartingGuard` RAII 가드 및 원자적 `starting` 점유(`src-tauri/src/antigravity.rs:159-275`), `plan_mode::apply`의 `todos` 폐기 수정(`plan_mode.rs:314`). **pi:** `parser/pi.rs`, `pi_dialogs.rs`, `permissions.rs`, `usage.rs`, `manager.rs`, `mighty-history/src/pi.rs` 점검 완료 — 타임아웃 클램프·선택 검증·유휴 종료 조건 이상 없음. **opencode(ACP) · Hermes(ACP):** `plan_mode::apply`가 `opencode`·`hermes`의 ACP `plan` `"todos"` 이벤트를 버리던 결함 수정(`plan_mode.rs:314`); `AcpChannel::deliver` 재진입 가드·깊이 64 JSON 상한·`hermes_resume` fail-closed·Windows 샌드박스 거부 건전성 확인 | `mighty-run/tests/audit_fixes.rs` (`codex_ultra_effort_supported_in_registered_models_and_phase_settings`, `plan_mode_apply_retains_todos_for_antigravity_opencode_and_hermes`, `antigravity_lease_rollback_clears_newly_created_markers_on_save_failure`, `phase_section_codex_registration_form_includes_ultra_effort`), `mighty-history/tests/audit_fixes.rs`, `mighty-graph/tests/audit_fixes.rs` |
| **마이티 보기 · 그래프 · 타임라인 · 체크포인트** | `mighty-graph/src/*`, `src-tauri/src/mighty.rs`, `mighty-run/src/checkpoints.rs`, `web/src/mighty/{share,Timeline,Diagram,*}.*` | `shareRun`/`shareAgent`의 `steps`·`checkpoints`·`background`·`figures`·`noticeReply` 누락 수정(`share.ts:26-58`), `Timeline`의 `shownRuns` 인덱스 일치 및 `main` 행 펼침 수정(`Timeline.tsx:101, 190`), 워크트리 결과 파일/이미지 경로 반영(`mighty.rs:48-52`), SSH 워크스페이스 체크포인트 폴더 차단(`checkpoints.rs`) | `native/windows/web/src/auditFixes.test.ts`, `mighty-graph/tests/audit_fixes.rs`, `mighty-run/tests/audit_fixes.rs` |
| **스타일과 계획 (오로보로스 · 클러드 플랜)** | `mighty-styles/src/*`, `src-tauri/src/{styles,ouroboros,status_line}.rs` | 고정 계약(`mighty-style-engine-v8`) 파일 무변경 유지. `StyleChangeWatcher::drop`의 2초 비인터럽트 슬립을 `Condvar` 즉시 깨우기로 교체(`watcher.rs:73-185`) 및 루트 경로 `touches` 수정. `styles::register_file` 승인 전 중복 ID 검사 및 `decide` 실패 시 고아 파일 삭제(`src-tauri/src/styles.rs:1447-1495`). Ouroboros 루프백 전용 전송·매니페스트 디코더 건전성 확인 | `mighty-styles/tests/audit_fixes.rs`, `bash scripts/check-style-freeze.sh` |
| **마이티 오케스트레이션 (워크트리 · 병합 · 비교)** | `mighty-delegation/src/*`, `src-tauri/src/{delegation,worktree_lifecycle,worktree_cleanup,worktree_hunks,pane_worktree}.rs` | SSH 워크스페이스에서 위임/워크트리 호스트 차단(`mighty-delegation/src/app.rs:495, 562, 577, 926`), 로컬 워크트리 해제 경로 검증(`worktree_lifecycle.rs`, `delegation.rs`), 루프 2회 연속 타임아웃 판정 수정(`loops.rs:1642`), MCP 터미널 null arguments 처리(`mcp/terminal.rs:257`) | `mighty-delegation/tests/audit_fixes.rs` |
| **승인 · 질문 · Antigravity 거절 카드 · 터미널 프롬프트 · 로그인 복구 · 주의/알림** | `src-tauri/src/{cards,antigravity,attention,notifications,accounts,sign_in_pane,ask,panes,host}.rs`, `web/src/cards/{Cards,PlanDocument,keys,plan,questionnaire,terminalPrompt,types}.*`, `mighty-composer/src/cards.rs`, `mighty-accounts/src/*` | **승인·질문·계획 카드:** `cards.rs::current`(`cards.rs:22-25`), `panes.rs:246`, `mighty.rs:141`의 `styled = false` 하드코딩 수정(스타일 창에서 `AskUserQuestion` 카드 교착 해소). **Antigravity 카드:** `antigravity::answer` RAII 가드 및 원자적 `starting` 점유(`antigravity.rs:159-275`). **터미널 프롬프트 카드:** `TerminalPrompt` 중복 제출 락(`sendingRef`), 빈 카드 시 에러 배너 자동 해제, 초기 `cards` fetch 취소·최신 푸시 보호(`Cards.tsx:28-55, 608-660`). **주의·알림:** `attention.rs:123` `looked_at` 시 레이트 리밋 조기 소비 수정, 헤드리스(`--server`) 모드 `attention::sync_snapshot` 동기화 추가(`attention.rs:190-225`, `host.rs:800-820`), `notifications.rs` 완료 알림 중복 차단·검증 모드 격리 확인. **로그인 복구:** `accounts.rs:536-552` `busy` 오삭제 경합 및 `await_terminal_sign_in` 경합 수정(`accounts.rs:979-998`), 빈 `CLAUDE_CONFIG_DIR=""` macOS 키체인 조회 수정(`mighty-accounts/src/usage.rs:549`) | `src-tauri/src/audit_fixes_tests.rs` (`styled_card_requests_prioritizes_question_before_approval`), `native/windows/web/src/auditFixes.test.ts` (`Cards` 가드 검증), `mighty-accounts/tests/audit_fixes.rs` |
| **터미널 · 파일 창 · Git 워크벤치** | `mighty-terminal/src/*`, `mighty-files/src/*`, `src-tauri/src/{terminal,surface_terminal,files,delta,review,git_workbench,repo_tasks,workspace_mcp}.rs`, `web/src/{panes/terminal,git}/*` | `TerminalPane::observe_exit` 재시작 후 출력 정지 TOCTOU 수정(`mighty-terminal/src/pane.rs:795`), `watch_prompts` 누락 웨이크업 수정(`src-tauri/src/terminal.rs:751-790`), 백그라운드 닫힌 xterm 누수 정리(`entries.ts:27-38`, `Shell.tsx:159-163`), `mighty-files` 내부 심볼릭 링크 우회 차단(`revert.rs:589`, `edit.rs:59, 96`), 파일 경로 `tree.expanded` 오삽입 수정(`files.rs:315, 1445`), SSH `filesPreview` 블로킹 격리(`files.rs:949`), `imageAction` 워크트리 경로 반영(`files.rs:1400`), 잘린 hunk 스테이징 차단(`GitWorkbenchPanel.tsx`), Git 호스팅 호스트명 파싱 및 `OutputRing` 4096B 유지, worktree `.git` 차단 | `mighty-files/tests/audit_fixes.rs`, `src-tauri/src/audit_fixes_tests.rs`, `native/windows/web/src/auditFixes.test.ts` |
| **설정 — 일반 (`general`)** | `src-tauri/src/settings/{mod,general,background}.rs`, `loops.rs`, `daemon/mod.rs`, `frame.rs`, `editor.rs`, `status_line.rs`, `server/{mod,login}.rs` | 읽기 전용/검증 모드에서 루프 스위치 토글 시 `loops.json` 디스크 쓰기 차단(`loops.rs:73`), `daemon::stop` 세대 증가로 재연결 경합 방지(`daemon/mod.rs:393`). 테마·언어·사이드바·상태 줄·외부 편집기·로그인 항목 쓰기 가드 확인 | `cargo test -p mightycode` |
| **설정 — 모델 (`models`)** | `src-tauri/src/settings/models.rs`, `models.rs`, `mighty-run/src/{phase_section,phase_models,phase_routing}.rs` | Codex 커스텀 모델 등록 UI에 `"ultra"` 사고 강도 노출 및 정렬 수정(`phase_section.rs:525`, `settings/models.rs:419`). 외부 도구 파일 쓰기 `may_change_machine` 가드·별칭 해석 확인 | `mighty-run/tests/audit_fixes.rs` (`phase_section_codex_registration_form_includes_ultra_effort`) |
| **설정 — 스타일 (`styles`)** | `src-tauri/src/settings/styles.rs`, `styles.rs` | `SHOWN` 캐시에 활성 워크스페이스 키 추가 및 `again` 재스캔 병합 + `ScanGuard` Drop 가드(`settings/styles.rs:18-170`), 등록 시 승인 전 중복 검사·실패 시 고아 파일 정리(`styles.rs:1447-1495`) | `cargo test -p mightycode` |
| **설정 — 구성 요소 (`tools`)** | `src-tauri/src/settings/tools.rs`, `setup.rs`, `accounts.rs`, `updates.rs`, `mighty-tools/src/{status_line/*,toolkit/*,setup/*}.rs` | 도구 모음 설치 `Running::try_start`를 계획/D7 확인 전으로 이동해 중복 다이얼로그·동시 실행 차단(`settings/tools.rs:237-305`), CLI 계정 `TabActions::then` 중복 클릭 거부·`WorkingGuard` Drop 가드·행 메시지 오류 표시(`accounts.rs:1162-1186`), `setup::request_install` `CONFIRMING` 가드(`setup.rs:425-437`). 상태 줄 ANSI 비-SGR CSI 파싱(`ansi.rs:148`), 디바운스 최신 컨텍스트 유지(`refresher.rs:156`), 정규 파일 4 MiB 읽기(`config.rs:106`) 수정 | `mighty-tools/tests/audit_fixes.rs`, `cargo test -p mightycode` |
| **설정 — 원격 연결 (`remote`)** | `src-tauri/src/settings/{remote,mobile,mobile_direct,ssh}.rs`, `remote.rs`, `mobile.rs`, `direct.rs`, `ssh/{mod,server}.rs` | `remember_sharing`에서 `< 43137` 커스텀 포트가 `43137`로 덮어써지던 버그 수정(`remote.rs:505`), 페어링 `asking` 플래그를 `remote::action` 내부 `AskingGuard`로 이동(`settings/remote.rs:735-745`), 읽기 전용 모드에서 직접 연결 제어 비활성화(`mobile_direct.rs:25, 41-53`), SSH 머신 행 `.keyed()` 적용(`settings/ssh.rs:61-95`). `direct.rs`의 `Busy` 가드·`WRITES` 직렬화·포트 범위 검증 이상 없음 확인 | `mighty-remote/tests/audit_fixes.rs`, `cargo test -p mightycode` |
| **설정 — Mighty Pet과 알림 (`companion` · 자동화 · 웹훅)** | `src-tauri/src/settings/{companion,automation,jobs}.rs`, `companion.rs`, `notifications.rs`, `attention.rs`, `control/webhooks.rs`, `mighty-companion/src/*` | `jobs.rs` 편집 시 비활성 상태(`enabled`) 보존, 상시 트리거 빈 기본값 폴백, 워크스페이스 전환 시 편집 폼 초기화, 수정/프리셋 시 펼침 강제, 포트 저장/토글/삭제 `host.writes()` 가드(`settings/jobs.rs:78-850`). `settings/companion.rs` 미리보기 ID 일치 검증 및 가져오기 성공 시 오류/미리보기 캐시 초기화(`settings/companion.rs:39-60, 171-180`), `companion::reload` 종료 후 부활·창 누수 차단(`companion.rs:360-378`), `webhooks.rs` `add`/`remove` 키체인 쓰기 `MUTATING` 직렬화(`webhooks.rs:276-305`) | `cargo test -p mighty-companion -p mightycode` |
| **설정 — 앱 정보 (`about` · 업데이트 · 진단)** | `src-tauri/src/settings/{about,app_update}.rs`, `app_update.rs`, `diagnostics/mod.rs`, `mighty-updates/src/*` | `diagnostics::export` 저장 대화상자 전 원자적 `running` 선점 + `ExportGuard`(`diagnostics/mod.rs:97-135`), 매니페스트 URL 입력 시 자동 업데이트 루프 깨우기(`settings/app_update.rs:143`, `app_update.rs:1087-1096`), Windows 스테이징 fail-closed 검증(`stage.rs:115-210`, `app_update.rs:725-744`), Claude 플러그인 스냅샷 패닉 교착 방지(`plugins/claude.rs:151-212`) | `mighty-updates/tests/audit_fixes.rs`, `src-tauri/src/audit_fixes_tests.rs` |
| **자동화 · 봇 · 루프 · 공유 메모리 · MCP · 트래커 · 사용량** | `mighty-core/src/automation/*`, `src-tauri/src/{automation/*,bot,bot_report,shared_memory,trackers/*,workspace_mcp,usage_report}.rs`, `web/src/loops/*` | 자동화 실행 기록 id 추적·대기/실행 분리(`automation/fire.rs:479-539`), 공유 메모리 삭제(tombstone) 원격 캐시 부활 차단(`shared_memory.rs:277-309`), GitHub 이슈 번호 CLI 플래그 인젝션 차단(`trackers/github.rs`), Jira ADF 마크다운 괄호/빈 링크 수정(`trackers/adf.rs`), 사용량 일일 예산 `f64::INFINITY` 오버플로 차단 및 동시 저장 직렬화(`usage_report.rs:20-45, 165-175`), 루프 에이전트 폴백(`LoopCreateSheet.tsx`) | `mighty-core/tests/audit_fixes.rs`, `src-tauri/src/audit_fixes_tests.rs`, `native/windows/web/src/auditFixes.test.ts` |
| **대화 기록 · 검색 · 세션 이어가기** | `mighty-history/src/*`, `src-tauri/src/{history,conversation_search,retention_gc}.rs` | `\uXXXX` 비ASCII 검색 누락 수정(`conversation_search.rs:155`), `CodexSessionWatcher` `maximum_line_bytes` 정확 경계 off-by-one 수정(`codex_sessions.rs:809`), 세션 재개 목록 `all` 토글 역전 경합 수정(`src-tauri/src/history.rs:368-382`). 읽기 전용 SQLite·심볼릭 링크 차단 건전성 확인 | `mighty-history/tests/audit_fixes.rs` |
| **원격 연결 · 휴대폰 원격 · 릴레이 · 모드 브리지** | `mighty-remote/src/*`, `mobile/`, `relay/`, `relay/cloudflare/`, `mods/mighty-bridge/` | 모바일 페어링 중복 실행/이탈 중단(`mobile/app/pair.tsx:57-139`), 모바일 전송/클라이언트/봇 폴러/WorkMap 수정, 원격 릴레이 토큰 승격 시 메모리 키 동기화·푸시 유니코드 절단·Codex `ultra` 검증(`mighty-remote`), Node 릴레이 잘못된 upgrade URL 거절(`relay/src/server.ts:81-87`), Cloudflare FCM 키 import 실패 캐시 오염 제거(`relay/cloudflare/src/fcm.ts:15-33`), 브리지 빈 모델 문자열 폴백(`mods/mighty-bridge/hooks/register.ts`) | `mighty-remote/tests/audit_fixes.rs`, `mobile/src/__tests__/audit-fixes.test.ts`, `relay/test/upgrade-url.test.ts`, `relay/cloudflare/test/fcm-audit.test.ts`, `mods/mighty-bridge/tests/audit-fixes.test.ts` |

---

## 2. 전체 20개 Rust 크레이트 점검 상세

1. **`mighty-accounts`** (`src/{accounts,bedrock,login,terminal,usage,view}.rs`, `usage/{probes,reset,presentation}.rs`):
   - 수정: `usage.rs:549` 빈 `CLAUDE_CONFIG_DIR=""` 필터 추가로 macOS 키체인 조회 복구.
   - 검증 불변식: OAuth 토큰 비저장·SSRF 호스트/경로 제한·UTF-8 경계 파싱·Bedrock 설정 원자적 교체.
   - 테스트: `mighty-accounts/tests/audit_fixes.rs` (`empty_claude_config_dir_does_not_break_keychain_lookup`).
2. **`mighty-cli`** (`src/lib.rs`, `src/main.rs`):
   - 수정: `src/lib.rs:38` `route()`가 `--profile=<name>` 인라인 형식도 `Route::Cli`로 라우팅하도록 수정(호스트 `shell_command.rs`와 일치).
   - 테스트: `mighty-cli/tests/audit_fixes.rs` (`route_recognizes_inline_profile_flag_as_cli`), `src-tauri/src/audit_fixes_tests.rs` (`shell_command_script_routes_inline_profile_flag_to_cli`).
3. **`mighty-companion`** (`src/{animation,bubble,card,carousel,follow,layout,pet,plan,prefs,progress,scene}.rs`):
   - 검증 불변식: PNG/WebP 청크 경계 검사, 20 MiB 상한, 심볼릭/하드링크 거부, 카드 SHA-256 검증 이상 없음(크레이트 자체 변경 없음; 호스트 `companion.rs`·`settings/companion.rs` 경합·누수 수정).
4. **`mighty-composer`** (`src/{ask_targets,attachments,cards,composer,custom_model,files,html,images,menus,next_actions,pending,presentation,queue,runtime,session_info,slash,svg,text}.rs`):
   - 수정: `files.rs:59` `resolve_no_final_symlink` 적용(최종 심볼릭 링크 거부 복구), `images.rs:507` `evict()` 상대 경로 정규화로 새 이미지 오삭제 방지.
   - 검증 불변식: `SafeSvgDocument` 살균, HTML 프리뷰 격리, UTF-8 경계 슬라이싱.
   - 테스트: `mighty-composer/tests/audit_fixes.rs` (`open_file_refuses_in_workspace_final_component_symlink`, `agent_image_cache_evict_preserves_newly_stored_image_for_relative_directory`).
5. **`mighty-core`** (`src/{automation/{action,engine},normalize,workspace_files}.rs` 외):
   - 수정: `automation/action.rs:28-30` 잘못된 `{{` 뒤 정상 플레이스홀더 스킵 방지, `automation/engine.rs:138-190` 레코드 id 기준 `blocked_record`/`resumed_record`/`finish_record` 추가, `normalize.rs:1828-1840` Codex `ultra` 사고 강도 유지, `workspace_files.rs:203-234` `resolve_no_final_symlink` 추가.
   - 테스트: `mighty-core/tests/audit_fixes.rs`.
6. **`mighty-delegation`** (`src/{app,loops,mcp/terminal}.rs` 외):
   - 수정: `app.rs:495, 562, 577, 926` SSH 워크스페이스에서 위임/로컬 워크트리 호스트 제외, `loops.rs:1642` 두 번 모두 타임아웃일 때만 `timed_out_twice` 설정, `mcp/terminal.rs:257-261` `arguments: null`/생략 시 빈 객체로 검증.
   - 테스트: `mighty-delegation/tests/audit_fixes.rs`.
7. **`mighty-files`** (`src/{changes,classify,diff,edit,frames,hunks,listing,model,pane,patch,preview,raster,reference,remote_review,revert,source,tree,utf16}.rs`):
   - 수정: `revert.rs:589`, `edit.rs:59, 96` `resolve_no_final_symlink` 적용(워크스페이스 내부 심볼릭 링크 대상 덮어쓰기/휴지통 이동 차단).
   - 검증 불변식: SVG/비트맵 픽셀·메모리 상한, `mightyhtml://` CSP 격리, bounded Myers diff.
   - 테스트: `mighty-files/tests/audit_fixes.rs` (`revert_and_edit_refuse_in_workspace_symlinks`).
8. **`mighty-graph`** (`src/*`, `flow/*`, `tracker/{mod,advisor,claude,codex,notices,others}.rs`, `view/{project,mobile}.rs`):
   - 수정: `tracker/claude.rs:328-350` + `tracker/notices.rs:36-260` 실시간 `task_notification` 구조체 직접 전달(XML 인젝션 제거).
   - 검증 불변식: Ouroboros 루프백 검증, 커스텀 에이전트 정의 심볼릭 링크 차단, 노드/엔트리 상한.
   - 테스트: `mighty-graph/tests/audit_fixes.rs` (`claude_monitor_task_notification_with_xml_tags_in_event_does_not_settle_task`).
9. **`mighty-history`** (`src/{acp,antigravity,backward,codex_sessions,conversation_search,files,history,pi,replay,resumable,scan,sqlite,state}.rs`):
   - 수정: `conversation_search.rs:155` `raw(term)`을 JSON 비이스케이프 ASCII로 한정(`\uXXXX` 한글/비ASCII 검색 복구), `codex_sessions.rs:809` `read - start > maximum_line` off-by-one 수정.
   - 검증 불변식: 읽기 전용 SQLite URI/바인드 파라미터, 심볼릭 링크 차단, 역방향 JSONL 리더.
   - 테스트: `mighty-history/tests/audit_fixes.rs` (`conversation_search_finds_unicode_escaped_non_ascii_terms`, `codex_session_watcher_does_not_discard_valid_line_at_exact_maximum_line_bytes`).
10. **`mighty-native`** (`src/{act,ids,kit,parity,reader,surface,tokens,ui,view}.rs`):
    - 수정: `surface.rs:87-108` `Surfaces::open` 원자적 교체·ID 경합 수정, `surface.rs:367` `DialogSurface::enabled` `is_none_or` → `is_some_and`.
    - 테스트: `mighty-native/tests/audit_fixes.rs` (`dialog_surface_refuses_missing_primary_and_secondary_buttons`, `surfaces_open_replaces_existing_id_without_leaving_duplicates`).
11. **`mighty-platform`** (`src/*`):
    - 검증 불변식: `SpeechRecognizer`, `ProcessHost`, `FileHandles`, `ClaudeCredentials`, `PetWindow`, `PathProbe` 트레이트 및 `fake` 구현 일관성 확인(결함 없음).
12. **`mighty-platform-macos`** (`src/{files,lib,speech,http,process,...}.rs`):
    - 수정: `files.rs:684-705` + `lib.rs:76` `open_url`을 넓히지 않고 `vscode://vscode-remote/...`·`cursor://vscode-remote/...`만 허용하는 `is_valid_editor_uri`/`open_editor_uri` 분리.
    - 검증 불변식: `speech.rs:574-616` 동기 `AVAudioRecorder` 시작 구간을 고려해 호스트 `voice.rs`와 웹 `voiceModel.ts`에서 PTT 시작-중지 경합 해결.
    - 테스트: `mighty-platform-macos/tests/audit_fixes.rs` (`editor_uri_validator_accepts_only_remote_ssh_vscode_and_cursor`).
13. **`mighty-platform-windows`** (전체 40개 `src/*.rs` 파일 점검; `#![cfg(windows)]` 전용 크레이트):
    - 수정:
      - `src/lib.rs:180-192`: Remote-SSH 전용 `open_editor_uri` 스킴 검증(`vscode://vscode-remote/...`, `cursor://vscode-remote/...`).
      - `src/console.rs:64-68`: Windows Terminal(`wt.exe`) 경로에서 비배치 `.exe`의 `resolved` 경로가 버려지던 버그 수정.
      - `src/pet.rs:461`: `GetMessageW(...).0 > 0`으로 변경해 오류(`-1`) 시 무한 스핀 루프 방지.
      - `src/http.rs:329-336`: `split_post`가 IPv6 `]` 뒤 비정상 꼬리(`https://[::1]evil/path`)를 무시하던 결함 수정.
      - `src/setup_files.rs:159`: `FOREIGN_WRITE`에 `FILE_DELETE_CHILD(0x0040)`, `GENERIC_ALL(0x1000_0000)`, `GENERIC_WRITE(0x4000_0000)` 추가.
      - `src/update_transport.rs:248-386`: `slot`에 요청 핸들을 넣은 직후 `cancel`/`deadline` 재검사 추가.
    - 검증 불변식: `dpapi.rs`(엔트로피·zeroize·소유자 전용 ACL), `process.rs`(`LAUNCH_GATE`·핸들/잡 격리), `pty.rs`(ConPTY 종료 드레인), `command.rs`(`batch_command_line`), `files.rs`(`GetFinalPathNameByHandleW`·`nNumberOfLinks == 1`).
    - 테스트: `mighty-platform-windows/tests/audit_fixes.rs` (`#![cfg(windows)]` — macOS 환경의 `cargo test`에서는 0개 실행되며, Windows CI에서 컴파일·실행됨).
14. **`mighty-remote`** (`src/{push/hub,remote/client/mod,remote/validation}.rs` 외):
    - 수정: `push/hub.rs` 비ASCII 문자 경계 안전 절단 및 빈 버튼/권한 페이로드 보강, `remote/client/mod.rs` 릴레이 토큰 승격 시 메모리 `current.key` 갱신(`persist_token` 분리), `remote/validation.rs:155-173` Codex `ultra` 사고 강도 허용(Claude는 거부).
    - 테스트: `mighty-remote/tests/audit_fixes.rs`.
15. **`mighty-run`** (`src/{checkpoints,daemon/owner,phase_models,phase_section,plan_mode,providers,service,antigravity/*,acp/*,parser/*,pi_dialogs}.rs` 외):
    - 수정: `checkpoints.rs` SSH 워크스페이스 로컬 체크포인트 차단, `daemon/owner.rs` 소유권 정리 보강, `phase_models.rs`·`phase_section.rs:525`·`providers.rs` Codex `ultra` 전 경로 지원, `service.rs:913-1168, 1449-1454` 첫 실행 실패/취소 시 `note_given`/`forked_from`/`resume_id` 롤백 및 steer 로그 프로바이더 보존, `antigravity/leases.rs:429-444, 916-955` `save()` 실패 롤백 시 신규 `created` 마커 정리, `plan_mode.rs:314` Antigravity(`gemini`)·`opencode`·`hermes` `"todos"` 보존.
    - 테스트: `mighty-run/tests/audit_fixes.rs` (5개 테스트).
16. **`mighty-styles`** (`src/{bundled,decoder,evaluator,files,manifest,permissions,prerequisites,presentation,projection,registry,state,trust,validator,watcher}.rs`):
    - 수정: `watcher.rs:73-185` `StyleChangeWatcher::drop` `Condvar` 즉시 깨우기 및 루트 경로 `touches` 수정.
    - 검증 불변식: `mighty-style-engine-v8` 고정 파일 무변경, 매니페스트 디코더(256 KiB·깊이 8·중복키/bidi 차단)·신뢰 저장소 건전성 확인.
    - 테스트: `mighty-styles/tests/audit_fixes.rs` (`style_change_watcher_drop_returns_promptly_for_missing_directory`, `watcher_touches_handles_filesystem_root`).
17. **`mighty-terminal`** (`src/{activity,agent,cleaner,history,pane,prompt,shell_blocks,signals,text}.rs`):
    - 수정: `pane.rs:795-798` `observe_exit`의 `flush()` 이후 `closed`/`generation` 재검증.
    - 검증 불변식: 스트리밍 UTF-8/UTF-16 경계 안전성, OSC/CSI 클리너, 시작 중 리사이즈 적용.
18. **`mighty-tools`** (`src/{editor,process,setup,status_line,toolkit,view}.rs`, `setup/*`, `status_line/*`, `toolkit/*`):
    - 수정: `status_line/ansi.rs:148` ECMA-48 CSI 종료 바이트 전체 범위(`'@'..='~'`), `status_line/refresher.rs:156` 디바운스 중 최신 컨텍스트 보존, `status_line/config.rs:106-120` 정규 파일 및 4 MiB 제한 읽기.
    - 테스트: `mighty-tools/tests/audit_fixes.rs` (`ansi_parser_handles_non_sgr_csi_final_bytes_without_eating_visible_text`).
19. **`mighty-updates`** (`src/{cli_update,paths,plugins,runner,view}.rs`, `app_update/*`, `cli_update/*`, `plugins/*`):
    - 수정: `app_update/stage.rs:115-210` `verify_staged_tree` fail-closed 강제(패키지·사이드카 모두 없을 때 `Ok(false)`), `plugins/claude.rs:151-212` 스냅샷 태스크 패닉 시 영구 교착 해제.
    - 검증 불변식: Ed25519 서명 검증, HTTPS 5홉 리다이렉트 제한, zip bomb 방어, 플러그인 직렬화.
    - 테스트: `mighty-updates/tests/audit_fixes.rs` (`verify_staged_tree_fails_closed_when_package_and_sidecar_are_missing`).
20. **`mighty-workmap`** (`src/summary.rs` 외):
    - 수정: `summary.rs:295` 손상된 버전 항목 1건 파싱 실패 시 전체 요약 맵을 버리지 않고 해당 버전만 건너뛰도록 수정.
    - 테스트: `mighty-workmap/tests/audit_fixes.rs` (`summary_store_skips_one_malformed_version_without_discarding_valid_ones`).

---

## 3. 검증 결과

- `npm test` (`mobile`) — 110 suites / 1757 tests 통과
- `npm test` (`relay`) — 통과
- `npm test` (`relay/cloudflare`) — 통과
- `npm test` (`mods/mighty-bridge/tests`) — 통과
- `npm run typecheck` 및 `npm test` (`native/windows/web`) — 105 files / 910 tests 통과
- `cargo test` (`native/tauri`) — 전체 워크스페이스 통과 (`mighty-platform-windows`는 `#![cfg(windows)]`라 macOS에서는 크레이트 셸만 컴파일·0 tests)
- `bash scripts/check-style-freeze.sh` — `mighty-style-engine-v8` 고정 파일 무변경 통과
