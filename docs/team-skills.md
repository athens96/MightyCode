# 팀 스킬셋 (Claude Code)

Mighty Code 팀이 Claude Code에서 쓰는 스킬과 플러그인을 설치하는 방법이다. 직접 만든 스킬은 이 저장소의 플러그인 마켓플레이스 `mightycode`로 배포한다. 다른 사람이 만든 것은 각 저작자가 배포하는 곳에서 설치하며, 이 저장소에 복사하지 않는다.

## 구성

| 이름 | 종류 | 출처 | 하는 일 |
|---|---|---|---|
| `mighty-workflow` | 플러그인 (우리) | 이 저장소 `claude-plugins/mighty-workflow` | `parallel-subagents`: 여러 일감을 워크트리 하위 에이전트로 병렬 구현하고, 다시 검사해 병합한 뒤 워크트리와 브랜치를 정리한다 |
| `oh-my-claudecode` | 플러그인 | `Yeachan-Heo/oh-my-claudecode` (마켓플레이스 `omc`) | 리뷰, interrogate, babysit 등 다중 에이전트 스킬 |
| `ouroboros` | 플러그인 | `Q00/ouroboros` | 인터뷰 → 명세 → 실행 → 검증 |
| `pstack` | 플러그인 | `cursor/plugins` (마켓플레이스 `cursor-plugins`) | 릴리스 PR 검토(interrogate, poteto-mode) |
| gstack | 스킬 모음 | `garrytan/gstack` (`git clone` + `./setup`) | browse, qa, review, cso 등 |

저장소에 함께 들어 있어 따로 설치하지 않아도 되는 것:
- `.claude/skills/release`: 릴리스 절차
- `.claude/agents/*`: `release-notes`, `ci-failure`
- `.claude/rules/*`: 카드 스타일(`ui-cards.md`)과 병합 전 검사(`checks.md`)

이 저장소 폴더에서 Claude Code를 열면 자동으로 읽는다.

## 설치

전부 설치한다. 이미 있는 것은 건너뛴다.

```bash
bash scripts/claude/install-skills.sh
```

- `--dry-run`: 실행할 명령만 출력한다.
- `--only mighty-workflow,gstack`: 고른 것만 설치한다.
- `--scope project`: 사용자 전체(`user`, 기본값) 대신 현재 프로젝트에만 설치한다.
- `--from-checkout`: `mightycode` 마켓플레이스를 GitHub이 아닌 이 체크아웃 폴더에서 추가한다. push 전에 시험할 때 쓴다.

저장소를 받지 않고 우리 플러그인만 설치하려면 Claude Code에서 다음을 실행한다.

```text
/plugin marketplace add athens96/MightyCode
/plugin install mighty-workflow@mightycode
```

Claude Code 2.1.275 이상에서는 한 줄로 설치한다: `/plugin install mighty-workflow --marketplace athens96/MightyCode`.

설치한 뒤에는 새 Claude Code 세션을 연다.

## 업데이트

- 우리 플러그인과 외부 플러그인: `claude plugin marketplace update` 실행 후 `claude plugin update <플러그인@마켓플레이스>`
- gstack: Claude Code에서 `/gstack-upgrade`

## 우리 스킬 추가·수정

1. `claude-plugins/mighty-workflow/skills/<이름>/SKILL.md`를 추가하거나 고친다. 저장소마다 다른 내용(검사 명령, 경로)은 넣지 않는다. 그런 내용은 각 저장소의 `.claude/rules/checks.md` 같은 규칙 파일에 둔다.
2. `claude-plugins/mighty-workflow/.claude-plugin/plugin.json`의 `version`을 올린다. 버전이 같으면 이미 설치한 사람은 업데이트를 받지 못한다.
3. `claude plugin validate .`와 `claude plugin validate claude-plugins/mighty-workflow`를 실행한다.
4. 새 플러그인을 만들면 `.claude-plugin/marketplace.json`의 `plugins`에 추가한다.

이 저장소에서만 쓰는 스킬(예: `release`)은 플러그인이 아닌 `.claude/skills/`에 둔다.
