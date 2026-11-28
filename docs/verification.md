# 실행 창·여러 프로바이더 검증

Mac과 Windows의 Rust + Tauri 앱을 검증하는 명령이다. CI(`.github/workflows/native-tauri.yml`)가 두 플랫폼에서 같은 검사를 돌린다. 0.4의 Swift·C# 앱과 그 검사는 MC-125에서 지웠다.

| 검사 | 명령 | 범위 |
| --- | --- | --- |
| Rust 크레이트 | `cd native/tauri && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` | 상태 복사·손상 파일 보호, 모델·실행 설정 검증, 프로바이더 스트림 파싱, 실행 취소와 자식 프로세스 정리, `native/contracts`의 계약 벡터 |
| 화면(React 페이지) | `cd native/windows/web && npm ci && npm run typecheck && npm test` | Mac·Windows 창의 화면 |
| Mod 정적 검사 | 격리된 `CLAUDE_CONFIG_DIR`에서 `claude plugin validate ./mods/mighty-bridge` | Mighty bridge hook 인식. [Mods 분석](claude-mods-analysis.md) |
| Mod 형식·단위 검사 | `cd mods/mighty-bridge/tests && npm ci && npm run check` (Node 22.6 이상) | `hooks/register.ts`의 strict TypeScript 검사와 `node --test` 단위 테스트(하위 에이전트 그래프·사용량·기존 수신기 메타데이터 계약). `tests/`는 앱 번들에 복사하지 않는다. |

테스트는 사용자 워크스페이스 상태와 분리된 임시 프로필을 사용한다. CLI 로그인과 제공자 설정은 기존 환경을 사용하며 모델 요청은 보내지 않는다.

에이전트 턴이 끝난 뒤 저장소의 검증 명령을 돌리는 게이트(MC-48)는 [턴 종료 검증](turn-verification.md)에 있다.
