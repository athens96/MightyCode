# 우리가 만든 Claude Code 스킬

Mighty Code 팀이 만든 Claude Code 스킬은 이 저장소의 플러그인 마켓플레이스 `mightycode`로 배포한다. 다른 사람이 만든 스킬과 플러그인(oh-my-claudecode, ouroboros, gstack 등)은 앱의 설정 → 도구 → 구성 요소나 플러그인 창에서 설치한다.

| 플러그인 | 스킬 | 하는 일 |
|---|---|---|
| `mighty-workflow` | `parallel-subagents` | 여러 일감을 워크트리 하위 에이전트로 병렬 구현하고, 다시 검사해 병합한 뒤 워크트리와 브랜치를 정리한다 |

## 설치

**Mighty Code 앱이 자동으로 설치한다.** 앱 번들에 마켓플레이스가 `claude-marketplace`로 들어 있다(Mac: `Contents/Resources`, Windows: exe 옆). 앱이 시작될 때 번들 플러그인의 버전이 마지막으로 설치한 버전과 다르면 다음을 순서대로 한다.

1. 마켓플레이스를 앱 데이터 폴더로 복사한다.
2. `claude plugin marketplace add`로 등록한다. 이미 등록되어 있으면 `update`한다.
3. `claude plugin install mighty-workflow@mightycode --scope user`로 설치한다. 이미 설치되어 있으면 `update`한다.

버전이 같으면 아무것도 하지 않는다. 따라서 사용자가 지운 플러그인은 다음 버전이 나올 때까지 다시 설치하지 않는다. Claude CLI가 없으면 건너뛰고, 다음에 앱을 열 때 다시 확인한다.

앱 없이 설치하려면 Claude Code에서 다음을 실행한다.

```text
/plugin marketplace add athens96/MightyCode
/plugin install mighty-workflow@mightycode
```

## 스킬 추가·수정

1. `claude-plugins/mighty-workflow/skills/<이름>/SKILL.md`를 추가하거나 고친다. 저장소마다 다른 내용(검사 명령, 경로)은 넣지 않는다. 그런 내용은 각 저장소의 `.claude/rules/checks.md` 같은 규칙 파일에 둔다.
2. `claude-plugins/mighty-workflow/.claude-plugin/plugin.json`의 `version`을 올린다. 앱은 이 버전이 바뀌었을 때만 설치·업데이트한다.
3. `claude plugin validate .`와 `claude plugin validate claude-plugins/mighty-workflow`를 실행한다.
4. 새 플러그인을 만들면 `.claude-plugin/marketplace.json`의 `plugins`에 추가한다. 앱은 마켓플레이스에 있는 모든 플러그인을 설치한다.

이 저장소에서만 쓰는 스킬(예: `release`)은 플러그인이 아닌 `.claude/skills/`에 둔다.
