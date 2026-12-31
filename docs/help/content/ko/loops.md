---
title: 루프
order: 7
section: loops
---
루프는 목표와 완료 기준을 정해 두면, 기준이 모두 통과할 때까지 앱이 에이전트에게 일을 맡기고, 확인하고, 실패한 것을 다시 고치게 하는 기능입니다. 확인은 에이전트의 말이 아니라 앱이 직접 실행한 명령의 결과로 합니다. 루프는 워크스페이스에 자기 봇을 하나 만들고, 봇은 자기 git worktree와 브랜치에서 일하므로 쓰고 있는 창과 겹치지 않습니다. 통과하면 리포트를 보고 변경을 병합합니다.

> [!note]
> 루프는 기본으로 꺼져 있습니다. [켜기](#enable)를 먼저 하세요. git 저장소인 워크스페이스에서만 시작할 수 있습니다.

## 켜기 {#enable}
설정의 {{ui:settings.nav.general}} 탭 › {{ui:settings.agents.sectionTitle}} 항목에서 {{ui:loop.host.settings.toggle}} 스위치를 켭니다. 켜면 사이드바에 {{ui:loop.ui.tab}} 탭이 생기고, 에이전트 창의 {{ui:composer.send.name}} 단추 메뉴에 {{ui:loop.ui.sendMenu}} 항목이 나타납니다. 끄면 둘 다 숨겨집니다.

## 한눈에 보기 {#overview}
1. {{ui:loop.ui.tab}} 탭의 {{ui:loop.ui.startButton}} 단추를 누르거나, 에이전트 창의 보내기 메뉴에서 {{ui:loop.ui.sendMenu}} 항목을 고릅니다.
2. 목표를 적고, 무엇이 되면 끝낼지(완료 기준)를 고른 뒤 {{ui:loop.ui.create.start}} 단추를 누릅니다.
3. 루프가 봇을 만들고 worktree를 준비한 다음, 기준을 한 번 돌려 시작 상태를 기록합니다.
4. 봇이 목표를 구현하고, 턴이 끝날 때마다 앱이 기준을 실행합니다. 실패한 기준이 있으면 그 결과를 붙여 봇에게 고치기를 맡기고 다시 확인합니다.
5. 기준이 모두 통과하면 루프가 끝나고 {{ui:loop.ui.final.title}} 화면이 나옵니다. 확인한 뒤 병합합니다.

| 하고 싶은 일 | 방법 |
|---|---|
| 루프 시작 | {{ui:loop.ui.tab}} 탭의 {{ui:loop.ui.startButton}} 단추, 또는 보내기 메뉴의 {{ui:loop.ui.sendMenu}} 항목 |
| 이번 턴이 끝나면 멈추기 | {{ui:loop.ui.action.pause}} 단추 |
| 멈춘 루프 이어가기 | {{ui:loop.ui.action.resume}} 단추 |
| 지금 바로 멈추기 | {{ui:loop.ui.action.stop}} 단추 |
| 도는 루프에 참고할 말 남기기 | {{ui:loop.ui.notes.title}} 칸 |
| 결과를 원래 브랜치에 넣기 | {{ui:loop.ui.detail.merge}} 단추 |
| 결과를 버리기 | {{ui:loop.ui.action.discard}} 단추 |

## 루프 시작하기 {#start}
{{ui:loop.ui.create.title}} 시트에서 다음을 정합니다.

- **{{ui:loop.ui.create.goal}}**: 에이전트가 끝낼 일을 평소 요청하듯 적습니다.
- **완료 기준**: 모두 통과해야 끝나는 확인 명령입니다. 워크스페이스에 승인된 `.mighty.yaml` 검증이 있으면 그 명령이, 없으면 폴더에서 찾은 테스트·타입 검사·린트·빌드 명령이 제안됩니다. 테스트와 타입 검사는 처음부터 체크되어 있습니다. 쓸 것에 체크하고, 없는 것은 {{ui:loop.ui.create.addCommand}} 칸에 설명, 실행할 명령, 실행 위치를 적어 넣습니다. 실행할 수 있는 명령이 하나 이상 있어야 시작됩니다.
- **{{ui:loop.ui.create.where}}**: {{ui:loop.ui.create.workspace}}, {{ui:loop.ui.create.agent}}, {{ui:loop.ui.create.model}} 항목을 고릅니다. worktree를 만들 수 없는 폴더(git 저장소가 아니거나 브랜치가 없는 경우)에서는 루프가 시작되지 않습니다.
- **{{ui:loop.ui.create.limits}}**: {{ui:loop.ui.create.maxIterations}} 값은 1–50 사이(기본 10)이고, 닿으면 루프가 끝납니다. {{ui:loop.ui.create.maxMinutes}} 값은 1–1440 사이(기본 360)이고, 넘으면 알려만 주고 루프는 계속 돕니다.
- **{{ui:loop.ui.create.review}}**: 작업을 평가할 에이전트와, 더 나은 방향을 [제안](#directions)받을지를 고릅니다.
- **{{ui:loop.ui.create.after}}**: 기준을 통과한 뒤 더 할 일을 고릅니다([통과한 뒤](#after)).

시작을 누르면 그때의 기준이 잠깁니다. 도는 동안에는 기준을 바꿀 수 없습니다. 다만 봇이 기준이 돌지 않는 JS/TS 프로젝트(`package.json`에 `test`나 `typecheck` 스크립트가 있는 폴더)의 파일을 바꾸면, 앱이 그 폴더의 테스트·타입 검사를 기준에 스스로 더합니다(최대 4개). 이렇게 더한 기준에는 {{ui:loop.ui.criteria.area}} 표시가 붙습니다.

## 확인과 가드 {#checks}
앱은 봇의 턴이 끝날 때마다 기준의 명령을 직접 실행하고, 종료 코드가 0이면 통과로 봅니다. 테스트 명령인데 실행된 테스트가 하나도 없으면 실패입니다. 실패한 기준은 고치기를 맡기기 전에 한 번 더 돌려서, 그때 통과하면 흔들린 확인으로 표시하고 통과로 칩니다.

가드는 에이전트가 기준을 쉽게 만들어 통과하는 것을 막습니다. 테스트 파일, 테스트 실행 설정, 기준이 부르는 스크립트는 시작할 때 잠기고, 다음이 보이면 {{ui:loop.ui.guard.title}} 표시와 함께 통과로 치지 않습니다.

- {{ui:loop.ui.guard.testsRemoved}}
- {{ui:loop.ui.guard.skipAdded}}
- {{ui:loop.ui.guard.protectedChanged}}
- {{ui:loop.ui.guard.branchChanged}}

기준이 시작할 때 이미 모두 통과하면 {{ui:loop.ui.criteria.needsNewTest}} 표시가 붙습니다. 이때는 이 목표를 확인하는 새 테스트가 추가되어야 통과합니다. 목표를 확인하는 새 테스트는 언제든 추가할 수 있습니다.

가드는 기준을 쉽게 만드는 흔한 방법을 잡아내지만, 모든 방법을 잡아내지는 못합니다. 병합하기 전에 바뀐 내용을 직접 읽어 보세요.

## 진행 보기 {#progress}
{{ui:loop.ui.tab}} 탭은 루프를 {{ui:loop.ui.group.waiting}}, {{ui:loop.ui.group.running}}, {{ui:loop.ui.group.finished}} 묶음으로 보여 줍니다. 루프를 누르면 상세가 열립니다.

- **{{ui:loop.ui.progress.title}}**: 준비, 시작 검사, 작업, 확인, 판정, 개선 가운데 어느 단계인지, 지금 어떤 기준을 돌리는지, 왜 그 일을 하는지가 보입니다.
- **반복 기록**: 반복마다 보낸 요청, 에이전트의 계획과 진행, 답, 바뀐 파일, 기준별 결과가 남습니다.
- **봇 창**: {{ui:loop.ui.progress.openBot}} 단추로 봇이 일하는 창을 엽니다.

시간 경고를 넘기면 오래 돌고 있다는 표시만 나옵니다. 루프는 멈추지 않습니다.

## 멈추기와 이어가기 {#control}
- {{ui:loop.ui.action.pause}} 단추: 지금 도는 턴과 확인이 끝나면 멈춥니다.
- {{ui:loop.ui.action.resume}} 단추: 지금 폴더를 먼저 확인하고, 실패한 기준이 있으면 고치는 반복으로 이어 갑니다. 멈춘 동안 봇 창에서 직접 고친 뒤 이어 가도 됩니다.
- {{ui:loop.ui.action.stop}} 단추: 바로 멈춥니다. 그때까지의 변경은 worktree에 남습니다.

루프가 스스로 잠시 멈추는 경우도 있습니다. [개선 방향 제안](#directions)에 답을 기다릴 때, 확인 명령이 두 번 시간을 넘겼을 때, 독립 판정이 세 번 잇달아 반대했을 때(판정마다 남은 부족한 점이 줄고 있으면 멈추지 않고 계속 고칩니다), 에이전트의 사용 한도에 걸렸을 때, Claude Code가 다른 계정에서 시작한 대화를 이어가기 전에 멈췄을 때(창의 카드에서 이어갈 방법을 고른 뒤 계속합니다), 앱을 종료했을 때입니다. 이유와 다음에 할 일이 상세에 적혀 있고, {{ui:loop.ui.action.resume}} 단추로 이어 갑니다. 앱을 종료해도 루프는 끝나지 않고 잠시 멈춤으로 남습니다.

루프는 다음일 때 통과하지 못하고 끝납니다: 반복 횟수 상한에 닿음, 같은 실패가 두 번 반복됨(다른 실패를 거쳐 앞의 실패로 되돌아온 경우도 포함), 기준의 명령을 이 폴더에서 실행할 수 없음, worktree를 준비하지 못함. 하루 예산은 넘으면 알려 주기만 하고 루프를 멈추지 않습니다.

반복 횟수 상한에 닿아 끝난 루프는 상세의 {{ui:loop.ui.action.rerun}} 단추로 다시 돌릴 수 있습니다. 같은 봇과 worktree에서 처음 정한 반복 수만큼 더 돌립니다(10이면 11–20회). 지금 폴더를 먼저 검사하고, 실패한 기준을 고치는 회차부터 이어 갑니다. 봇 창이 닫혔거나 {{ui:loop.ui.action.complete}}로 마친 루프는 다시 돌릴 수 없습니다.

끝난 루프의 상세에는 {{ui:loop.ui.why.title}} 카드가 나옵니다. 어느 기준의 어떤 명령이 어느 폴더에서 어떻게 실패했는지, 출력 끝부분, 고치는 방법을 보여 줍니다. {{ui:loop.ui.why.restart}} 단추는 같은 목표로 새 루프를 엽니다. Python 프로젝트에 가상환경(`.venv`, `venv`)이 있으면 그 안의 명령으로 확인하고, 봇의 worktree에도 그 가상환경을 연결합니다. 연결한 가상환경은 패키지를 원래 가상환경과 함께 씁니다. 봇이 `pip install`로 설치하거나 지우면 원래 가상환경도 바뀝니다. 봇이 worktree에서 `uv sync`나 `pip install -e .`를 해서 원래 가상환경의 파일이 worktree를 가리키게 되면, 검사 전과 루프가 끝날 때 원래대로 되돌리고 봇 창에 알립니다. 검사가 실행하는 가상환경과 `node_modules/.bin`의 프로그램은 루프를 시작할 때와 비교합니다. 에이전트가 그 프로그램을 바꾸거나 새 가상환경을 만들면 그 프로그램을 쓰는 검사는 실행하지 않고 실패로 둡니다.

> [!tip]
> 도는 루프에 알려 줄 것이 있으면 상세의 {{ui:loop.ui.notes.title}} 칸에 적고 {{ui:loop.ui.notes.send}} 단추를 누르세요. 루프를 끊지 않고 다음 턴에 참고 정보로 전달됩니다. 메모 하나는 500자까지 전달됩니다.

## 개선 방향 제안 {#directions}
루프는 이 기능을 쓸 사람에게 더 나은 방향이 있는지도 찾아 제안합니다. 작업하는 에이전트가 아니라 평가하는 에이전트가 찾습니다. 이 기능이 왜 필요한지, 비슷한 소프트웨어는 같은 일을 어떻게 풀었는지, 다른 방법은 없는지를 살펴봅니다.

- **작업을 시작하기 전**: 목표를 어떤 방향으로 만들지 제안합니다.
- **개선 회차마다**: 기준을 통과한 결과물을 보고 제안합니다. {{ui:loop.ui.create.after}} 항목에서 {{ui:loop.ui.lens.ux}} 관점을 골랐을 때만 합니다.

제안이 나오면 루프가 잠시 멈추고 상세에 {{ui:loop.ui.propose.title}} 카드가 나타납니다. 카드에는 왜 필요한지, 어떻게 바뀌는지, 살펴본 다른 방법, 참고한 기능과 그 주소가 나옵니다. 한 번에 세 개까지 제안합니다.

| 단추 | 하는 일 |
|---|---|
| {{ui:loop.ui.propose.accept}} | 이 제안을 루프가 구현합니다. |
| {{ui:loop.ui.propose.decline}} | 이 제안을 구현하지 않습니다. |
| {{ui:loop.ui.propose.auto}} | 지금 제안과 이 루프에서 앞으로 나올 제안을 묻지 않고 모두 구현합니다. 나중에 같은 카드의 스위치로 끌 수 있습니다. |

모든 제안에 답하면 루프가 이어집니다. 답하지 않고 {{ui:loop.ui.action.resume}} 단추를 누르면 제안 없이 이어 갑니다. 제안을 받아들여도 목표와 완료 기준은 바뀌지 않습니다. 구현한 뒤에는 모든 기준을 다시 확인하고, 개선 회차에서 하나라도 실패하면 그 개선만 되돌립니다.

루프를 시작할 때 {{ui:loop.ui.create.review}} 항목에서 정합니다.

- **{{ui:loop.ui.create.judge}}**: {{ui:loop.ui.create.judgeAuto}} 값이면 작업하는 에이전트가 아닌 다른 에이전트가 평가합니다. 설치하고 로그인한 다른 에이전트가 없을 때만 같은 에이전트가 새 대화에서 평가합니다. 쓸 에이전트를 직접 고를 수도 있습니다. 이 에이전트가 [통과한 뒤 판정](#after)도 합니다.
- **{{ui:loop.ui.create.propose}}**: {{ui:loop.ui.create.proposeAsk}}(기본), {{ui:loop.ui.create.proposeAuto}}, {{ui:loop.ui.create.proposeOff}} 가운데 고릅니다.

비슷한 소프트웨어는 루프마다 한 번 Claude나 Codex가 웹에서 찾고, 이때는 목표 문장만 보냅니다. 제안하는 에이전트에게는 목표와 기준, 변경 내용(비밀로 보이는 줄은 가림)을 보내고 작업물의 사본을 읽기 전용으로 보여 줍니다. {{ui:loop.ui.create.judgeOff}} 값을 골라도 제안을 받으면 자동으로 고른 에이전트에 보냅니다. 아무것도 보내지 않으려면 {{ui:loop.ui.create.proposeOff}} 값도 함께 고르세요. 찾을 때마다 사용량이 듭니다.

리팩터링이나 테스트 고치기처럼 쓰는 사람에게 달라지는 것이 없는 목표에는 제안하지 않습니다. 명령줄에서 시작한 루프와 연결한 컴퓨터에서 시작한 루프도 제안을 받지 않습니다.

## 통과한 뒤: 개선과 독립 판정 {#after}
시작할 때 개선은 {{ui:loop.ui.create.after}} 항목에서, 판정은 {{ui:loop.ui.create.review}} 항목에서 고릅니다.

- **{{ui:loop.ui.create.improve}}**: {{ui:loop.ui.lens.security}}, {{ui:loop.ui.lens.correctness}}, {{ui:loop.ui.lens.performance}}, {{ui:loop.ui.lens.ux}} 가운데 고른 관점마다 봇이 한 턴씩 더 일하고, 모든 기준을 다시 확인합니다. 실패하면 그 개선만 되돌리므로 통과한 상태는 유지됩니다. [개선 방향 제안](#directions)을 받는 루프에서는 {{ui:loop.ui.lens.ux}} 관점의 턴이 하기로 한 제안을 구현합니다.
- **{{ui:loop.ui.create.judge}}**: 기준을 통과한 뒤, 다른 에이전트가 목표와 변경 내용을 읽기 전용으로 보고 목표를 이뤘는지 판정합니다. 부족하다고 하면 그 이유를 붙여 고치는 반복을 더 합니다. 고칠 때는 지적마다 먼저 그것을 보여 주는 테스트를 더하라고 요청합니다. 다음 판정은 앞 판정이 지적한 점부터 확인하고, 목표가 요구하지 않는 작은 점은 참고로만 적어 판정을 막지 않습니다. 판정한 에이전트가 파일을 읽지 못했다고 답하면 부족으로 세지 않고 판정을 받지 못한 것으로 멈춥니다. 반대 세 번으로 멈춘 루프를 이어 가거나 반대로 반복 횟수를 다 쓴 루프를 다시 돌리면 마지막 지적부터 바로 고칩니다. 판정이 반대한 뒤 {{ui:loop.ui.action.stop}} 단추로 멈추고 봇 창에서 직접 고친 다음 이어 가면, 고친 폴더를 먼저 확인하고 판정합니다. {{ui:loop.ui.create.judgeAuto}} 값이면 작업한 에이전트와 다른 회사의 에이전트에게 목표와 변경 내용(비밀로 보이는 줄은 가림)이 전송될 수 있습니다. 판정을 받지 않으려면 {{ui:loop.ui.create.judgeOff}} 값을 고르세요.
- **{{ui:loop.ui.create.rubric}}**: 판정할 때 함께 볼 기준을 한 줄에 하나씩 적습니다(선택). 판정하는 에이전트가 각 항목을 목표의 일부로 확인합니다. 루프를 시작할 때 루프 기록에 저장되므로 작업하는 봇이 바꿀 수 없고, 판정을 끄면 보내지 않습니다.

## 결과 보고 병합하기 {#finish}
루프가 끝나면 {{ui:loop.ui.final.title}} 화면에 목표, 한 일, 바뀐 것, 기준별 결과, 바뀐 파일이 나옵니다. {{ui:loop.ui.report.copy}} 단추는 요약을 마크다운으로 복사합니다.

마무리는 세 단계입니다.

1. **{{ui:loop.ui.finish.stepMerge}}**: {{ui:loop.ui.detail.reviewOpen}} 단추로 변경을 보고, {{ui:loop.ui.detail.merge}} 단추로 봇의 브랜치를 원래 브랜치에 병합합니다. 병합하기 전에는 원래 브랜치가 바뀌지 않습니다. 충돌하면 루프가 이어서 처리합니다. {{ui:loop.ui.merge.title}} 줄에 {{ui:loop.ui.merge.stage.resolving}} → {{ui:loop.ui.merge.stage.checking}} → {{ui:loop.ui.merge.stage.repairing}} → {{ui:loop.ui.merge.stage.merging}} 단계가 나옵니다. 봇이 원래 브랜치의 변경을 가져와 충돌을 풀고, 앱이 완료 기준을 다시 검사하고, 실패한 기준은 봇이 고치고, 모두 통과하면 다시 묻지 않고 병합합니다. 병합하는 동안 단계마다 동그라미가 이어진 진행 트랙이 나오고, 지금 단계는 돌아가는 표시와 걸린 시간, 몇 번째 시도인지를 보여 줍니다. 충돌이 없으면 앞 단계는 건너뛴 것으로 표시되고, 병합 뒤에는 {{ui:loop.ui.merge.stage.cleaning}} 단계에서 봇 창과 worktree를 정리합니다. 봇에게는 세 번까지 맡기고, 그래도 안 되거나 앱이 다시 시작되면 멈춘 이유를 보여 줍니다. 그때는 봇 창을 확인한 뒤 {{ui:loop.ui.detail.mergeAgain}} 단추로 다시 시작합니다.
2. **{{ui:loop.ui.finish.stepRelease}}**: 병합된 뒤 {{ui:loop.ui.finish.requestRelease}} 단추를 누르면 한 번 확인한 뒤, 메인 워크스페이스의 에이전트 창에 이 프로젝트 방식대로 릴리즈해 달라고 요청합니다. 진행은 그 창에서 봅니다. {{ui:loop.ui.finish.openTasks}} 단추는 `.mighty.yaml`이나 package 스크립트에 릴리즈·배포 작업이 있을 때만 나옵니다. {{ui:loop.ui.finish.openGit}}, {{ui:loop.ui.finish.openWorkMap}} 단추로 메인 프로젝트의 다음 일로 넘어갈 수도 있습니다.
3. **{{ui:loop.ui.detail.closeLoop}}**: 봇과 봇 창, 봇의 worktree를 닫습니다. 병합 뒤 정리가 아직 끝나지 않았으면 단추가 {{ui:loop.ui.detail.closeLoopWaiting}}로 바뀌고, 정리가 끝나면 이어서 완료합니다. 다른 창에 다녀와도 이 상태는 그대로 보입니다. 루프와 리포트는 지워지지 않고 루프 탭의 {{ui:loop.ui.group.completed}} 묶음으로 옮겨집니다. 그곳에서 {{ui:loop.ui.completed.select}} 단추로 지울 루프를 골라 **지우기** 단추로 한 번에 지웁니다. 순서는 병합 → 완료 → 삭제입니다.

결과가 필요 없으면 {{ui:loop.ui.action.discard}} 단추로 병합하지 않은 변경과 루프, 봇을 함께 지웁니다. 먼저 한 번 확인합니다. {{ui:loop.ui.action.forget}} 항목은 병합하지 않은 작업이 있으면 지우지 않고 남깁니다.

## 다음 루프 개선 {#next-loop}

루프를 도는 동안 기준이 실패했거나, 판정이 반대했거나, 개선을 되돌린 일이 있으면, 루프가 끝난 뒤 그 기록에서 다음에 도움이 될 점을 하나 찾습니다. 찾은 것이 있으면 루프 상세에 {{ui:loop.ui.point.title}} 카드가 나타나고, 언제 필요한지, 무엇을 할지, 어떤 기록이 근거인지를 보여 줍니다. 기록에 없는 일을 근거로 든 답은 버리므로 카드가 나타나지 않을 때도 많습니다.

- {{ui:loop.ui.point.save}} 단추를 누르면 이 프로젝트의 공유 메모리에 저장하고, 다음 루프의 첫 요청에 참고로 전달합니다. 저장하기 전에 {{ui:loop.ui.point.edit}} 단추로 내용을 바꿀 수 있습니다.
- {{ui:loop.ui.point.drop}} 단추를 누르면 내용을 남기지 않습니다.
- 한 루프에는 고정한 것과 최신 것부터 세 개까지만 전달합니다. 저장한 개선점은 이 카드와 루프 만들기에서 하나씩 끄거나 지울 수 있고, 루프 만들기에서 {{ui:loop.ui.create.usePoints}}을 끄면 그 루프에는 전달하지 않습니다.
- 목표, 완료 기준, 가드는 바뀌지 않으며, 판정하는 에이전트에게는 개선점을 보여 주지 않습니다.

찾는 일은 마지막으로 판정한 에이전트가 하고, 판정이 없었으면 작업한 에이전트가 합니다. 그 에이전트에게 목표, 기준, 실패 기록, 이미 저장한 개선점(비밀로 보이는 값은 가림)이 한 번 전송되고 사용량이 조금 듭니다. 휴대폰과 [웹 브라우저](remote.md#web)에서도 이 카드로 저장하거나 버릴 수 있습니다. 이미 저장한 개선점을 끄거나 지우는 일은 컴퓨터에서만 합니다.

## 사용 한도에 걸렸을 때 {#usage-limit}
봇의 에이전트가 사용 한도에 걸리면 루프는 실패하지 않고, 한도가 풀리는 시각을 보이며 잠시 멈춥니다. 설정의 {{ui:settings.nav.labs}} 탭에서 {{ui:settings.labs.usageLimitToggle}} 스위치를 켜 두었다면, 루프마다 {{ui:loop.ui.fallback.toggle}} 항목을 켜서 로그인된 다른 에이전트로 이어 가게 할 수 있습니다. 이 기능은 실험 기능입니다.

## 다른 컴퓨터의 루프 {#remote}
[다른 컴퓨터에 연결](remote.md#mirror)하면 그 컴퓨터의 루프가 {{ui:loop.ui.tab}} 탭에 "원격 · 컴퓨터 이름" 묶음으로 나옵니다. 루프는 그 컴퓨터에서 그 컴퓨터의 봇과 확인으로 돌고, 이 컴퓨터에서는 보고 조종합니다.
- 루프를 누르면 목표, 기준, 지금 상태가 보이고 {{ui:loop.ui.action.pause}}, {{ui:loop.ui.action.resume}}, {{ui:loop.ui.action.stop}}, 메모 보내기, 병합, {{ui:loop.ui.action.complete}}를 할 수 있습니다. 병합은 그 컴퓨터의 저장소에 됩니다.
- 루프를 시작할 때 워크스페이스로 "이름 · 원격 · 컴퓨터"를 고르면 그 컴퓨터에서 루프가 시작됩니다. 에이전트는 그 컴퓨터에 로그인된 것이어야 합니다.
- 연결이 끊기면 마지막으로 본 모습으로 남고 조종할 수 없습니다. 다시 연결하면 이어서 따라옵니다.
- 그 컴퓨터가 {{ui:settings.remote.allowFullAccess}}을 켜야 보이고 조종할 수 있습니다. 루프는 기준에 적힌 명령을 돌리기 때문입니다. 꺼져 있으면 묶음에 이유가 나옵니다.
- 반복마다의 자세한 기록은 그 컴퓨터에서 봅니다.

## 휴대폰과 웹에서 보기 {#phone}
{{platform:phone}} 휴대폰 앱 아래의 {{ui:loop.ui.tab}} 탭에 연결된 컴퓨터의 루프가 상태, 지금 하는 일, 반복 기록과 함께 나옵니다. 루프를 시작하고, 잠시 멈추고, 이어 가고, 멈추고, 병합할 수 있습니다. 시작할 때 [개선과 독립 판정](#after)을 고르고, [개선 방향 제안](#directions)에 답하고, 끝난 루프의 [다음 루프 개선](#next-loop)을 저장하거나 버릴 수도 있습니다. 컴퓨터에서 루프가 꺼져 있으면 휴대폰에도 나오지 않습니다. 그 컴퓨터가 [원격으로 연결한](remote.md#mirror) 다른 컴퓨터의 루프도 컴퓨터 이름표를 달고 나오지만, 보기만 할 수 있습니다.

[웹 브라우저](remote.md#web)에서도 실행 권한이 있으면 루프를 시작하면서 같은 항목을 고르고, 같은 카드에 답할 수 있습니다. 병합과 삭제는 컴퓨터나 휴대폰에서 합니다.

## 명령줄과 자동화 {#cli}
[mighty 명령](settings.md#cli)으로도 다룰 수 있습니다. 설정에서 루프가 켜져 있어야 합니다.

```sh
mighty loop start <창> --goal "로그인 테스트 통과" --check "test=npm test" --max-iterations 10 --warn-minutes 360
mighty loop status
mighty loop stop <루프 id>
mighty loop note <루프 id|@봇> "API 응답 형식이 바뀌었습니다"
```

루프 만들기에서 {{ui:loop.ui.create.freshContext}}을 켜거나 명령에 `--fresh-context`를 붙이면 첫 요청부터 새 대화를 시작합니다. 다음 반복에는 목표, 완료 기준별 결과, 직전 답변 요약, 변경 파일과 아직 전달하지 않은 메모를 넘깁니다. 기본값은 같은 대화를 유지합니다.

`mighty loop start`는 고른 창에서 바로 루프를 돌립니다. 이 경우에는 봇과 worktree를 만들지 않고 그 창의 폴더에서 일하므로 병합할 것이 없습니다.

루프가 끝나거나 병합되면 `loop.passed`, `loop.failed`, `loop.stopped`, `loop.paused`, `loop.merged` 이벤트가 나옵니다. [예약과 트리거](settings.md#schedules)에서 이 이벤트를 받아 다음 일을 이어서 실행할 수 있습니다.
