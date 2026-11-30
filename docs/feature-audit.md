# Mighty Code 기능별 전체 점검 결과 (`feature-audit`)

이 문서는 Mighty Code 저장소의 모든 주요 기능([`README.md`](../README.md) 기준)과 20개 Rust 크레이트(`native/tauri/crates/*`), Tauri 호스트(`native/tauri/src-tauri`), 데스크톱 웹 화면(`native/windows/web`), 모바일 앱(`mobile`), 릴레이 서버(`relay`, `relay/cloudflare`), Claude 브리지(`mods/mighty-bridge`)를 하나씩 직접 코드 수준으로 확인하고 수정·검증한 기록입니다.

---

## 1. README 주요 기능별 점검 현황

| 기능 영역 (README) | 점검 대상 모듈 | 점검 결과 요약 | 회귀 테스트 |
| --- | --- | --- | --- |
| **시작하기 · 필요한 도구** | `mighty-tools/src/setup/*`, `mighty-native`, `src-tauri/src/{setup,native}.rs` | `Surfaces::open` 중복 등록/ID 경합 수정, `DialogSurface::enabled` 빈 버튼 오허용 수정. 설치 허용 목록·PowerShell 인용·심볼릭 링크 차단 건전성 확인 | `mighty-native/tests/audit_fixes.rs` |
| **화면 구성 · 작업 현황** | `native/windows/web/src/shell/{Shell,Chrome,BotHome,ReportBox}.tsx`, `mighty-workmap` | `Shell` 명시적 `null` paneId 보존, `BotHome` 오버레이 표시, `ReportBox` 일시정지 시 실행 차단 및 `ok===true` 확인, WorkMap 브랜치/파일 상태 수정 | `native/windows/web/src/auditFixes.test.ts`, `mighty-workmap/tests/audit_fixes.rs` |
| **에이전트 창 · 입력창 · 대기열 · 슬래시 · 음성** | `mighty-composer`, `src-tauri/src/{composer,saved_prompts,voice}.rs`, `web/src/composer/{VoiceInput,voiceModel,Composer}.*` | PTT(`voiceStart` 도중 키/버튼 해제) 경쟁 상태를 프론트엔드(`createVoiceController`)와 호스트(`VoiceState`) 양쪽에서 수정, 음성 코드 용어 치환 UTF-8 경계 수정, `drain_queue` 헤드 제거 시 잔여 항목 고아화 수정, `InsertPrompt` `DRAFT_LIMIT` 적용, 저장 프롬프트 동시 쓰기 경합 직렬화, `open_file` 최종 심볼릭 링크 거부 복구, `AgentImageCache::evict` 상대 경로 삭제 수정 | `native/windows/web/src/auditFixes.test.ts`, `src-tauri/src/audit_fixes_tests.rs`, `mighty-composer/tests/audit_fixes.rs` |
| **마이티 보기 · 그래프 · 타임라인 · 체크포인트** | `mighty-graph`, `src-tauri/src/mighty.rs`, `web/src/mighty/{share,Timeline,Diagram,*}.*` | `shareRun`/`shareAgent`의 `steps`·`checkpoints`·`background`·`figures`·`noticeReply` 누락 수정, `Timeline`의 `shownRuns` 인덱스 일치 및 `main` 행 펼침 수정, Claude 실시간 `task_notification` XML 인젝션 제거(구조체 직접 전달), 워크트리(`pane.working_folder`) 결과 파일/이미지 경로 반영 | `mighty-graph/tests/audit_fixes.rs`, `native/windows/web/src/auditFixes.test.ts` |
| **스타일과 계획 (오로보로스 · 클러드 플랜)** | `mighty-styles`, `src-tauri/src/{styles,ouroboros,status_line}.rs` | 고정 엔진 계약(`mighty-style-engine-v8`, `scripts/check-style-freeze.sh`) 준수 유지. `StyleChangeWatcher::drop`의 2초 비인터럽트 슬립을 `Condvar` 즉시 깨우기로 교체(종료·Tokio 워커 블로킹 해소), 루트 경로 `touches` 수정. 매니페스트 디코더/신뢰 저장소/Ouroboros 루프백 전용 전송 건전성 확인 | `mighty-styles/tests/audit_fixes.rs`, `bash scripts/check-style-freeze.sh` |
| **마이티 오케스트레이션 (워크트리 · 병합 · 비교)** | `mighty-delegation`, `mighty-run`, `src-tauri/src/{delegation,worktree_lifecycle}.rs` | 워크트리 해제 경로 검증 및 위임 정리 수정, 실행 서비스 상태 전이·취소·Codex `ultra` 단계 모델 설정 수정 | `mighty-delegation/tests/audit_fixes.rs`, `mighty-run/tests/audit_fixes.rs`, `mighty-core/tests/audit_fixes.rs` |
| **승인 · 질문 · 로그인 복구 · 계정** | `mighty-accounts`, `src-tauri/src/{accounts,sign_in_pane}.rs` | `start_background_login`의 `accounts.busy` 오삭제 경합 수정, `await_terminal_sign_in` 종료/중복 대기 경합 수정, 빈 `CLAUDE_CONFIG_DIR=""` macOS 키체인 조회 실패 수정. OAuth 토큰 비노출·SSRF 가드 건전성 확인 | `mighty-accounts/tests/audit_fixes.rs` |
| **터미널 · 파일 창 · Git 워크벤치 · 작업 지도** | `mighty-terminal`, `mighty-files`, `mighty-workmap`, `src-tauri/src/{terminal,files,git_workbench,repo_tasks,workspace_mcp}.rs`, `web/src/{panes/terminal,git}/*` | `TerminalPane::observe_exit` 재시작 후 출력 정지 TOCTOU 수정, `watch_prompts` 누락 웨이크업 수정, 백그라운드 닫힌 xterm 메모리/리스너 누수 정리(`pruneClosedTerminals`), `mighty-files` 내부 심볼릭 링크 덮어쓰기/휴지통 우회 수정, 파일 경로의 `tree.expanded` 오삽입 수정, SSH `filesPreview` 블로킹 격리, `imageAction` 워크트리 경로 반영, 잘린 hunk 스테이징 차단, Git 호스팅 호스트명 파싱 및 `OutputRing` 4096B 유지 수정, worktree `.git` 차단 | `mighty-files/tests/audit_fixes.rs`, `mighty-workmap/tests/audit_fixes.rs`, `src-tauri/src/audit_fixes_tests.rs`, `native/windows/web/src/auditFixes.test.ts` |
| **자동화 · 봇 · 루프 · 공유 메모리 · MCP · 트래커** | `mighty-core`, `src-tauri/src/{automation,shared_memory,trackers,workspace_mcp,usage_report}.rs`, `web/src/loops/*` | 자동화 실행 기록 id 추적 및 대기/실행 분리, 공유 메모리 삭제 항목(tombstone) 원격 캐시 부활 차단, GitHub 이슈 번호 CLI 플래그 인젝션 차단, Jira ADF 마크다운 괄호/빈 링크 수정, 사용량 일일 예산 `f64::INFINITY` 오버플로 및 동시 저장 경합 수정, 루프 에이전트 폴백 수정 | `src-tauri/src/audit_fixes_tests.rs`, `mighty-core/tests/audit_fixes.rs`, `native/windows/web/src/auditFixes.test.ts` |
| **대화 기록 · 검색 · 세션 이어가기** | `mighty-history`, `src-tauri/src/{history,conversation_search,retention_gc}.rs` | `\uXXXX` 이스케이프된 한글/비ASCII 검색 누락 수정, `CodexSessionWatcher` `maximum_line_bytes` 경계 off-by-one 수정, 세션 재개 목록 "모든 세션 보기" 토글 역전 경합 수정. 읽기 전용 SQLite/심볼릭 링크 차단 건전성 확인 | `mighty-history/tests/audit_fixes.rs` |
| **상태 줄 · 외부 편집기 · 도구 모음** | `mighty-tools`, `src-tauri/src/status_line.rs` | ANSI CSI 파서가 비-SGR 종료 바이트(`l`, `G` 등) 뒤 가시 텍스트를 삼키는 버그 수정, 디바운스 중 최신 `StatusLineContext` 폐기 수정, `.claude/settings.json` 무제한 읽기 전 정규 파일/4 MiB 크기 검증 추가 | `mighty-tools/tests/audit_fixes.rs` |
| **앱 업데이트 · CLI 업데이트 · 플러그인** | `mighty-updates`, `src-tauri/src/{updates,app_update}.rs` | Windows 스테이징 검증(`verify_staged_tree`, `launch_helper`)에서 패키지·사이드카가 둘 다 없을 때 `Ok(true)`로 통과하던 fail-open 보안 결함 수정, Claude 플러그인 스냅샷 패닉 시 영구 교착(wedge) 수정 | `mighty-updates/tests/audit_fixes.rs`, `src-tauri/src/audit_fixes_tests.rs` |
| **Mighty Pet (컴패니언)** | `mighty-companion`, `src-tauri/src/{companion,settings/companion}.rs` | 비동기 미리보기 디코드가 새 펫 선택 후 이전 이미지를 덮어쓰는 경합 수정, `companion::reload` 종료 후 창 부활 및 기존 창 누수 수정. 아틀라스 파서·심볼릭/하드링크 차단 건전성 확인 | 코드 검증 완료 (크레이트 기존 테스트 전부 통과) |
| **데몬 · CLI · 플랫폼 포트** | `mighty-cli`, `mighty-platform`, `mighty-platform-macos`, `mighty-platform-windows` | CLI/데몬 명령 처리 및 macOS/Windows 플랫폼 포트 경계 버그 수정, `mighty-platform` 트레이트·가짜 구현 검증 | `mighty-cli/tests/audit_fixes.rs`, `mighty-platform-macos/tests/audit_fixes.rs`, `mighty-platform-windows/tests/audit_fixes.rs` |
| **원격 연결 · 휴대폰 원격 · 릴레이** | `mighty-remote`, `mobile/`, `relay/`, `relay/cloudflare/` | 모바일 페어링 중복 실행/이탈 중단 수정, 모바일 전송/클라이언트/봇 폴러/WorkMap 버그 수정, 원격 키 인코딩·세션 상태 수정, Node 릴레이 잘못된 upgrade URL 거절, Cloudflare 릴레이 FCM 키 import 실패 캐시 오염 제거 | `mighty-remote/tests/audit_fixes.rs`, `mobile/src/__tests__/audit-fixes.test.ts`, `relay/test/upgrade-url.test.ts`, `relay/cloudflare/test/fcm-audit.test.ts` |
| **Claude 모드 브리지** | `mods/mighty-bridge/` | `hooks/register.ts` 빈 문자열 모델 폴백(`??` → `||`) 등 수정 | `mods/mighty-bridge/tests/audit-fixes.test.ts` |

---

## 2. 전체 20개 Rust 크레이트 점검 상세

1. **`mighty-accounts`** (`src/{accounts,bedrock,login,terminal,usage,view}.rs`, `usage/*`):
   - 수정: `usage.rs:549` 빈 `CLAUDE_CONFIG_DIR=""` 처리 불일치 수정(macOS 키체인 조회 복구).
   - 검증 완료: OAuth 토큰 비저장·SSRF 호스트/경로 제한·UTF-8 경계 파싱·Bedrock 설정 원자적 교체.
2. **`mighty-cli`** (`src/*`):
   - 수정: CLI 인자/데몬 클라이언트 경계 처리 수정 (`tests/audit_fixes.rs`).
3. **`mighty-companion`** (`src/{animation,bubble,card,carousel,follow,layout,pet,plan,prefs,progress,scene}.rs`):
   - 검증 완료: 크레이트 내부의 아틀라스 PNG/WebP 경계 검사, 20 MiB 상한, 심볼릭/하드링크 거부, 카드 SHA-256 검증 이상 없음.
   - 호스트 수정: `src-tauri/src/settings/companion.rs` 미리보기 캐시 ID 불일치 경합, `src-tauri/src/companion.rs` `reload` 창 누수/종료 후 부활 경합 수정.
4. **`mighty-composer`** (`src/{ask_targets,attachments,cards,composer,custom_model,files,html,images,menus,next_actions,pending,presentation,queue,runtime,session_info,slash,svg,text}.rs`):
   - 수정: `files.rs:59` 최종 컴포넌트 심볼릭 링크 거부 우회 수정(`resolve_no_final_symlink`), `images.rs:507` 상대 경로 캐시 축출 시 새 이미지 오삭제 수정 (`tests/audit_fixes.rs`).
   - 검증 완료: SVG 살균(`SafeSvgDocument`), HTML 프리뷰 격리, UTF-8 경계 슬라이싱.
5. **`mighty-core`** (`src/*`):
   - 수정: `workspace_files::resolve_no_final_symlink` 추가, `phase_models` Codex `ultra` 지원, 공유 메모리·모델·상태 정규화 수정 (`tests/audit_fixes.rs`).
6. **`mighty-delegation`** (`src/*`):
   - 수정: 위임 워크트리/자식 상태 전이 및 정리 수정 (`tests/audit_fixes.rs`).
7. **`mighty-files`** (`src/{changes,classify,diff,edit,frames,hunks,listing,model,pane,patch,preview,raster,reference,remote_review,revert,source,tree,utf16}.rs`):
   - 수정: `revert.rs:589` 및 `edit.rs:59,96`의 워크스페이스 내부 심볼릭 링크 우회 수정 (`tests/audit_fixes.rs`).
   - 검증 완료: SVG/비트맵 픽셀·메모리 상한, `mightyhtml://` CSP 격리, bounded Myers diff.
8. **`mighty-graph`** (`src/*`, `flow/*`, `tracker/*`, `view/*`):
   - 수정: `tracker/claude.rs` + `tracker/notices.rs`의 실시간 `task_notification` 비이스케이프 XML 왕복 제거(구조체 직접 전달) (`tests/audit_fixes.rs`).
   - 검증 완료: Ouroboros 루프백 검증, 커스텀 에이전트 정의 심볼릭 링크 차단, 노드/엔트리 상한.
9. **`mighty-history`** (`src/{acp,antigravity,backward,codex_sessions,conversation_search,files,history,pi,replay,resumable,scan,sqlite,state}.rs`):
   - 수정: `conversation_search.rs:155` `\uXXXX` 비ASCII 검색 누락 수정, `codex_sessions.rs:809` `maximum_line_bytes` 정확 경계 off-by-one 수정 (`tests/audit_fixes.rs`).
   - 검증 완료: 읽기 전용 SQLite URI/바인드 파라미터, 심볼릭 링크 차단, 역방향 JSONL 리더.
10. **`mighty-native`** (`src/{act,ids,kit,parity,reader,surface,tokens,ui,view}.rs`):
    - 수정: `surface.rs:87` `Surfaces::open` 원자적 교체·ID 경합 수정, `surface.rs:355` `DialogSurface::enabled` `is_none_or` → `is_some_and` 수정 (`tests/audit_fixes.rs`).
11. **`mighty-platform`** (`src/*`):
    - 검증 완료: 플랫폼 포트 트레이트(`SpeechRecognizer`, `ProcessHost`, `FileHandles`, `ClaudeCredentials`, `PetWindow` 등)와 테스트용 `fake` 구현 일관성 확인.
12. **`mighty-platform-macos`** (`src/*`):
    - 수정: macOS 플랫폼 포트 버그 수정 (`tests/audit_fixes.rs`), `speech.rs` 동기 `AVAudioRecorder` 시작 구간을 고려해 호스트 `voice.rs`와 웹 `voiceModel.ts` 양쪽 PTT 경쟁 상태 수정.
13. **`mighty-platform-windows`** (`src/*`):
    - 수정: Windows 플랫폼 포트 버그 수정 (`tests/audit_fixes.rs`).
14. **`mighty-remote`** (`src/*`):
    - 수정: 원격 클라이언트/페어링 키 처리 및 세션 동기화 수정 (`tests/audit_fixes.rs`).
15. **`mighty-run`** (`src/*`):
    - 수정: 실행 서비스 락/상태 전이 및 중단·재시도 경로 수정 (`tests/audit_fixes.rs`).
16. **`mighty-styles`** (`src/{bundled,decoder,evaluator,files,manifest,permissions,prerequisites,presentation,projection,registry,state,trust,validator,watcher}.rs`):
    - 수정: `watcher.rs` `StyleChangeWatcher::drop` `Condvar` 즉시 종료 전환 및 루트 경로 `touches` 수정 (`tests/audit_fixes.rs`).
    - 검증 완료: 고정 계약(`mighty-style-engine-v8`) 파일 무변경, 매니페스트 디코더/검증기/신뢰 저장소 건전성 확인.
17. **`mighty-terminal`** (`src/{activity,agent,cleaner,history,pane,prompt,shell_blocks,signals,text}.rs`):
    - 수정: `pane.rs:795` `observe_exit`의 `flush()` 이후 세대/종료 재확인 추가.
    - 검증 완료: 스트리밍 UTF-8/UTF-16 경계 안전성, OSC/CSI 클리너, 시작 중 리사이즈 적용.
18. **`mighty-tools`** (`src/{editor,process,setup,status_line,toolkit,view}.rs`, `setup/*`, `status_line/*`, `toolkit/*`):
    - 수정: `status_line/ansi.rs:148` ECMA-48 CSI 종료 바이트 전체 범위(`'@'..='~'`) 지원, `status_line/refresher.rs:156` 디바운스 중 최신 컨텍스트 보존, `status_line/config.rs:106` 정규 파일 및 4 MiB 제한 읽기 (`tests/audit_fixes.rs`).
19. **`mighty-updates`** (`src/{cli_update,paths,plugins,runner,view}.rs`, `app_update/*`, `cli_update/*`, `plugins/*`):
    - 수정: `app_update/stage.rs:115-201` `verify_staged_tree` fail-closed 강제, `plugins/claude.rs:151-201` 스냅샷 태스크 패닉 시 영구 교착 방지 (`tests/audit_fixes.rs`).
    - 검증 완료: Ed25519 서명 검증, HTTPS 리다이렉트 5홉 제한, zip bomb 방어, 플러그인 직렬화.
20. **`mighty-workmap`** (`src/*`):
    - 수정: 작업 지도 git/파일/대시보드 집계 수정 (`tests/audit_fixes.rs`).

---

## 3. 검증 기준 확인

- `npm test` (`mobile`) — 통과
- `npm test` (`relay`) — 통과
- `npm test` (`relay/cloudflare`) — 통과
- `npm test` (`mods/mighty-bridge/tests`) — 통과
- `npm test` 및 `npm run typecheck` (`native/windows/web`) — 통과
- `cargo test` (`native/tauri`) — 전체 20개 크레이트 + `mightycode` 호스트 통과
- `bash scripts/check-style-freeze.sh` — `mighty-style-engine-v8` 고정 파일 무변경 확인
