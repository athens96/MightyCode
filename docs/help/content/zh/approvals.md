---
title: 批准、提问与登录恢复
order: 5
section: approvals
---
智能体在工作中需要你做决定时，窗格中会弹出卡片。回答卡片后，任务就会继续。在工作状态、Mighty Pet 和手机上也能看到同样的请求。

在 {{ui:review.open}} 的 **{{ui:review.inbox}}** 或工作状态中选择窗格。查看该窗格首个请求的目标和影响，然后在卡片上答复。列表显示收到请求的时间。若无法获取，则显示此列表首次显示该请求的时间。点击 **{{ui:review.hold}}** 可返回列表而不发送答复。关闭此视图后，暂缓标记会消失，请求仍会等待答复。文件夹设置在原窗格中确认，机器人运行在通知中确认。

## 批准权限 {#permission}
当智能体想做权限范围以外的事（运行命令、修改文件等）时，会弹出批准卡片。

![[permission-card]]

1. 阅读卡片，了解它要做什么。命令和文件路径显示在框中，准确的输入可以在原始 JSON 中查看。
2. 点击{{ui:permission.allowOnce}}或{{ui:permission.deny}}。

批准仅对这一次请求有效，不会创建今后持续允许的规则。

> [!note]
> 批准卡片会在 Claude 窗格（{{ui:permission.label.claude.default}} 等）、Codex 的{{ui:permission.label.onRequest}}权限以及 opencode 窗格中除{{ui:permission.label.fullAccess}}外的所有权限下弹出。在 Hermes 窗格中，文件修改和危险命令会弹出卡片。在其他权限下，是允许还是阻止取决于 CLI 设置。Antigravity 的工作方式不同，会[用自己的方式询问](#antigravity-permission)。

## 确认文件夹要运行的内容 {#folder-config}
Claude Code 会直接运行或应用文件夹中的钩子（`.claude/settings.json`）、MCP 服务器（`.mcp.json`）、辅助命令和环境变量，不会询问。Codex、OpenCode 和 Antigravity 也可能不经询问就运行文件夹中的 MCP 服务器或插件。如果他人创建的仓库中有这类设置，您从桌面端向这四个代理之一发送第一个请求时，输入框上方会出现 {{ui:repoConfig.title}} 卡片，运行会等待。没有这类设置的文件夹不会显示卡片。卡片会显示代理名称，在 SSH 工作区中还会显示远程计算机的名称。

1. 逐个文件查看将运行什么。环境变量和请求头只显示名称，值会隐藏。会隐藏文字或改变文字方向的字符以编号显示，例如 `\u{202E}`。
2. 选择按钮。
   - {{ui:repoConfig.allow}}：在此工作区允许这些内容并运行。以后不再询问，同一工作区的 worktree 窗格也适用。每个代理、每台计算机需分别允许。
   - {{ui:repoConfig.leaveOut}}：排除文件夹的设置后运行。在重新打开应用之前，该窗格不会再询问相同内容。如需以后允许，请从该代理的新窗格发送请求。
   - {{ui:repoConfig.doNotRun}}：在 Antigravity 中代替 {{ui:repoConfig.leaveOut}} 显示。仅结束这一次请求而不运行，下一次请求会再次询问。

允许之后内容发生变化时，会通过 {{ui:repoConfig.titleChanged}} 卡片再次询问。钩子或插件所调用的脚本文件内容变化无法察觉。如果应用无法确定如何解读技能、命令或代理文件的开头信息，会视为可能含有钩子并进行询问。

来自机器人、循环、定时任务、触发器、子窗格、手机和网页的请求不会等待。它们会排除未获允许的设置后运行，并在对话中留下一行说明。Antigravity 无法在排除后运行，因此不会启动，原因会留在对话和机器人的报告中。循环会暂停并显示原因。请在桌面端的该工作区中，从 Antigravity 窗格发送请求并在卡片上允许，然后重新运行或恢复循环。

对于 Claude，排除后运行时也不会使用仓库的技能、命令和代理、`CLAUDE.local.md` 以及上级文件夹的 `CLAUDE.md`。此文件夹的 `CLAUDE.md`、拒绝和询问权限规则、您自己的全局设置以及应用添加的工具照常使用。对于 Codex 和 OpenCode，文件夹的其他设置也会一并排除，`AGENTS.md` 和您自己的全局设置照常使用。

### 各代理的确认内容 {#folder-config-agents}
| 代理 | 确认的内容 | SSH 工作区 |
| --- | --- | --- |
| Claude Code | 钩子、MCP 服务器、辅助命令、环境变量、插件、技能·命令·代理文件（`.claude/agents`）中的钩子，以及直接写在代理文件中的 MCP 服务器 | 会确认 |
| Codex | `.codex` 文件夹中的 MCP 服务器、钩子、命令规则以及一并生效的设置。钩子还需在 Codex 中单独审核（`/hooks`）后才会运行 | 会确认 |
| OpenCode | `opencode.json` 和 `.opencode` 文件夹中的 MCP 服务器、插件、模型提供商、辅助命令，包括上级文件夹中的 | 无法运行 |
| pi、Hermes | 应用不会询问。在您于其中允许之前，它们不会自行使用文件夹的设置 | 应用不会询问 |
| Antigravity | `.agents` 文件夹（`.agent`、`_agents`、`_agent` 相同）中的钩子、MCP 服务器、插件，以及技能和代理中的同类设置，包括直到仓库顶层的上级文件夹中的 | 会确认 |

在 SSH 工作区中，会在运行前读取远程计算机上的文件夹。如果因连接中断或耗时过长而无法读取，即使您以前允许过，也会排除文件夹的设置后运行，并在对话中说明。此时不会启动 Antigravity。

> [!warning]
> Antigravity 没有提供排除文件夹 `.agents` 中的钩子、MCP 服务器和插件后运行的方法。因此在您允许之前，应用不会启动 Antigravity。在不信任的仓库中请不要允许，改用其他代理。

> [!note]
> 对于在此功能出现之前已运行过代理的工作区，首次打开新版本时已有的内容视为已允许。对于 SSH 工作区，则以打开新版本后 30 天内首次运行时已有的内容为准。对于 Codex，仅限已在 Codex 自身设置中信任的文件夹。对于 Antigravity，以首次打开会确认 Antigravity 的版本时为准。此功能不适用于您在终端中自行启动的代理。

## Antigravity 的权限卡片 {#antigravity-permission}
Antigravity 在工作过程中无法向应用提问。遇到必须询问的操作（运行命令、写入文件等）时，它只跳过该操作，先结束这一轮，再把所有被拒绝的操作汇总到一张卡片里询问。{{ui:permission.label.default}}权限下也会弹出，手机上会出现同样的卡片。

卡片会列出每一项被拒绝的操作。每项都会显示类型（{{ui:antigravity.permission.kind.command}}、{{ui:antigravity.permission.kind.url}}、{{ui:antigravity.permission.kind.file}} 等）、命令、地址或路径，以及用于允许它的规则。

1. 先看被拒绝的是什么。
2. 选择一个按钮。
   - {{ui:permission.allowOnce}}：为被拒绝的操作临时给 Antigravity 添加一条规则，并在同一个对话中继续。随后的运行结束时（完成、失败、停止或关闭应用），应用只会删除自己添加的规则。
   - {{ui:antigravity.permission.allowAlways}}：把同一条规则保留在 Antigravity 的设置中（`~/.gemini/antigravity-cli/settings.json` 的 `permissions.allow`），下次无需询问即可运行。在 Windows 上该文件是 `%USERPROFILE%\.gemini\antigravity-cli\settings.json`。
   - {{ui:antigravity.permission.deny}}：关闭卡片，不继续运行任何内容。

允许后会在同一个对话中继续。如果窗格正忙于其他事情，继续运行的请求会进入队列。

规则按开头匹配。命令规则会允许**以该文本开头的所有命令**（`command(git status)` 也会允许 `git status --short`），指向文件夹的文件规则会允许其中的所有文件。{{ui:permission.allowOnce}}的规则也会写入 Antigravity 的全局设置，因此规则存在期间，它适用于**此电脑上的所有 Antigravity 运行**（其他窗格和工作区，以及终端中的 `agy`）。始终允许的命令规则会允许其后附加的任何参数，因此对于能通过参数做其他事情的命令（如 `find … -exec`、`curl … -o`），请尽量选择{{ui:permission.allowOnce}}。

串联命令（`;`、`&&`、`||`）、使用管道（`|`）、重定向（`>`、`<`）、命令替换（反引号、`$(`）、后台运行（`&`），或删除数据、提升权限的命令（`rm`、`sudo`、`git push --force`、`git reset --hard`、`git clean`、`kill` 等）只能{{ui:permission.allowOnce}}。卡片上的{{ui:antigravity.permission.allowAlways}}会关闭并显示原因；手机上不会显示该按钮。

含有字母、数字、空格和 `._/:=@+,-` 以外字符（引号、`$`、`~`、`%`、`\` 等）的命令也只能{{ui:permission.allowOnce}}，因为始终允许的规则会允许以相同文本开头的所有命令；含有不可见字符、改变文字方向的字符或普通空格以外空白的命令则不会生成任何规则。文件规则只会为此电脑自身磁盘上的普通路径生成（在 Windows 上为固定驱动器上的 `C:\…` 这类驱动器路径），不会为 `\\server\share` 这类网络路径生成，应用也不会去查找这类路径。地址规则只在主机名普通时（不含 `@`、`\`、`%`、空格或非 ASCII 字符）生成，卡片显示的是浏览器所读出的主机名。

应用不会为含有 `*` 或括号的命令、指向整个磁盘（`/`）或主文件夹（`~`）的规则创建规则。也不会为 Antigravity 自己的设置文件夹（`~/.gemini`）或应用数据文件夹之内、或其上层文件夹（如主文件夹）创建文件规则，因为那里的规则会让 Antigravity 改写自己的权限。提到 `.gemini` 的命令、单独运行或直接传入代码的 shell 和解释器（`bash`、`python3 -c …`、`node -e …`、`cmd /c …`），以及运行其他命令的包装程序（`npx`、`xargs`、`timeout`、`env` 等）也只能{{ui:permission.allowOnce}}，因为 `command(bash)` 会允许以 `bash -c` 开头的任何命令。卡片会显示具体原因。这类操作会显示为无法用规则允许的操作。

这与 Claude 不同。Claude 会在执行前停下来等待你的回答；Antigravity 则先结束这一轮，之后再询问，你允许后才继续。因此卡片出现时，其余工作可能已经完成。

> [!note]
> 没有规则可以允许的操作仍会显示在卡片上，并附有更改权限模式的提示。只含这类操作的卡片只有{{ui:antigravity.permission.deny}}一个按钮。如果 Antigravity 的设置文件无法读取或不是 JSON，应用不会改动它，并在卡片上显示原因。应用只会在 `permissions.allow` 下添加和删除规则，其他设置保持原样。如果临时添加的规则删除失败，应用会稍后再试，下次打开应用时也会删除。

[远程工作区](remote.md)中的 Antigravity 窗格会修改运行它的那台电脑的设置。每张卡片的允许只能使用一次，并且只有那台电脑开启了{{ui:settings.remote.allowFullAccess}}时，才接受{{ui:antigravity.permission.allowAlways}}。

## 回答问题 {#questions}
Claude、pi、opencode 或 Hermes 给出选项向你提问时，会弹出{{ui:phone.questionnaire.title}}卡片。不带选项、要求填写答案的问题只显示输入框。

![[question-card]]

部分 Codex 追问允许按编号跳转。部分发送只提交已填答案并关闭卡片。必填表单仍须全部回答。★ 表示推荐，不会自动选择。


1. 阅读问题并选择答案。有些问题可以多选。
2. 如果没有合适的答案，请在{{ui:phone.questionnaire.custom}}中自己填写。
3. 如果有多个问题，用{{ui:phone.questionnaire.next}}按钮进入下一题。
4. 全部回答后，点击{{ui:phone.questionnaire.submit}}。只选择答案不会发送。

## 终端等待输入时 {#terminal-prompt}

当智能体在终端中运行的命令（或你在回复中的 shell 代码块上按 {{ui:run.shellBlock.run}} 运行的命令）等待输入时，该智能体窗格的输入框上方会出现 **{{ui:terminalPrompt.title}}** 卡片。不必切换到终端窗格，直接在卡片上回答，回答就会原样输入到终端。手机上同一窗格也会出现同样的卡片。

- **是/否问题**（如 `(Y/n)`）：按 {{ui:terminalPrompt.yes}} 或 {{ui:terminalPrompt.no}}。只按 Enter 时的回答会标上（{{ui:terminalPrompt.default}}）。
- **密码**：在隐藏的输入框中输入并按 {{ui:terminalPrompt.send}}。输入内容不会显示，也不会留在对话记录中。
- **文本输入**：输入后按 {{ui:terminalPrompt.send}}，或按 {{ui:terminalPrompt.enterOnly}} 接受默认值。
- **从列表中选择**：用 {{ui:terminalPrompt.up}}、{{ui:terminalPrompt.down}} 移动，再按 {{ui:terminalPrompt.select}}。

卡片会在命令输出暂停片刻后出现，回答后、命令再次输出或结束时消失。智能体不会替你回答。你也可以直接在终端窗格中输入（{{ui:terminalPrompt.showTerminal}}）。

## 登录断开时 {#login-recovery}
CLI 登录过期导致请求失败时，输入框上方会出现登录恢复卡片。
1. 点击{{ui:loginRecovery.loginButton}}。
2. 在打开的浏览器中完成授权。如果浏览器显示了代码，请将其粘贴到卡片中并点击{{ui:loginRecovery.codeSubmit}}。
3. 登录完成后，失败的请求会自动重新发送。

如果已经在其他地方登录，请点击{{ui:loginRecovery.resendButton}}。如果浏览器登录有困难，请使用{{ui:loginRecovery.terminalButton}}。

{{platform:mac}} Antigravity、pi、opencode 和 Hermes 在终端中登录。登录终端会在失败的窗格旁边打开：Antigravity（agy）会打开浏览器，请用 Google 账户登录；pi 则在终端中输入 `/login`，选择订阅或输入 API 密钥；opencode 会运行 `opencode auth login`，先选择提供商，再登录或输入 API 密钥；Hermes 会运行 `hermes model`，先选择模型提供商并登录，再选择默认模型。确认登录后，失败的请求会自动重新发送。登录后该终端仍保持打开。

{{platform:windows}} 在 Windows 上，Antigravity、pi、opencode 和 Hermes 同样在终端中登录。登录终端会在单独的窗口中（若已安装 Windows Terminal，则为新标签页）于失败窗格的文件夹中打开，在终端中的操作与 Mac 相同：Antigravity（agy）会打开浏览器，请用 Google 账户登录；pi 则输入 `/login`，选择订阅或输入 API 密钥；opencode 会运行 `opencode auth login`，Hermes 会运行 `hermes model`。确认登录后，失败的请求会自动重新发送。应用不会关闭该终端。

> [!tip]
> 打开{{ui:settings.nav.tools}}标签页中的{{ui:settings.cliAccounts.autoLoginToggle}}后，登录一断开就会立即重新开始登录。

## 后台任务 {#background}
Claude 有时会在后台运行耗时较长的命令或子智能体。这时即使 Claude 的回答已经结束，任务也仍在进行。
- 后台任务显示在图表上方进度面板的{{ui:graph.progress.background}}组中（从请求开始时就显示）。组标题旁的“1/3”表示仍在运行的任务数和本次请求启动的任务总数。每一行显示状态标记、类型（命令或子智能体）、命令或提示的第一行以及用时；把鼠标放在某一行上可以看到完整内容。
- 任务结束时会通知 Claude，Claude 收到结果后继续回答。结束的任务会变为已结束标记，并一直留在组中，直到发送下一个请求。
- 运行期间，后台任务不会画在 Mighty 视图的请求里，只在进度面板中。手机上，Mighty 视图上方有一行折叠的{{ui:plan.background.title}}，显示已结束和仍在运行的数量，例如“已结束 1 个 · 进行中 2 个”，展开后是仍在运行的任务的行。
- 任务结束、通知送达 Claude 后，请求本身不会增加任何内容；Claude 的每一次回答都会打开一个新的图表。标题以已结束的工作命名，例如“{{ui:graph.background.noticeRun}} · 代码审查代理”；多项一起结束时缩写为“… 及另外 N 项”。图表里有已结束任务的{{ui:graph.block.task}}块（命令、结束状态、摘要）和 Claude 的回答。它不是请求，所以不占请求编号。在流程中它是最下方的一张新卡片；在{{ui:graph.view.timeline}}中它是新增的一行。没有写明具体内容的通知，除非 Claude 作出回答，否则不会打开图表。 在所有通知都得到回答之前，原请求的结果卡片会保持为{{ui:graph.block.awaitingNotice}}块（[结果卡片](agent-pane.md)）。
- 在后台启动的子代理也一样。它结束后，Mighty 视图中它的块会变为{{ui:graph.state.completed}}、{{ui:graph.state.error}}或{{ui:graph.state.stopped}}（应用在它结束前重启的也算{{ui:graph.state.stopped}}），它交回的最终报告会成为该块的结果。它在运行途中发来的消息会追加到块的记录里，不会让块结束；Claude 对这条消息的回答会单独显示在一个{{ui:graph.background.messageRun}}图表中。同一个代理接连发来的消息及 Claude 的回答会接在同一个图表里。Claude 对其结束的回答会显示在{{ui:graph.background.noticeRun}}图表中。
- 此时发送的请求默认进入队列，在后台任务结束后开始。要立即开始，请点击停止：队列会保留，其中的第一个请求接着开始。在开启了[Mighty 编排](delegation.md#worktree)、位于 git 仓库中的窗格里，可以按{{kbd:⌘Enter}}（Windows 上为{{kbd:Ctrl+Enter}}）立即在新的 worktree 中运行；如果在输入框下方的{{ui:composer.busySend.title}}中选了代理，{{kbd:Enter}}也会立即在该代理的新 worktree 中运行（[运行时发送](agent-pane.md#queue)）。
- 折叠进度面板时，后台组也会一起折叠。

![[background-work]]

## 沙盒 {#sandbox}
每个工作区都可以在沙盒中运行代理：Mac 使用 macOS 沙盒，Windows 使用[实验性的 Windows 沙盒](#sandbox-windows)。默认关闭。在侧边栏右键点击工作区，选择 {{ui:sandbox.menu.settings}}，打开 {{ui:sandbox.settings.enabled}}，然后按 {{ui:sandbox.settings.save}}。从下一次运行开始生效，窗格标题会显示 {{ui:sandbox.badge}} 标记。点击标记可打开设置。

### 阻止的内容 {#sandbox-blocked}
- **写入**：只能写入工作区（或窗格的 worktree）文件夹、代理自己的设置文件夹、临时文件夹和包缓存。
- **git**：可以提交、建分支、合并和变基。不能修改 `.git/config`、`.git/hooks` 和 `.git/info`。
- **指令文件**：{{ui:sandbox.settings.instructions}} 打开时（默认），不能修改 `.mighty.yaml`、`AGENTS.md`、`CLAUDE.md` 以及代理的项目设置。可以在 {{ui:sandbox.settings.readOnly}} 中添加更多路径。
- **读取**：不能读取 `~/.ssh`、`~/.aws`、`~/.gnupg`、`~/.config/gh`、浏览器 Cookie、应用的数据文件夹以及其他代理的登录文件。每个代理只读取自己的登录信息。
- **连接**：{{ui:sandbox.settings.network}} 打开时（默认），代理只能通过应用的代理服务器访问外部。只有代理的 API 地址和您在 {{ui:sandbox.settings.hosts}} 中填写的地址会直接通过。

### Windows（实验性） {#sandbox-windows}
{{platform:windows}} 无需管理员权限。代理的 CLI 使用低完整性 (Low integrity)、写入受限的令牌，在无法触及其他窗口和剪贴板的作业对象中运行。设置框会显示 {{ui:sandbox.settings.experimental}} 标记和 {{ui:sandbox.settings.guarantees}} 列表。

**开启前批准**：打开 {{ui:sandbox.settings.enabled}} 并点击 {{ui:sandbox.settings.save}} 后，会先列出要更改的文件夹权限。工作区文件夹会添加低完整性标签和写入条目，`.git/config`、`.git/hooks`、`.git/info` 和指令文件会添加写入拒绝条目，`~/.ssh`、`~/.aws` 等机密文件夹会添加禁止读取标签，各代理的文件夹（`~/.claude`、`~/.codex` 等）只允许该代理写入。点击 {{ui:sandbox.windows.approve}} 之前不会更改任何内容。所有更改都会记录；关闭沙盒并保存会撤销该工作区的更改（多个工作区共用的机密文件夹标签在最后一个工作区关闭时撤销）。卸载应用前请点击 {{ui:sandbox.windows.undoAll}}。

**无法阻止的内容**：
- 连接允许列表仅为建议级别。只有遵循代理设置的程序会经过列表和卡片，忽略代理直接连接的程序无法阻止。
- 开启时不存在的指令文件（新建的 `AGENTS.md` 等）可以被修改。
- 可以读取其他代理的登录文件（写入会被阻止）。浏览器配置文件不关闭。
- 带低完整性标签的文件夹也可被此电脑上其他低完整性程序写入。
- 位于网络文件夹（`\\server\share`）或非 NTFS 驱动器上的工作区无法开启沙盒。

**代理**：Claude、Codex、Antigravity、OpenCode 和 pi 在沙盒中运行。Hermes 的程序和设置在同一个文件夹中，因此拒绝运行（绝不在沙盒外运行）。软件包缓存和临时文件使用 `%USERPROFILE%\AppData\LocalLow\MightyCode\sandbox` 下该工作区专用的文件夹。

### 允许连接 {#sandbox-allow}
代理要连接不在列表中的地址时，输入框上方会出现 **{{ui:sandbox.network.cardTitle}}** 卡片。
- {{ui:sandbox.network.allowOnce}}：在本次运行结束前允许。
- {{ui:sandbox.network.allowAlways}}：加入工作区的允许列表并允许。
- {{ui:sandbox.network.deny}}：阻止。5 分钟内未答复也会阻止。

被阻止的操作会在进度中留下一行，并在手机上的同一窗格和设置的 {{ui:sandbox.settings.blocked}} 列表中连同原因一起显示。手机上也可以答复卡片（{{ui:sandbox.network.allowAlways}} 仅限 Mac）。

### 审查代理 {#sandbox-reviewer}
打开 {{ui:sandbox.settings.reviewer}} 后，每当出现批准卡片或连接卡片时，只读代理（默认为 Claude 的 haiku）会先查看。
- 它只会自行允许安全的操作：读取文件、修改工作区内的文件、构建和测试命令、连接包仓库。
- 它不能允许写入工作区之外或危险的命令，只能拒绝或交给您。
- 20 秒内未答复或出错时不会允许，而是询问您。
- 每次判断都会在窗格中留下一行。期间卡片仍然显示，您可以先答复，您的答复优先。
- 只有您自己的话才算许可。审查代理的文字从不算作许可。审查运行也会产生费用，并计入用量。

### 凭据保管库 {#sandbox-vault}
让智能体使用 API 令牌等密钥，而永远看不到它。在沙盒设置的 {{ui:vault.title}} 中点击 {{ui:vault.new}}，填写名称(`github`)、发送到的主机(`api.github.com`)、请求头(`Authorization: Bearer {secret}`，可选)和密钥。密钥只保存在操作系统钥匙串(Mac 钥匙串、Windows DPAPI)中，不会再出现在设置文件或界面上。整个应用只有一个保管库，适用于所有开启网络限制的沙盒工作区的运行。
- 运行只会拿到 `MIGHTY_VAULT_<名称>`(占位值 `mighty-vault-placeholder-<名称>`)和 `MIGHTY_VAULT_<名称>_URL`(代理的中继地址)。真实值不会出现在运行的环境、对话或日志中。
- **中继地址(HTTPS)**: 发往 `$MIGHTY_VAULT_GITHUB_URL/user` 的请求，由代理通过 TLS 发送到 `https://api.github.com/user`，同时填入请求头并替换请求头值中的占位值。中继地址带有每次运行新生成的随机密钥，因此这台电脑上的其他程序无法使用。请使用环境变量，不要自己写地址。对于 HTTPS API，请把工具的基础地址改为此地址。中继发往第一个普通主机(非通配符)。
- **明文 HTTP**: 经过代理的 `http://` 请求，只有在主机写明端口时(`intranet.local:80`)才会填入。明文可能在网络上被看到。
- **HTTPS 隧道(CONNECT)**: 已加密，代理无法填入。应用不拦截 TLS，因此这样发送的占位值会原样到达。
- 发往未登记主机的占位值不会被替换，并在应用日志中留下不含密钥的警告。填入密钥的请求的响应中若含有密钥，会以同样长度的 `*` 遮盖后返回(请求未压缩的响应)。请求正文和 URL(查询字符串)中的占位值不做更改，因为服务器可能记录 URL 并将其返回。不支持通过 URL 接收密钥的 API，只支持通过请求头接收的 API。

### 限制 {#sandbox-limits}
- 终端窗格的命令、SSH 工作区（代理在远程机器上运行）和远程工作区不使用沙盒。
- {{platform:windows}} Windows 沙盒比 Mac 的弱。请参阅 [Windows](#sandbox-windows)。
- 在沙盒中的运行会随应用关闭而结束，不会在后台继续。
- macOS 的 `sandbox-exec` 已被 Apple 弃用。没有它时，开启了沙盒的工作区会拒绝运行；关闭沙盒后即可运行。
- 将登录信息保存在钥匙串中的代理（Claude、Codex、Antigravity）可以读取登录钥匙串。其他应用的项目由 macOS 另行询问。
- 凭据保管库只适用于开启网络限制的运行。关闭时没有代理，也不会提供占位值。
