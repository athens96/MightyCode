---
title: 循环
order: 7
section: loops
---
循环让你设定目标和完成标准后，由应用把工作交给代理、进行检查，并让代理修复未通过的部分，直到所有标准通过。检查依据的不是代理的说法，而是应用自己运行命令得到的结果。循环会在工作区里创建一个自己的机器人，机器人在自己的 git worktree 和分支中工作，因此不会与你正在使用的窗格冲突。通过后，查看报告并合并更改。

> [!note]
> 循环默认关闭。请先[打开循环](#enable)。只能在是 git 仓库的工作区中启动。

## 打开循环 {#enable}
在设置的 {{ui:settings.nav.general}} 标签页 › {{ui:settings.agents.sectionTitle}} 中打开 {{ui:loop.host.settings.toggle}} 开关。打开后侧边栏会出现 {{ui:loop.ui.tab}} 标签页，代理窗格的 {{ui:composer.send.name}} 按钮菜单中会出现 {{ui:loop.ui.sendMenu}}。关闭后两者都会隐藏。

## 一览 {#overview}
1. 点击 {{ui:loop.ui.tab}} 标签页中的 {{ui:loop.ui.startButton}} 按钮，或在代理窗格的发送菜单中选择 {{ui:loop.ui.sendMenu}}。
2. 写下目标，选择做到什么算完成（完成标准），然后点击 {{ui:loop.ui.create.start}} 按钮。
3. 循环创建机器人并准备 worktree，然后先运行一次标准，记录开始时的状态。
4. 机器人实现目标，每个回合结束后应用都会运行标准。如有标准未通过，应用会把结果发给机器人让它修复，然后再次检查。
5. 所有标准通过后循环结束，并显示 {{ui:loop.ui.final.title}}。确认后再合并。

| 想做的事 | 方法 |
|---|---|
| 启动循环 | {{ui:loop.ui.tab}} 标签页中的 {{ui:loop.ui.startButton}} 按钮，或发送菜单中的 {{ui:loop.ui.sendMenu}} |
| 本回合结束后停下 | {{ui:loop.ui.action.pause}} 按钮 |
| 继续已暂停的循环 | {{ui:loop.ui.action.resume}} 按钮 |
| 立即停止 | {{ui:loop.ui.action.stop}} 按钮 |
| 给运行中的循环留下参考信息 | {{ui:loop.ui.notes.title}} 输入框 |
| 把结果放进原分支 | {{ui:loop.ui.detail.merge}} 按钮 |
| 丢弃结果 | {{ui:loop.ui.action.discard}} 按钮 |

## 启动循环 {#start}
在 {{ui:loop.ui.create.title}} 面板中设定以下内容。

- **{{ui:loop.ui.create.goal}}**：像平时发请求一样，写下要代理完成的事。
- **完成标准**：必须全部通过才算结束的检查命令。工作区有已批准的 `.mighty.yaml` 验证时会建议其中的命令，否则会建议在文件夹中找到的测试、类型检查、lint 和构建命令。测试和类型检查默认已勾选。勾选要用的，没有的可以在 {{ui:loop.ui.create.addCommand}} 中填写说明、要运行的命令和运行位置来添加。至少需要一条可以运行的命令。
- **{{ui:loop.ui.create.where}}**：选择 {{ui:loop.ui.create.workspace}}、{{ui:loop.ui.create.agent}} 和 {{ui:loop.ui.create.model}}。在无法创建 worktree 的文件夹（不是 git 仓库，或没有分支）中，循环不会启动。
- **{{ui:loop.ui.create.limits}}**：{{ui:loop.ui.create.maxIterations}} 为 1–50（默认 10），达到后循环结束。{{ui:loop.ui.create.maxMinutes}} 为 1–1440（默认 360），超过后只会提醒，循环继续运行。
- **{{ui:loop.ui.create.review}}**：选择评估工作的代理，以及是否接收更好方向的[提案](#directions)。
- **{{ui:loop.ui.create.after}}**：选择标准通过后还要做什么（[通过之后](#after)）。

点击开始后，当时的标准即被锁定。运行期间不能更改标准。不过，如果机器人修改了没有标准运行的 JS/TS 项目（`package.json` 中有 `test` 或 `typecheck` 脚本的文件夹）中的文件，应用会自动把该文件夹的测试和类型检查加入标准（最多 4 个）。这样添加的标准会带有 {{ui:loop.ui.criteria.area}} 标记。

## 检查与守卫 {#checks}
每当机器人的回合结束，应用都会自己运行标准中的命令，退出码为 0 即为通过。如果是测试命令却一个测试都没有运行，则视为失败。未通过的标准在交给机器人修复之前会再运行一次，如果这次通过，就标记为不稳定的检查并算作通过。

守卫防止代理通过降低标准来过关。测试文件、测试运行配置以及标准调用的脚本会在开始时锁定，出现以下任何一项时会显示 {{ui:loop.ui.guard.title}}，并且不算通过。

- {{ui:loop.ui.guard.testsRemoved}}
- {{ui:loop.ui.guard.skipAdded}}
- {{ui:loop.ui.guard.protectedChanged}}
- {{ui:loop.ui.guard.branchChanged}}

如果开始时所有标准就已经通过，会显示 {{ui:loop.ui.criteria.needsNewTest}}。这时必须添加检验这个目标的新测试才算通过。检验目标的新测试随时都可以添加。

守卫能发现降低标准的常见做法，但不能发现所有做法。合并之前请自己阅读更改内容。

## 查看进度 {#progress}
{{ui:loop.ui.tab}} 标签页把循环分为 {{ui:loop.ui.group.waiting}}、{{ui:loop.ui.group.running}} 和 {{ui:loop.ui.group.finished}} 三组。点击循环即可打开详情。

- **{{ui:loop.ui.progress.title}}**：显示当前处于准备、开始检查、工作、检查、判定、改进中的哪个阶段，正在运行哪条标准，以及为什么这样做。
- **迭代记录**：每次迭代都会保留发送的请求、代理的计划和进展、回答、更改的文件以及每条标准的结果。
- **机器人窗格**：用 {{ui:loop.ui.progress.openBot}} 按钮打开机器人工作的窗格。

超过时间提醒后，只会显示循环已运行很久。循环不会停止。

## 暂停与继续 {#control}
- {{ui:loop.ui.action.pause}} 按钮：当前回合及其检查结束后停下。
- {{ui:loop.ui.action.resume}} 按钮：先检查文件夹的当前状态，如有标准未通过，就进入修复迭代。暂停期间也可以先在机器人窗格中自己修改，然后再继续。
- {{ui:loop.ui.action.stop}} 按钮：立即停止。此前的更改保留在 worktree 中。

循环也可能自己暂停：等待你答复[改进方向提案](#directions)、检查命令两次超时、独立判定连续三次不同意（如果每次判定剩下的不足在减少，循环会继续修复而不暂停）、代理达到使用限额、Claude Code 在继续一个始于另一个账号的对话前停止（先在窗格的卡片中选择继续方式，再恢复），或你退出了应用。详情中会写明原因和接下来该做什么，用 {{ui:loop.ui.action.resume}} 按钮继续。退出应用不会结束循环，它会保持暂停状态。

出现以下情况时，循环会在未通过的状态下结束：达到迭代次数上限、同一失败出现两次（包括经过其他失败后又回到之前的失败）、标准的命令无法在此文件夹中运行、未能准备 worktree。超出每日预算只会提醒，不会停止循环。

因达到迭代次数上限而结束的循环，可以在详情中按 {{ui:loop.ui.action.rerun}} 再次运行。它会在同一个机器人和 worktree 中，再运行与最初设定相同的轮数（设为 10 时为第 11–20 轮）：先检查当前文件夹，再从修复未通过标准的轮次继续。机器人窗格已关闭、或已用 {{ui:loop.ui.action.complete}} 结束的循环不能再次运行。

已结束循环的详情中会显示 {{ui:loop.ui.why.title}} 卡片：哪个标准的哪个命令在哪个文件夹中如何失败、输出末尾以及修复方法。{{ui:loop.ui.why.restart}} 按钮会用相同目标打开新循环。如果 Python 项目有虚拟环境（`.venv`、`venv`），检查会使用其中的命令，机器人的 worktree 也会链接到该虚拟环境。链接的虚拟环境与原虚拟环境共用软件包：机器人用 `pip install` 安装或删除时，原虚拟环境也会改变。如果机器人在 worktree 中运行 `uv sync` 或 `pip install -e .`，使原虚拟环境的文件指向 worktree，会在每次检查前和循环结束时恢复原样，并在机器人窗格中告知。检查从虚拟环境和 `node_modules/.bin` 运行的程序会与循环开始时比较。如果代理修改了这些程序或新建了虚拟环境，使用它的检查不会运行，记为失败。

> [!tip]
> 想告诉运行中的循环一些信息时，在详情的 {{ui:loop.ui.notes.title}} 输入框中写下并点击 {{ui:loop.ui.notes.send}} 按钮。这不会打断循环，信息会作为下一回合的参考传给代理。每条信息最多传递 500 个字符。

## 改进方向提案 {#directions}
循环还会寻找对使用该功能的人更好的方向，并提出提案。负责寻找的是评估的代理，而不是执行工作的代理。它会查看为什么需要这个功能、类似软件如何完成同样的事，以及是否有其他办法。

- **开始工作之前**：就目标朝哪个方向实现提出提案。
- **每一轮改进**：查看已通过标准的成果并提出提案。只有在 {{ui:loop.ui.create.after}} 中选择了 {{ui:loop.ui.lens.ux}} 视角时才会进行。

有提案时，循环会暂停，并在详情中显示 {{ui:loop.ui.propose.title}} 卡片。卡片会说明为什么需要、会有什么变化、考虑过的其他办法，以及参考的功能及其网址。每次最多三个提案。

| 按钮 | 作用 |
|---|---|
| {{ui:loop.ui.propose.accept}} | 循环会实现这个提案。 |
| {{ui:loop.ui.propose.decline}} | 不实现这个提案。 |
| {{ui:loop.ui.propose.auto}} | 当前提案和此循环之后的所有提案都会直接实现，不再询问。之后可以用同一张卡片上的开关关闭。 |

所有提案都答复后，循环会继续。如果不答复直接按 {{ui:loop.ui.action.resume}}，循环会在不采纳提案的情况下继续。采纳提案不会改变目标和完成标准。实现之后会重新检查所有标准；在改进轮次中只要有一项失败，就只撤销那一次改进。

启动循环时在 {{ui:loop.ui.create.review}} 中设置。

- **{{ui:loop.ui.create.judge}}**：选择 {{ui:loop.ui.create.judgeAuto}} 时，由执行工作的代理以外的代理来评估。只有在没有其他已安装并登录的代理时，才由同一个代理在新对话中评估。也可以自己指定代理。这个代理也负责[通过之后的判定](#after)。
- **{{ui:loop.ui.create.propose}}**：可选 {{ui:loop.ui.create.proposeAsk}}（默认）、{{ui:loop.ui.create.proposeAuto}} 或 {{ui:loop.ui.create.proposeOff}}。

类似软件由 Claude 或 Codex 在网上查找，每个循环一次，此时只发送目标文字。提出提案的代理会收到目标、标准和更改内容（看起来像机密的行会被遮盖），并以只读方式查看作品的副本。即使选择了 {{ui:loop.ui.create.judgeOff}}，接收提案的循环仍会把这些内容发送给自动选择的代理。如果什么都不想发送，请同时选择 {{ui:loop.ui.create.proposeOff}}。每次寻找都会消耗用量。

对使用者没有任何变化的目标（例如重构或修复测试）不会有提案。从命令行启动的循环，以及在已连接的电脑上启动的循环，也不接收提案。

## 通过之后：改进与独立判定 {#after}
启动时，在 {{ui:loop.ui.create.after}} 中选择改进，在 {{ui:loop.ui.create.review}} 中选择判定。

- **{{ui:loop.ui.create.improve}}**：在 {{ui:loop.ui.lens.security}}、{{ui:loop.ui.lens.correctness}}、{{ui:loop.ui.lens.performance}}、{{ui:loop.ui.lens.ux}} 中，每选一个视角，机器人就多工作一个回合，并重新检查所有标准。如果检查失败，只会撤销那一次改进，因此通过的状态会保持不变。在接收[改进方向提案](#directions)的循环中，{{ui:loop.ui.lens.ux}} 视角的回合会实现你采纳的提案。
- **{{ui:loop.ui.create.judge}}**：标准通过后，由另一个代理以只读方式查看目标和更改内容，判定目标是否达成。如果判定为不足，会附上理由再进行一次修复迭代，并要求先为每条指出的问题添加能显示它的测试。下一次判定会先检查上一次指出的问题，目标没有要求的小问题只作为备注列出，不影响判定结果。判定代理如果表示无法读取文件，不算作不足，而是视为未能得到判定并暂停。继续一个因三次不同意而暂停的循环，或再次运行一个在不同意时用完迭代次数的循环时，会直接从最后的指出开始修复。如果在判定不同意后用 {{ui:loop.ui.action.stop}} 按钮停止，在机器人窗格中自己修好再继续，会先检查并判定修好后的文件夹。选择 {{ui:loop.ui.create.judgeAuto}} 时，目标和更改内容（看起来像机密的行会被遮盖）可能会发送给与执行工作的代理不同公司的代理。不需要判定时请选择 {{ui:loop.ui.create.judgeOff}}。
- **{{ui:loop.ui.create.rubric}}**：可选，每行写一条判定时一并检查的标准。判定的代理会把每一条当作目标的一部分来检查。它在循环开始时保存在循环记录中，执行工作的机器人无法更改；关闭判定时不会发送。

## 查看结果并合并 {#finish}
循环结束后，{{ui:loop.ui.final.title}} 会显示目标、做了什么、改了什么、每条标准的结果以及更改的文件。{{ui:loop.ui.report.copy}} 按钮会把摘要以 Markdown 形式复制。

收尾分三步。

1. **{{ui:loop.ui.finish.stepMerge}}**：用 {{ui:loop.ui.detail.reviewOpen}} 按钮查看更改，再用 {{ui:loop.ui.detail.merge}} 按钮把机器人的分支合并到原分支。合并之前原分支不会改变。发生冲突时，循环会自己接着处理。{{ui:loop.ui.merge.title}} 一行会显示 {{ui:loop.ui.merge.stage.resolving}} → {{ui:loop.ui.merge.stage.checking}} → {{ui:loop.ui.merge.stage.repairing}} → {{ui:loop.ui.merge.stage.merging}}：机器人并入原分支的更改并解决冲突，应用重新检查完成标准，未通过的由机器人修复，全部通过后不再询问直接合并。合并期间会显示由圆点连成的进度轨道，当前阶段带有旋转标记、已用时间和第几次尝试。没有冲突时前面的阶段显示为已跳过；合并后在 {{ui:loop.ui.merge.stage.cleaning}} 阶段清理机器人的窗格和 worktree。机器人最多尝试三次；仍不行或应用重启时，会显示停止的原因。此时先查看机器人的窗格，再点击 {{ui:loop.ui.detail.mergeAgain}} 按钮重新开始。
2. **{{ui:loop.ui.finish.stepRelease}}**：合并后，点击 {{ui:loop.ui.finish.requestRelease}} 按钮，确认一次后会请主工作区的代理窗格按本项目的方式发布，进度在那个窗格里查看。只有当 `.mighty.yaml` 或 package 脚本里有发布、部署任务时才会出现 {{ui:loop.ui.finish.openTasks}} 按钮。也可以用 {{ui:loop.ui.finish.openGit}}、{{ui:loop.ui.finish.openWorkMap}} 按钮继续主项目接下来的工作。
3. **{{ui:loop.ui.detail.closeLoop}}**：关闭机器人、它的窗格和 worktree。如果合并后的清理还没结束，按钮会变成 {{ui:loop.ui.detail.closeLoopWaiting}}，清理结束后接着完成。切到别的窗口再回来，这个状态也会保留。循环和报告不会被删除，而是移到循环标签页的 {{ui:loop.ui.group.completed}} 分组。在那里用 {{ui:loop.ui.completed.select}} 按钮选出要删除的循环，再用 **删除** 按钮一次删除。顺序是 合并 → 完成 → 删除。

不需要结果时，用 {{ui:loop.ui.action.discard}} 按钮把未合并的更改连同循环和机器人一起删除。删除前会先确认一次。{{ui:loop.ui.action.forget}} 在有未合并的工作时不会删除，而是全部保留。

## 下一循环改进 {#next-loop}

如果循环中有标准失败、判定反对或改进被撤回，循环结束后会从它的记录中找出一个对下次有帮助的点。找到后，循环详情会显示 {{ui:loop.ui.point.title}} 卡片，说明何时需要、要做什么，以及依据是哪些记录。如果回答引用了记录中没有的内容，就会被丢弃，所以很多时候不会出现卡片。

- 点击 {{ui:loop.ui.point.save}}，会保存到此项目的共享记忆，并作为参考随下一个循环的第一个请求发送。保存前可以用 {{ui:loop.ui.point.edit}} 修改内容。
- 点击 {{ui:loop.ui.point.drop}}，不会保留内容。
- 每个循环最多收到三个：先是已固定的，然后是最新的。可以在此卡片和创建循环的界面中逐个关闭或删除已保存的改进点。在创建界面关闭 {{ui:loop.ui.create.usePoints}}，就不会发送给那个循环。
- 目标、完成标准和守卫不会改变，也不会向判定的代理显示改进点。

由最后判定的代理来寻找；如果没有判定，则由执行工作的代理来寻找。目标、标准、失败记录和已保存的改进点（看起来像机密的值会被遮盖）会发送给它一次，并消耗少量用量。在手机和[网页浏览器](remote.md#web)上，也可以用此卡片保存或丢弃。关闭或删除已保存的改进点只能在电脑上进行。

## 达到使用限额时 {#usage-limit}
机器人的代理达到使用限额时，循环不会失败，而是显示限额重置的时间并暂停。如果在设置的 {{ui:settings.nav.labs}} 标签页中打开了 {{ui:settings.labs.usageLimitToggle}} 开关，就可以为每个循环打开 {{ui:loop.ui.fallback.toggle}}，让另一个已登录的代理接着做。这是实验性功能。

## 其他电脑上的循环 {#remote}
[连接到另一台电脑](remote.md#mirror)后，那台电脑的循环会以“远程 · 电脑名”分组显示在 {{ui:loop.ui.tab}} 标签页中。循环在那台电脑上用它的机器人和检查运行，本机只负责查看和操控。
- 点击循环可查看目标、标准和当前状态，并可{{ui:loop.ui.action.pause}}、{{ui:loop.ui.action.resume}}、{{ui:loop.ui.action.stop}}、发送备注、合并或{{ui:loop.ui.action.complete}}。合并在那台电脑的仓库中进行。
- 启动循环时选择“名称 · 远程 · 电脑”作为工作区，循环就会在那台电脑上启动。智能体必须是那台电脑上已登录的。
- 连接断开时，循环保持最后看到的样子，无法操控。重新连接后会继续同步。
- 那台电脑必须打开 {{ui:settings.remote.allowFullAccess}}，才能显示和操控它的循环，因为循环会运行标准中写的命令。关闭时，分组中会显示原因。
- 每次迭代的详细记录在那台电脑上查看。

## 在手机和网页上查看 {#phone}
{{platform:phone}} 手机应用底部的 {{ui:loop.ui.tab}} 标签页显示已连接电脑上的循环及其状态、正在做的事和迭代记录。可以启动、暂停、继续、停止和合并循环，还可以在启动时选择[改进和独立判定](#after)，答复[改进方向提案](#directions)，并保存或丢弃已结束循环的[下一循环改进](#next-loop)。电脑上关闭了循环时，手机上也不会显示。 那台电脑[远程连接](remote.md#mirror)的其他电脑的循环也会带着电脑名标签显示，但只能查看。

在[网页浏览器](remote.md#web)中，只要有运行权限，启动循环时就可以选择同样的项目，并答复同样的卡片。合并和删除请在电脑或手机上进行。

## 命令行与自动化 {#cli}
也可以用 [mighty 命令](settings.md#cli)来操作。需要在设置中打开循环。

```sh
mighty loop start <窗格> --goal "登录测试通过" --check "test=npm test" --max-iterations 10 --warn-minutes 360
mighty loop status
mighty loop stop <循环 id>
mighty loop note <循环 id|@机器人> "API 响应格式已更改"
```

创建循环时选择 {{ui:loop.ui.create.freshContext}} 或添加 `--fresh-context`，即可从第一次请求起每轮开启新对话。下一轮会收到目标、各项检查结果、上次回答摘要、变更文件路径和待发送的备注。默认沿用同一对话。

`mighty loop start` 会直接在指定的窗格中运行循环。这种情况下不会创建机器人和 worktree，而是在该窗格的文件夹中工作，因此没有需要合并的内容。

循环结束或被合并时，会发出 `loop.passed`、`loop.failed`、`loop.stopped`、`loop.paused`、`loop.merged` 事件。可以在[计划与触发器](settings.md#schedules)中接收这些事件，接着运行后续工作。
