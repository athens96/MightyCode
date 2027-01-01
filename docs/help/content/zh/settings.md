---
title: 设置
order: 9
section: settings
---
通过{{ui:menu.settings}}（{{kbd:⌘,}}）或侧边栏底部的设置按钮打开。在左侧选择标签页，用{{ui:settings.closeButton}}按钮或{{kbd:Esc}}关闭。设置会记住你上次查看的标签页。标签页的顺序是{{ui:settings.nav.general}}、{{ui:settings.nav.models}}、{{ui:settings.nav.styles}}、{{ui:settings.remote.navTitle}}、{{ui:settings.nav.companion}}、{{ui:settings.nav.tools}}、{{ui:settings.nav.about}}、{{ui:settings.nav.labs}}。

## 通用 {#general}
在{{ui:settings.nav.general}}标签页的{{ui:settings.display.sectionTitle}}中更改应用的外观。
- {{ui:settings.display.themeLabel}}：{{ui:settings.display.themeDarkWindows}}或{{ui:settings.display.themeLightWindows}}。也可以用侧边栏底部的按钮切换。
- {{ui:settings.display.languageLabel}}：应用的语言。请参阅[更改语言](getting-started.md#language)。

![[settings-general]]

### 文字大小与字体 {#text}
在同一标签页的 {{ui:settings.text.sectionTitle}} 中更改整个应用的文字。
- {{ui:settings.text.sizeLabel}}：在 85% 到 150% 之间选择。对话、输入框、侧边栏、设置和终端会一起放大或缩小。
- {{ui:settings.text.uiFontLabel}}：应用界面的字体，例如侧边栏、菜单、按钮和设置。从这台电脑上安装的字体中选择；{{ui:settings.text.fontSystem}} 是操作系统的默认字体（Mac 上为 macOS 字体，Windows 上为 Segoe UI）。
- {{ui:settings.text.transcriptFontLabel}}：代理的回复、你发送的消息、输入框以及 Mighty 卡片和看板正文的字体。选择 {{ui:settings.text.sameAsInterface}} 时跟随界面字体。
- {{ui:settings.text.codeFontLabel}}：代码块、行内代码、工具输出和命令行以及终端窗格的字体。只列出等宽字体：已安装的等宽字体，以及已安装的 JetBrains Mono、D2Coding、Fira Code、Cascadia Code、Cascadia Mono、Consolas 等编程字体。最上面的默认值在 Mac 上代码使用 SF Mono、终端使用 Menlo，在 Windows 上使用 Cascadia Mono（没有时用 Consolas）。在 Mac 上，所选字体被删除时，终端会改回 Menlo。已打开的终端也会立即更改。路径、版本、数量等应用界面中的等宽文字仍使用系统等宽字体。
- 每种字体下方都会用该字体显示一行预览。
- {{ui:settings.text.reset}} 按钮把大小和三种字体恢复到最初的状态。

在 Mac 上也可以用“显示”菜单中的 {{ui:menu.textBigger}}（{{kbd:⌘=}}）、{{ui:menu.textSmaller}}（{{kbd:⌘-}}）和 {{ui:menu.textActualSize}}（{{kbd:⌘0}}），在 Windows 上用 {{kbd:Ctrl+=}} / {{kbd:Ctrl+-}} / {{kbd:Ctrl+0}} 更改大小（在 Windows 上光标位于终端窗格时，这些键由终端使用）。更改会立即生效，重新打开应用后仍然保留。

### 代理窗格 {#agents}
同一标签页的{{ui:settings.agents.sectionTitle}}中是与代理窗格有关的设置和按键说明。
- {{ui:settings.display.statusLineToggle}}：运行 Claude 设置中的状态栏命令，并将结果显示在输入框下方。
- {{ui:settings.delegation.toggle}}：默认开启。Claude 窗格可以在各自的 worktree 中打开子窗格，在运行中的 Claude 窗格里按 {{kbd:⌘Enter}} 会在新的子窗格中运行你的请求。请参阅[Mighty 编排](delegation.md#enable)。
- {{ui:loop.host.settings.toggle}}：默认关闭。打开后侧边栏会出现 {{ui:loop.ui.tab}} 标签页，发送菜单中会出现 {{ui:loop.ui.sendMenu}}。设定目标和完成标准后，应用会反复让代理修复，直到所有标准通过。请参阅[循环](loops.md#enable)。
- {{ui:settings.agents.checklistToggle}}：默认开启。开启时会附上一条简短指示，请 Gemini、Codex、opencode 和 Hermes 在工作时留下计划（清单），进度面板就会显示真正的计划步骤。窗格中的请求只保留你输入的内容。关闭时或没有收到计划时，面板把智能体正在做的事显示为步骤（[Mighty 视图](agent-pane.md#diagram)）。
- {{ui:settings.editor.label}}：{{ui:editor.open}}启动的编辑器。可选择自动(找到的第一个)、此电脑上找到的编辑器或{{ui:settings.editor.system}}。每次打开设置都会重新查找([在编辑器中打开](terminal-files-browser.md#open-in-editor))。
- 下方是按键说明：按 {{kbd:Enter}} 发送，按 {{kbd:Shift+Enter}} 换行。拖动标签页可与其他标签页合并，拖到边缘可拆分。命令运行窗格是交互式终端，在 Mac 上打开登录 shell，在 Windows 上打开 PowerShell（没有时为 cmd）。
- Issue 跟踪器(GitHub、Linear、Jira、GitLab、MightyWork)不在设置窗口中连接，而是按工作区在侧边栏工作区菜单的 {{ui:integrations.menu.settings}} 中连接。参见[从 Issue 开始](delegation.md#issues)。

### 终端 {#terminal}
在同一标签页的 {{ui:settings.terminal.sectionTitle}} 项中设置终端窗格的 {{ui:settings.terminal.predictionLabel}}。在 SSH 远程这类响应较慢的终端中，不等服务器回显，先以淡色显示输入的字符。服务器输出到达后，会在原处画出实际的字符。
- {{ui:settings.terminal.predictionOff}}：默认值，不做预测。
- {{ui:settings.terminal.predictionAuto}}：测量输入的字符返回所需的时间，只在较慢时（平均超过 60ms）显示。像本机 shell 这样快的终端不会显示。
- {{ui:settings.terminal.predictionAlways}}：能显示时总是显示。
- 密码这类不显示在屏幕上的输入、vim 等全屏程序、隐藏光标的程序（如 Claude Code 这样的 TUI）中不显示。按 Enter 之后，在服务器回显第一个字符之前不画预测，因此没有回显的输入不会出现在屏幕上。行右侧有文字时（如自动补全建议）或到达行尾时也不画。
- 更改从每个终端窗格输入下一个字符时开始生效。预测的字符只画在屏幕上，不会进入 shell 的输出，也不会进入 `mighty pane read` 读取的内容。

### 语音输入 {#voice}
同一标签页的{{ui:settings.voice.sectionTitle}}用于配置语音听写和语音朗读。代理输入框（Mac 为 {{kbd:⇧⌘M}}，Windows 为 {{kbd:Ctrl+Shift+M}}）、循环创建面板和机器人记忆输入框中都提供麦克风按钮。
- {{ui:settings.voice.enabledToggle}}：默认开启。关闭后会隐藏输入框和面板中的麦克风按钮。
- {{ui:settings.voice.languageLabel}}：语音识别语言。默认跟随应用语言，也可手动选择韩语、英语、日语或中文。
- {{ui:settings.voice.engineLabel}}：可在自动（已就绪时优先本地 Whisper，否则使用系统引擎）、本地 Whisper 和系统内置引擎之间选择，下方会显示当前引擎是在设备端还是服务器运行。Mac 使用 Apple 语音识别或本地 `whisper-cli`；Windows 使用 Windows 语音识别，在网页语音识别不可用或缺少语音语言包时会显示 {{kbd:Win+H}} 提示。
- {{ui:settings.voice.handsFreeToggle}}：默认关闭。开启后，停止说话约 1.5 秒会自动发送，按 {{kbd:Esc}} 可取消。
- {{ui:settings.voice.readAloudToggle}}：默认关闭。开启后，代理完成最终回复时会自动朗读，朗读期间可点击 {{ui:voice.readAloud.stop}} 停止。手机应用设置中也提供相同开关，手机审批卡片支持点击麦克风按钮后简短说出“允许”或“拒绝”。
- {{ui:settings.voice.whisperTitle}}：可在设置中直接下载或删除官方 `whisper.cpp` GGML 模型（`base`、`small`、`large-v3-turbo`）。韩语识别建议使用 `small` 或更大的模型。模型在下载完成时通过一次固定 SHA-256 校验后才会保存到 `~/.mightycode/models`，并在旁边的 `.verified` 辅助文件中记录校验哈希、大小和修改时间，重启后无需重新计算大文件哈希。手动复制的模型可点击 {{ui:settings.voice.modelVerify}} 在后台校验，上方也会显示是否已安装 `whisper-cli`。

### 后台任务 {#background}
在同一标签页的{{ui:daemon.settings.sectionTitle}}中开启{{ui:daemon.settings.toggle}}时，退出应用或因自动更新重启时，代理运行和终端都不会停止。默认开启。
- 开启后，应用会把自己的可执行文件作为没有窗口的后台机器人启动（`MightyCode --daemon`）。每个数据文件夹只运行一个，之后启动的代理运行（Claude、Codex、Antigravity、pi、opencode、Hermes）和终端窗格的 shell 由它负责。窗格、记录和批准卡片仍由应用绘制。
- 退出时，对话框会分别显示运行中的智能体数量和使用中的终端数量。仅有 shell 在等待命令的终端不计入。在终端中直接启动的 Claude 等程序即使正在等待输入，也会计入使用中的终端。无法确认状态的终端会单独列出。
- 选择 **{{ui:daemon.quit.keep}}** 会让任务继续运行，下次打开应用时会重新连接。选择 **{{ui:daemon.quit.stopAll}}** 会结束智能体运行和终端会话。选择 **{{ui:daemon.quit.cancel}}** 会返回应用。没有任务运行时，应用会直接退出。自动更新重启时也会保留任务。
- 重新打开应用即可接着使用。代理窗格会从应用关闭期间的输出接着显示，等待中的批准和提问卡片（包括 pi 的对话框以及 opencode、Hermes 的提问）也会再次显示，可在该窗格中作答。[委派的子窗格](delegation.md)也会继续，结束时报告和 worktree 流程照常交给父窗格。终端窗格打开时会取回原来的 shell 和屏幕记录（最近 2MB）。后台机器人为每次运行保留最近 8MB 的输出。
- 设置中的状态行显示后台机器人的 PID、包含空闲 shell 的进程数和保留的输出大小。{{ui:daemon.settings.stop}}按钮会结束后台机器人及其中的全部任务。没有运行中的任务也没有连接的应用时，后台机器人会在 10 分钟后自行退出。

> [!note]
> 会继续的是所有代理的运行和终端窗格。Shell 命令运行和在沙盒中的运行会在关闭应用时停止。重新接上的运行仍可使用 Mighty 连接（终端和委派工具、活动显示）。关闭应用前刚开始的工具行或回答可能只显示结尾部分；关闭应用前 Antigravity 被拒绝的操作不会出现在本轮结束后的权限卡片中。等待中的请求太大、无法交给下一个应用时，会在关闭应用时以拒绝作答，并在窗格中说明。后台机器人异常结束时，其中的任务也会结束，窗格显示为已停止。更新后后台机器人与应用版本不同时，应用不会连接，而是询问是否停止早期后台机器人的任务。只有这台电脑上的同一用户才能连接后台机器人（Mac 上是权限为 0600 的套接字，Windows 上是只有当前用户能打开的命名管道，令牌位于数据文件夹的 `daemon/token`）。

### 任务运行时不自动睡眠 {#keep-awake}
同一栏中的{{ui:settings.keepAwake.toggle}}开启时，代理工作期间电脑不会自动进入睡眠。默认开启，**仅在接通电源时**生效。
- 只要有一个代理窗格、机器人、循环、委派的子窗格或对比运行正在这台电脑上进行，就会阻止睡眠。等待批准或回答的运行也算进行中，因此这期间可以从手机或网页作答。仅仅打开着的终端窗格不计入。
- 最后一个运行结束约 30 秒后，电脑会按原来的设置睡眠。拔掉电源、关闭开关或退出应用时会立即解除。
- 只阻止因无人使用而发生的自动睡眠。屏幕照常关闭。

> [!warning]
> 以下情况电脑仍会睡眠，任务也会停止：合上笔记本盖子、使用电池供电、手动选择睡眠。只退出应用、由[后台机器人](#background)继续任务期间也不会阻止睡眠。这时请让应用保持打开，或更改操作系统的睡眠设置。

### 无窗口运行（服务器） {#server}
可以不打开窗口而运行完整的 Mighty Code（手机连接、远程镜像、`mighty` 命令、计划和触发器、后台机器人连接）。适合从手机或脚本使用一台保持登录的 Mac 或 PC。
- `mighty server start` 以无窗口方式启动应用（`MightyCode --server`，与后台机器人的 `--daemon --headless` 不同），等待应用响应后以 JSON 显示状态。在 Mac 上不显示 Dock 图标和菜单栏。
- `mighty status`、`mighty agent new`、`send`、`wait` 等命令照常使用。`mighty server status` 显示是否有窗口、版本、PID 和运行时间。
- 需要窗口时再次打开应用（Mac 上从 Dock 或 Finder，Windows 上再启动一次应用）。同一数据文件夹不会同时运行两个应用，正在运行的服务器会打开它的窗口。`mighty server show` 也一样。关闭这个窗口后服务器仍以无窗口方式继续运行，按 ⌘Q 会让你在{{ui:server.quit.closeWindow}}和{{ui:server.quit.stop}}之间选择。
- `mighty server stop` 像平常一样退出应用。打开{{ui:daemon.settings.toggle}}时后台机器人中的任务继续运行，加上 `--stop-all` 则一并停止。Mac 上的 SIGTERM 和 Windows 上关闭控制台也是同样的退出。
- 打开{{ui:daemon.settings.sectionTitle}}中的{{ui:server.settings.loginToggle}}后，登录时会以服务器方式启动（Mac 上是 `~/Library/LaunchAgents` 中的 LaunchAgent，Windows 上是当前用户的 Run 注册表项）。默认关闭，从下次登录起生效。

> [!note]
> 终端窗格的 shell 在窗口第一次显示该窗格时启动（与带窗口启动时相同）。关闭窗口后已在运行的 shell 会继续运行，可以用 `mighty pane read` 读取。遇到需要你确认的事（例如批准手机连接）时会打开窗口。

## 模型 {#models}
在{{ui:settings.nav.models}}标签页的{{ui:settings.phaseModels.sectionTitle}}中，为整台电脑设置各工作阶段使用的模型。阶段包括{{ui:settings.phaseModels.phase.planning}}、{{ui:settings.phaseModels.phase.execution}}、{{ui:settings.phaseModels.phase.review}}和{{ui:settings.phaseModels.phase.subagents}}。
- 保持{{ui:settings.phaseModels.defaultOption}}时，由 CLI 决定。
- {{ui:settings.phaseModels.paneModel}}会使用窗格模型按钮中选择的模型。
- 列表中没有的模型名称，可以在{{ui:settings.phaseModels.registeredTitle}}中{{ui:settings.phaseModels.addButton}}。如果该模型支持思考强度，请打开{{ui:settings.phaseModels.supportsEffortLabel}}。

![[settings-models]]

## 风格 {#styles}
在{{ui:settings.nav.styles}}标签页中管理风格列表：从文件注册风格、检查内容后允许或阻止。列表不对时，请点击{{ui:settings.styles.rescanButton}}按钮。把指针放在风格名称上，可以看到它的 ID、哈希和数量。详情请参阅[风格](styles.md#custom)。

![[settings-styles]]

## 远程连接 {#remote}
在{{ui:settings.remote.navTitle}}标签页中，让其他电脑（Mac、Windows）或手机使用这台电脑的工作区，或打开其他电脑的工作区。顶部的说明下方有三个标签页。
- {{ui:settings.remote.shareTitle}}：用顶部状态行旁的{{ui:settings.remote.startSharing}} / {{ui:settings.remote.stopSharing}}按钮开关共享。选择{{ui:settings.remote.pickWorkspaces}}，并在下方的{{ui:settings.remote.methodsTitle}}中查看{{ui:settings.remote.viaPairing}}和{{ui:settings.remote.viaTailscale}}两行。请参阅[共享这台电脑](remote.md#share)。
- {{ui:settings.remote.connectTitle}}：用配对链接或 Tailscale 地址连接其他电脑，并在下方的{{ui:settings.remote.connectionsTitle}}列表中管理连接。请参阅[连接其他电脑](remote.md#connect)。
- {{ui:settings.remote.phoneTab}}：连接手机。请参阅下方的[手机](#mobile)。

{{platform:windows}} {{ui:settings.remote.shareTitle}}和{{ui:settings.remote.phoneTab}}标签页下方有{{ui:settings.remote.firewallTitle}}。请参阅[Windows 防火墙](remote.md#firewall)。

### 手机 {#mobile}
在{{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}}标签页中允许手机连接、用二维码连接手机，并管理已连接的设备。不需要另外准备中继。请参阅[手机远程](phone.md#pair)。折叠的{{ui:settings.advancedTitle}}中有使用自建中继时的{{ui:settings.mobileRemote.relayLabel}}栏（带{{ui:settings.mobileRemote.applyButton}}按钮，下方显示默认地址）和{{ui:settings.mobileRemote.legacyAppsToggle}}开关。只要其中任一项改过默认值，它一开始就是展开的。

屏幕查看与控制目前暂时停用，因此设置中没有这一项（[远程屏幕](phone.md#screen)）。

## Mighty Pet 与提醒 {#companion}
在{{ui:settings.nav.companion}}标签页中设置 Mighty Pet 和完成通知。
- 开启{{ui:companion.settings.enabled}}后，宠物会显示在其他应用上方。拖动可移动宠物，每次点击会在进度和{{ui:companion.preview.title}}之间切换（仅点击不会关闭气泡），同时宠物会挥手或跳起（开启{{ui:companion.settings.motion}}后不会动）。× 只关闭气泡。点击状态栏的爪印按钮可显示或隐藏宠物，右键点击该按钮可打开状态面板。
- 开启{{ui:companion.settings.task}}后，任务开始和结束时会自动显示进度。完成提示会在 6 秒后关闭。手动打开的预览会保留。审批或问题会优先显示，点击宠物不会发送回答。处理全部请求后会返回原来的页面。
- 在**{{ui:companion.preview.title}}**中点击任务数即可查看完整列表，需要确认的任务排在前面。点击对应行可打开对话或循环。点击今天的令牌数可查看各模型用量和每台电脑上次确认的配额。已断开的电脑不计入总数。如果已连接的电脑缺少当前用量或日期、时区不同，总数显示为“–”，并按电脑分别列出用量。
- {{ui:companion.settings.previewDetails}}默认开启，会显示手动设置的对话标题、机器人名称、电脑名称及当前任务的本地结果。如需隐藏（例如共享屏幕时），请将其关闭；关闭后任务只显示类型，如机器人、对话或循环。开启时，{{ui:companion.preview.tasks}}中每一行的标题是该任务当前在做的事（进行中的步骤，没有则为请求标题或循环目标），机器人名称、类型、电脑和代理显示在其下一行。路径、地址及看似机密的内容不会显示。点击图片可放大，要查看 HTML 请点击{{ui:companion.preview.open}}。点击返回箭头可返回上一页。放大时点击宠物会回到进度。
- 在气泡中显示请求、当前任务和用时。也可以在气泡中回答批准请求（{{ui:permission.allowOnce}} / {{ui:permission.deny}}）。批准、提问和计划气泡上的图标按钮会打开对应的窗格，以便查看完整请求或自己输入答案。 点击气泡标题行最右侧的箭头，气泡会折叠到只剩标题（窗格名称、状态和用时）和代理翻页行，再点一次即展开；折叠状态在下次打开应用时保持不变，点击标题的其他位置仍会打开对应窗格。
- 气泡上方附有该窗格最近一个请求的{{ui:graph.progress.title}}卡片，内容与窗格的进度面板相同：请求编号、已完成的步骤数、状态、所有步骤以及后台任务，各自附带用时。超过八行时可在卡片内滚动查看，打开时先显示当前步骤。点击卡片标题可折叠为只剩标题，再次点击即可展开；折叠状态在下次打开应用时依然保留。点击步骤行会打开对应的窗格。没有步骤也没有后台任务的请求、气泡显示批准、提问或计划时，以及气泡关闭时，不显示卡片。
- {{ui:companion.settings.pet}}：选择宠物。可以用{{ui:companion.settings.import}}添加其他宠物，用{{ui:companion.settings.reload}}重新读取宠物列表，用{{ui:companion.settings.resetPosition}}把 Mighty Pet 位置和气泡大小恢复为初始状态。
- {{ui:companion.settings.motion}}：减少动作。
- {{ui:companion.settings.macNotifications}}（Windows 上为{{ui:windows.notifications.toggleLabel}}）：请求成功完成时发送 Mac 通知。点击通知会打开对应的窗格。通知中不包含请求或结果的内容。
- {{ui:terminalNotifications.toggle}}：在窗格上标记其终端或 CLI 发送的通知与响铃。仅当应用在后台或你正在看其他窗格时才发送系统通知。默认开启（[通知与响铃](terminal-files-browser.md#terminal-signals)）。
- 下方显示操作系统的通知权限状态，{{ui:windows.notifications.settingsButton}}按钮会打开系统的通知设置。

![[settings-companion]]

![[companion-pet]]

## 自动化与命令行 {#automation}
在 {{ui:settings.nav.companion}} 标签页的 {{ui:automation.settings.sectionTitle}} 框中，设置智能体窗格状态变化时要通知的地方。请求内容、文件内容和令牌不会发送到任何地方。
- {{ui:automation.settings.events}}：从 {{ui:automation.event.started}}、{{ui:automation.event.blocked}}、{{ui:automation.event.waiting}}、{{ui:automation.event.done}}、{{ui:automation.event.failed}}、{{ui:automation.event.stopped}} 中选择。默认打开等待、完成和失败。Webhook 和状态命令都按此通知。
- {{ui:automation.webhooks.title}}：最多添加五个 Slack、Discord 或其他 HTTPS 地址。地址保存在系统钥匙串中（Windows 为凭据管理器），界面上只显示一部分。发送的内容只有标题、状态以及工作区和窗格名称。{{ui:automation.webhooks.test}} 按钮发送测试消息。同一窗格的同一状态 5 秒内只发送一次，每个地址每分钟最多六次，服务器出错时会再试一次。
- {{ui:automation.hook.title}}：窗格进入所选状态时，在该窗格的文件夹中运行此命令。状态通过环境变量而不是参数传入：`MIGHTY_EVENT`、`MIGHTY_STATE`、`MIGHTY_PREVIOUS_STATE`、`MIGHTY_REASON`、`MIGHTY_WAITING`（正在等待的后台任务数）、`MIGHTY_PANE_ID`、`MIGHTY_PANE_TITLE`、`MIGHTY_AGENT`、`MIGHTY_WORKSPACE_ID`、`MIGHTY_WORKSPACE_NAME`、`MIGHTY_WORKSPACE_PATH`。20 秒后停止。
- {{ui:automation.api.title}}：显示能否用 `mighty` 命令控制正在运行的应用。{{ui:automation.api.rotate}} 按钮更换令牌并断开已打开的连接。

要为每个仓库设置状态命令，请写在 `.mighty.local.yaml` 中。和[其中的其他设置](delegation.md#mighty-yaml)一样，批准后才会运行，共享的 `.mighty.yaml` 中不能写。

```yaml
hooks:
  command: ./scripts/notify.sh
  on: [blocked, done, failed]   # started, blocked, done, failed, stopped
  timeoutSeconds: 20            # 1-300
```

### mighty 命令 {#cli}
在 Mac 上，用 {{ui:menu.workspace}} 菜单中的 {{ui:shellCommand.install}} 安装 `~/.local/bin/mighty`。`mighty`、`mighty 文件夹`、`mighty "请求"` 仍像以前一样打开文件夹；与命令同名的文件夹用 `mighty ./status` 打开。下面的命令连接正在运行的应用，并以 JSON 回答。更新应用后，下次启动时已安装的 `mighty` 也会换成新版本。你修改过的脚本、符号链接和其他程序的 `mighty` 保持不变；如果这样的 `mighty` 不认识新命令，请从菜单重新安装。

在 Windows 上，`mighty` 命令是安装文件夹中的 `bin\mighty.exe`。安装程序的“将 mighty 命令添加到 PATH”（默认开启）会把该文件夹加入你的用户 PATH。如果应用只通过自动更新获得，请在 {{ui:settings.nav.companion}} 标签页的 {{ui:automation.api.title}} 中按 {{ui:shellCommand.windows.addPath}}。之后在新打开的 cmd、PowerShell、Windows Terminal 中使用与 Mac 相同的命令：参数、管道（`| jq`、`> out.json`、用 `-` 读取标准输入）、退出码和 Ctrl+C 都会原样传递。打开文件夹（`mighty 文件夹`）目前只在 Mac 上可用。像 `MightyCode.exe --cli status` 这样直接调用应用也会在控制台显示输出，但 shell 不会等待它，输出可能出现在提示符之后，所以请使用 `mighty`。

```sh
mighty status                                   # 工作区、窗格、状态、提醒、worktree、端口范围
mighty workspace list
mighty pane list --workspace <id>
mighty pane read <pane> --lines 100
mighty agent new --workspace <id> --agent codex --worktree
mighty agent send <pane> "修复测试"
mighty agent wait <pane> --until done --timeout 600
mighty pane wait-output <pane> --regex "passed|failed" --timeout 300
mighty events --type pane.state
mighty server start                             # 无窗口启动 (status, show, stop [--stop-all])
mighty bot list                                 # 机器人及其计划和触发器 (bot new|update|pause|resume|run)
mighty bot doctor --fix                         # 机器人安全与健康检查 (--fix 只删除隐藏字符)
mighty event emit release.done --data '{"version":"0.6.3"}'   # 运行等待此事件的触发器
```

- 窗格 id 就是应用自己的 id，不会改变。状态为 `idle`、`running`、`blocked`（等待批准或回答）、`waiting`、`done`、`failed`、`stopped`。
- `waiting` 表示代理的本轮已结束，但它启动的后台代理或命令仍在运行。窗格标题栏和侧边栏、手机上的窗格列表和详情页以及宠物进度卡都会显示 {{ui:session.state.waiting}} 和各类等待对象的数量。审批请求和问题会优先显示。此时窗格尚未完成，所以 `agent wait --until done` 会一直等到后台任务结束、窗格真正完成。`pane.state` 事件和 `pane list` 在 `waiting` 中带有 `agents`、`commands`、`others`、`total` 数量。
- `agent send` 与在输入框中发送相同：窗格忙时会进入队列。给出 `-` 时从标准输入读取。
- `agent wait` 和 `pane wait-output` 只在状态或输出变化时唤醒。`pane wait-output` 逐行查看开始等待之后的新输出。
- `pane read` 和输出中看起来像密钥的行会被隐藏。`events` 每行写一个事件（`pane.state`、`attention`、带费用的 `run.completed`）。
- 退出码：成功 0，错误 1，超时 2。
- 只有这台电脑上的同一用户可以连接（Mac 上是权限 0600 的套接字，Windows 上是只有当前用户能打开的命名管道），每个请求都需要数据文件夹中 `control/token` 的令牌。连接用 `--profile` 启动的应用时，使用 `mighty --profile <文件夹> status`。
- 在 Windows 上，如果应用以管理员身份运行，`mighty` 也只能从以管理员身份打开的终端连接。普通终端会说明原因并以退出码 1 结束（否则你账户中的任何程序都能以管理员身份驱动代理）。管理员终端也能连接普通应用。其他用户账户即使是管理员也无法连接。

### 计划与触发器 {#schedules}
在 {{ui:settings.nav.companion}} 标签页的 {{ui:automation.jobs.sectionTitle}} 框中，可以在设定的时间或事件发生时启动代理工作。选择工作区后，会显示它的计划和触发器、下次运行时间和上次结果。顶部显示今日花费、每日预算和今日自动化摘要。
- **计划**：用 5 字段 cron（`0 9 * * 1-5`）或 RRULE 子集（`FREQ=DAILY|WEEKLY|HOURLY`、`BYHOUR`、`BYMINUTE`、`BYDAY`）设定。使用这台电脑的时区；因夏令时被跳过的时间会在切换后立即运行一次，出现两次的时间只在第一次运行。
- **{{ui:automation.form.precheck}}**(`precheck`):到预约时间先在工作区文件夹中运行的 shell 命令(60 秒)。只有以 0 退出时才调用代理;其他代码视为无事可做而安静跳过,未能完成则连同原因跳过。{{ui:automation.jobs.runNow}} 不经检查直接运行。`.mighty.yaml` 的 `precheck` 相同,更改后需要重新批准。
- **触发器**：GitHub（PR 打开、请求审查、CI 失败、发布版本、PR 合并、issue 打开；可用 `owner/name` 直接指定仓库）、Linear（问题进入所选状态）、Webhook、常驻检查（每隔几分钟运行一个 shell 命令，只有输出变化时才唤醒代理，最多到每日上限）、{{ui:automation.kind.folder}}（投放区）、{{ui:automation.kind.web}}（见下文），以及 MCP 轮询（见下文）。GitHub 通过已登录的 `gh` 账号最多每 5 分钟检查一次，没有变化或断网时会降低频率。Linear 使用工作区已连接的 Linear。
- **{{ui:automation.kind.folder}}**：当指定文件夹（留空则为机器人目录下的 `inbox/`）中新增或修改文件（`folder.file_added`、`folder.file_changed`）时唤醒机器人。支持扩展名与通配符过滤（`*.pdf, *.png, *.md`）、写入防抖等待（1~60 秒，默认 4 秒）和子文件夹监听。基于系统文件事件，空闲时零轮询，自动忽略临时文件（`.DS_Store`、`.crdownload`、`.part` 等）、机器人自身写入的文件以及指向外部的符号链接。机器人运行期间进入的文件会在运行结束后投递：从运行前就有的文件移入的、机器人没有使用工具期间出现的文件（浏览器下载、截图、新保存的文档），以及在工具运行期间出现但带有下载或截图标记的文件，都视为你放入的。机器人的工具调用点名的文件，以及工具运行期间出现且没有此类标记的文件，视为机器人生成的，不会投递。机器人未点名而生成的文件（解压缩、通配符 `cp -p`）可能误触发一次。默认应用 `oncePer: subject`（路径+内容哈希），选择主目录或系统目录时会给出警告。变量：`{{file.name}}`、`{{file.path}}`、`{{file.ext}}`、`{{file.size}}`。
- **{{ui:automation.kind.web}}**：无需命令行，每隔 15 分钟至 24 小时（默认 60 分钟）检查公开的 `http(s)` 网页或 RSS/Atom 订阅，在正文变化或有新条目（`web.page_changed`、`web.feed_item`）时触发。支持自动识别、网页和订阅模式，可选 CSS 区域（`main`、`#notices` 等）与关键词过滤，支持 `ETag`/`Last-Modified` 及失败退避。对 DNS 解析结果及每次重定向都屏蔽内网、回环和元数据 IP，正文限制在 512KB 内，并应用外部来源标记（`event.outside=true`）与 `<<<...>>>` 提示词注入防护。变量：`{{web.url}}`、`{{web.title}}`、`{{web.summary}}`、`{{web.diff}}`。
- **事件**：接收用 `mighty event emit <名字> --data '{"version":"0.6.3"}'` 发送的事件（像 `release.*` 这样末尾加 `*` 则接收所有以此开头的事件）。`scripts/release.py` 在发布完成后发送 `release.done`。
- **机器人链**：其他机器人（`@名字`，任意机器人用 `@*`）的请求完成或失败时运行。机器人不会唤醒自己，链最多两级。
- **{{ui:automation.form.where}}**：任何触发器都可以加条件，只对满足全部条件的事件运行。在表单中每行填写{{ui:automation.form.whereField}}、{{ui:automation.form.whereOp}}和{{ui:automation.form.whereValue}}，用{{ui:automation.form.whereAdd}}添加一行（最多 16 行）。字段是事件的值（`author`、`base`、`labels`、`pr.title`、`data.键`）或所有事件都有的 `type`（事件类型，如 `github.pr.opened`）、`subject`（关于什么，如 `PR#412`、`issue#7`、`run-123`）、`source`（`github:owner/repo`、`linear`、`webhook:<名称>`、`check`、`app`、`bot:@名称`）和 `actor`。比较方式有 `eq`（相等）、`in`（逗号分隔的值之一）、`has`（`labels` 这类逗号分隔的列表包含该值）、`matches`（正则表达式）及其相反的 `not_eq`、`not_in`、`not_has`、`not_matches`，不区分大小写。事件没有的字段不满足 `eq`、`in`、`has`、`matches`，满足 `not_` 形式。打开某行的{{ui:automation.form.whereIfPresent}}后，没有该字段的事件会通过这个条件（`.mighty.yaml` 中写作 `base: { eq: main, if_present: true }`，列表中显示为 `base?=main`）。以前按作者、分支、标签的筛选会显示为含义相同的条件（`author not_eq 名字`、`base eq main`、`labels has 标签`），其中作者和分支条件打开了{{ui:automation.form.whereIfPresent}}，因此和以前一样，不会挡住没有该值的事件（如审查请求）。
- **读取 Webhook 正文**：Webhook 触发器从 JSON 正文读取事件的 type、subject、标题、链接、actor 和更多字段。在{{ui:automation.form.preset}}中选择通用（`webhook.received`）、GitHub（用 `X-GitHub-Event` 头和 `action` 生成 `github.pull_request.opened` 这样的 type，用 PR 或 issue 编号生成 `PR#7` 这样的 subject，并给出 `author`、`base`、`labels` 字段）或 MightyWork（把 `{"event": "task.stage_changed", "task": {"key": "MC-12", "stage": …, "previous_stage": …}, "actor": …}` 这样的正文生成为 `mightywork.task.stage_changed`，subject 为任务键，并有 `task.from`、`task.to`、`task.labels`、`task.version` 字段），也可以在各项中直接填写以覆盖预设。位置可以是 `/task/key` 这样的 JSON 指针、`task.key` 这样的点路径，或含 `{{…}}` 的文字（如 `PR#{{pull_request.number}}`）；`a || b` 取第一个非空值。type 按写下的文字作为名称，只有 `{{…}}` 部分从正文读取（`deploy.{{env}}`）。正文的值也始终可用 `data.键` 读取。
- **MCP 轮询**：{{ui:automation.kind.mcp}}触发器每隔几分钟（至少 2 分钟，默认 5 分钟）调用 MCP 中心中注册的 HTTP MCP 服务器的工具，并把结果中的项目列表（`/tasks` 这样的位置，按 `key` 这样的键）与上次比较。第一次只记录基准，不运行任何东西。新的键是 `<前缀>.created`，关注的字段变化是 `<前缀>.<字段>_changed`（旧值 `<名称>.from`，新值 `<名称>.to`），标签这类列表字段新增值是 `<前缀>.labeled`，移除值是 `<前缀>.unlabeled`（该值为 `label`；列表字段不产生 `_changed`，所以一个标签只触发一次）；从列表中消失的项目和没有键的项目会被忽略。source 是 `mcp:<服务器>`，subject 是项目键，项目的值以 `<名称>.*` 字段（如 `task.stage`）提供。服务器按名称查找，登录沿用 MCP 中心的方式（配置中的头、中心的 OAuth 登录、bearer 令牌变量、Claude Code 自己的登录，依次尝试）；以命令方式运行的 stdio 服务器无法轮询。找不到服务器、需要登录或没有该工具时，触发器行会显示原因，原因每次变化时在[{{ui:notice.tab.events}}](agent-pane.md#notices)标签中记录一次，下次检查也会逐渐推迟（最长 1 小时）。{{ui:automation.form.preset}}中的 MightyWork 用 `mightywork` 服务器的 `list_tasks`（`{"project": "<键>", "limit": 100}`）读取任务，关注 `stage` 和 `tags`，生成 `mightywork.task.created`、`mightywork.task.stage_changed`、`mightywork.task.labeled`、`mightywork.task.unlabeled`：请在参数的 `project` 中填写项目键。轮询只读取：只调用名称以 `list_`、`get_`、`search_`、`read_`、`query_`、`find_`、`fetch_` 开头的工具，服务器标记为 `readOnlyHint: false` 的工具无论名称如何都不调用；其他工具需开启{{ui:automation.form.allowWrite}}（`allowWrite: true`）才会调用。
- **{{ui:automation.form.do}}**（`do`）：触发器和计划要做的事。`ask`（默认）：像以前一样把提示发送到新窗格或机器人。`develop`：在自己的 worktree 中开发。机器人的任务会像从输入框在新 worktree 中运行请求那样，在新 worktree 中建立该机器人窗格的子窗格；其他任务则建立带自己 worktree 的新窗格。请求会附上“在此 worktree 中工作、运行测试、提交，`with.pr`（默认开启）时打开 PR”的步骤；只有 `with.merge: true` 时才会在检查通过后合并 PR。它不会在工作区文件夹本身工作，因此无法创建 worktree（不是 git 仓库或处于验证模式）时记为失败。结束后会发出 `bot.develop.done` 或 `bot.develop.failed` 事件（subject 为原事件的 subject，带 `develop.pr`、`develop.branch` 字段），可用 `event: bot.develop.*` 触发器接着处理。`run`：只让它原样运行 `with.command`（`/release {{task.version}}`、`python3 scripts/foo.py`）这一条并报告结果。应用不会自己运行命令，而是由代理以自己的权限运行；事件中缺少 `{{…}}` 的值时不运行。`emit`：用 `with.event` 和 `with.data`（值可用 `{{…}}`）发送另一个应用事件；产生事件的动作最多连续三次。计划没有可用于批准的策略，因此不能使用 `run` 和会合并的 `develop`。
- **{{ui:automation.form.policy}}**（`policy`）：每个触发器可设 `approve`（批准；`run` 和会合并的 `develop` 默认开启，可以关闭）、`oncePer: subject`（同一个 PR 或任务不运行两次，记住最近 1000 个）、`concurrency`（同时运行数；`develop` 和 `run` 默认 1，超出的事件最多 10 个排队依次运行，其余跳过）、`cooldownMinutes`（上次开始后休息的分钟数）、`dailyCap`（每日开始次数上限）、`maxRuns`（总共运行几次）和 `until`（接收事件到何时：`2026-12-05`、`2026-12-05 18:00` 或 RFC 3339）。需要批准时，通知箱 [{{ui:notice.tab.events}}](agent-pane.md#notices) 标签顶部会出现批准卡片，并通知系统和手机一次。每次跳过或等待的原因都会留在该标签中。用法见[配方](agent-pane.md#recipes)。
- **提示变量**：在提示中使用 `{{pr.title}}`、`{{pr.url}}`、`{{pr.author}}`、`{{ci.url}}`、`{{release.tag}}`、`{{issue.title}}`、`{{file.name}}`、`{{file.path}}`、`{{file.ext}}`、`{{file.size}}`、`{{web.url}}`、`{{web.title}}`、`{{web.summary}}`、`{{web.diff}}`、`{{data.version}}`（事件或 Webhook 的 JSON）、`{{bot.handle}}`、`{{bot.answer}}`，以及所有事件的 `{{event.type}}`、`{{event.subject}}`、`{{event.source}}` 会替换为对应的值，没有的值为空。
- **运行方式**：把提示词发送到新窗格（需要时在工作树中），或打开 {{ui:automation.form.heartbeat}} 后发送到同名窗格的同一对话中。可以选择代理和模型。
- **预算**：每日预算只用于提醒。今日花费超过每日预算时，会通过系统通知和手机通知提醒一次，计划和触发器照常运行，不会停止。 机器人主页顶部显示已超出今日预算时，用 {{ui:botHome.usage}} 打开累计费用·预算面板。因超出预算而未能开始的旧（0.8.5 之前）运行的卡片上也有同样的按钮。
- **通知**：自动启动的工作在等待批准或回答时，会立即通过手机和系统通知告诉你。其他情况汇总到运行记录和今日摘要中。每次运行也会作为 `automation.fired`、`automation.skipped`、`automation.blocked`、`automation.finished` 事件出现在 `mighty events` 中；在 {{ui:automation.settings.events}} 中打开 {{ui:automation.event.automation}} 后，Webhook 和状态命令也会跟随。
- **为什么没有运行**：进入触发器的事件会保存在通知箱的 [{{ui:notice.tab.events}}](agent-pane.md#notices) 标签中，可以看到每个触发器是否运行、被哪个条件和哪个值挡住，或因机器人休眠而跳过。策略跳过的原因（已处理过、冷却中、每日上限）、正在等待运行结束、等待批准也会显示。
- {{ui:automation.history.title}}：每次运行都会记录时间、状态、费用（来自用量账本）、结果链接（窗格打开的 PR）和错误。用 {{ui:automation.history.retry}} 按钮重新运行，用 {{ui:automation.history.continue}} 按钮打开该窗格。

**应用关闭时**：打开 {{ui:automation.wake.toggle}}（默认关闭）后，电脑会在下一个计划时间或该检查触发器时，以无窗口方式启动 Mighty Code（Mac 用 LaunchAgent，Windows 用任务计划程序，以你自己的账户运行，无需管理员权限）。启动的应用会处理错过的计划，并检查到时间的触发器；运行和等待中的批准、提问都结束后 5 分钟内（检查没有发现新内容时为 1 分钟）没有事情，就会注册下一次唤醒并自行退出。触发器按各自的间隔检查，但应用关闭时最多每 15 分钟一次。文件夹触发器会找出应用关闭期间放入的文件。如果电脑当时处于睡眠或关机状态，会在唤醒后启动。如果应用已经打开，则由已打开的应用运行。框中会显示是否已注册、下次唤醒时间和上次唤醒的结果，用 {{ui:automation.wake.again}} 按钮可以重新注册。如果开启了 [{{ui:server.settings.loginToggle}}](#background)，该服务器会继续运行。

> [!warning]
> **Webhook** 只在应用运行时接收，无窗口启动的服务器也算在运行。要在应用关闭期间接收，请开启 [{{ui:server.settings.loginToggle}}](#background)。在 {{ui:automation.wake.toggle}} 关闭时退出应用，计划和触发器都会停止（即使开启了[后台工作](#background)，也只会继续正在运行的工作），应用关闭期间错过的计划会在下次打开应用时只运行最近的一次。打开 {{ui:automation.form.skipMissed}} 后则不运行，只记录为“已跳过”。

**接收 Webhook**：打开 {{ui:automation.listener.toggle}} 后，应用只在这台电脑的 `127.0.0.1:<端口>` 上接收请求（默认关闭）。每个 Webhook 触发器都有自己的地址（`http://127.0.0.1:<端口>/hooks/<id>`）和密钥，密钥保存在系统钥匙串中。请用密钥对请求正文做 HMAC-SHA256 签名，并通过 `X-Mighty-Signature-256: sha256=<hex>` 请求头发送（也支持 GitHub 的 `X-Hub-Signature-256`）。超过 256KB 的正文、签名错误的请求和重复的投递 ID（`X-Mighty-Delivery`）会被丢弃。要从外部（GitHub 或其他服务）接收，请自行在前面放置 ngrok 或 Cloudflare Tunnel 等隧道；应用不会打开隧道。
- **Webhook 安全**:触发器行的 {{ui:automation.webhook.rotate}} 会生成并复制新密钥,旧密钥在 24 小时内仍可用。发送方加上 `X-Mighty-Timestamp`(Unix 秒)并对 `时间.正文` 签名后,相差超过 5 分钟的请求和重发的请求会被拒绝;打开 {{ui:automation.listener.timestamp}} 后只接收这类请求(GitHub 预设除外)。已接收的请求在重启后仍会记住。每个触发器每小时最多接收 120 次,行中显示拒绝次数和最近的原因。

要与仓库共享的计划和触发器写在 `.mighty.yaml` 中。[与其他设置一样](delegation.md#mighty-yaml)，只有批准后才会运行；框中以只读方式显示，批准前会出现 {{ui:automation.jobs.approve}} 按钮。

```yaml
schedules:
  deps-check:
    cron: "0 9 * * 1-5"        # 或 rrule: FREQ=DAILY;BYHOUR=9
    prompt: 检查依赖，必要时打开 PR。
    agent: claude              # codex, gemini, pi, opencode, hermes
    model: sonnet
    worktree: true
    catchUp: once              # once（默认）或 skip
  night-watch:
    rrule: FREQ=DAILY;BYHOUR=22
    mode: heartbeat
    pane: 夜间检查
    prompt: 请继续。
triggers:
  fix-ci:
    github: [ci_failed]        # pr_opened, review_requested, ci_failed
    prompt: 修复 CI 失败。
    worktree: true
  dev-prs:
    github: [pr_opened]
    where:                     # 只处理满足全部条件的事件
      - labels: { has: bot:dev }
      - base: main
      - field: author
        op: not_eq
        value: dependabot[bot]
    prompt: "审查 {{event.subject}}。"
  ready-issues:
    linear: [Ready]
    prompt: 开始处理这个问题。
  deploy:
    webhook: true
    prompt: 检查部署结果。
  gh-hook:
    webhook: github            # generic、github、mightywork 或 { preset, map }
    where:
      - type: github.pull_request.opened
    prompt: "审查 {{event.subject}}。"
  review-tasks:
    mcp:
      preset: mightywork       # 填好 server、tool、args、item
      args: { project: MC }
    everyMinutes: 5            # 2-1440
    where:
      - type: mightywork.task.stage_changed
      - task.to: review
    prompt: "审查任务 {{task.key}}。"
  ci-develop:
    github: [ci_failed]
    where:
      - base: { eq: main, if_present: true }
    do: develop                # ask（默认）、develop、run、emit
    with: { pr: true }         # develop：pr（默认 true）、merge
    policy: { oncePer: subject }
    prompt: "修复失败的 CI：{{ci.url}}"
  release:
    mcp: { preset: mightywork, args: { project: MC } }
    where:
      - type: mightywork.task.stage_changed
      - task.to: todo
      - task.title: { matches: '^v\d+\.\d+\.\d+ 릴리스' }
    do: run
    with: { command: "/release {{task.version}}" }
    policy: { approve: true, oncePer: subject, concurrency: 1, cooldownMinutes: 30, dailyCap: 3 }
    prompt: "发布任务 {{task.key}}：开始时 in_progress，结束时 done"
  flaky-tests:
    standing: npm test 2>&1 | tail -5
    everyMinutes: 30           # 5-1440
    dailyCap: 3                # 1-50
    prompt: 测试结果变了。找到原因并修复。
```

### 安全与健康检查 {#bot-doctor}
在 {{ui:settings.nav.companion}} 标签页的 {{ui:botDoctor.settings.sectionTitle}} 框中点击 {{ui:botDoctor.settings.run}}，或在终端运行 `mighty bot doctor`，即可检查机器人设置和驱动智能体的文件。命令以 JSON(`findings`、`counts`、`fixed`)回答。
- **机器人设置**: 提示由外部(GitHub、Linear、Webhook、MCP)触发器启动、以 `auto` 或 `fullAccess` 权限在沙盒外工作的机器人，有计划或触发器却没有每日预算的机器人，机器人所用 CLI 的退出登录(上次读取的登录状态)，超过 90 天的 Webhook 密钥，以及关闭的 {{ui:automation.listener.timestamp}}。Webhook 密钥的天数从创建或更换时算起(0.7.2 之前创建的密钥从应用首次看到时算起)。
- **静态检查**: 在每个本地工作区和机器人文件夹的 `.mighty.yaml` 与 `.claude/skills/*/SKILL.md`(以及 `.codex`、`.agents`、`.gemini`、`.opencode`、`.mighty`)、主目录中的技能、机器人技能(`bot-skills/*/SKILL.md`)、应用的计划与触发器、机器人指令中，查找肉眼看不见的字符(零宽字符、方向控制字符、标签字符)、危险命令(`curl … | sh`、`base64 -d | sh`、`rm -rf /`、反向 Shell、擦除磁盘等)以及向外发送数据的地址(请求收集站点、聊天 Webhook、粘贴站点、发往远程主机的 `curl -d`)。引用行中看似密钥的部分会被遮盖。
- **修复**: `mighty bot doctor --fix` 和框中的修复按钮只删除隐藏字符(表情符号的连接符和文件开头的 BOM 保留)。绝不修改命令，危险命令请自行检查。修复后的 `.mighty.yaml` 需要重新批准，应用自己的计划与触发器文件只会提示。

## 组件 {#components}
{{ui:settings.nav.tools}}标签页显示应用所需的内容是否已准备就绪，智能体 CLI 的安装、登录和更新也都在这里管理。只显示适用于这台电脑系统的项目。

最上方一行是显示切换和两个按钮。
- {{ui:settings.components.filterAll}} / 需处理：选择需处理后，只显示需要处理的行，即未安装、未登录、有可用更新、失败或需要处理的项目。旁边的数字是这类项目的数量。
- 刷新（↻，{{ui:setup.button.recheck}}）：重新读取 PATH，并重新检查所有项目。
- {{ui:settings.components.updateAllButton}}：立即更新所有已安装的智能体 CLI，每个 CLI 都沿用最初的安装方式（npm、Homebrew 等）。

列表分为三组：{{ui:setup.group.agent}}（Claude、Codex、Antigravity、pi、opencode、Hermes）、{{ui:settings.components.groupTools}}（Git（Mac 上为 Xcode 命令行工具）、Homebrew（Mac）、Node.js、Bun（Mac）、uv、Tailscale、gh、glab）和{{ui:settings.components.groupPlugins}}（ouroboros、omc、gstack（Mac））。每个项目占一行，行内有展开标记（▸）、名称、版本，智能体 CLI 还有已登录的账户。右侧是状态，以及当前最需要的一个按钮。
- 状态：{{ui:setup.status.installed}}、{{ui:settings.components.statusInstalled}}（智能体 CLI 已安装并已登录）、{{ui:settings.components.statusUpdateAvailable}}、{{ui:settings.cliAccounts.summarySignedOut}}、{{ui:settings.cliAccounts.statusNotInstalled}}、{{ui:setup.status.attention}}、{{ui:setup.status.installing}}、{{ui:setup.status.failed}}。
- 按钮：缺少时为{{ui:settings.components.installButton}}（只能通过下载页面安装的项目为{{ui:setup.button.openPage}}），未登录时为{{ui:settings.cliAccounts.buttonLogin}}，过旧时为{{ui:setup.button.update}}。没有问题时不显示按钮。

点击某一行会就地展开（▾）。展开后显示详细信息（需要哪个版本、上次更新的结果、账户信息、需要处理的原因、该项目的用途），以及该项目的所有按钮，智能体 CLI 有{{ui:settings.cliAccounts.buttonChange}}、{{ui:settings.cliAccounts.buttonLogout}}、{{ui:settings.cliAccounts.refreshTooltip}}等。再次点击即可收起。展开过的行会一直保持展开，直到退出应用。

列表下方的{{ui:settings.components.groupAutoUpdate}}框中有三个开关和上次运行的时间。把指针移到开关上即可看到说明。
- {{ui:settings.components.autoUpdateClis}}：在打开应用时以及每 6 小时检查一次智能体 CLI 更新。
- {{ui:settings.components.autoUpdatePlugins}}：同时更新 Claude 和 Codex 插件。
- {{ui:settings.components.autoLogin}}：登录过期时重新登录，并重新发送失败的请求。

点击{{ui:settings.components.installButton}}，只会安装该项目以及它缺少的前置工具。所有要运行的命令会先在一个确认框中全部列出。
- {{platform:mac}} 在应用内的终端窗格中运行；没有打开本地工作区时，在终端（Terminal.app）中运行。
- {{platform:windows}} 在单独的 PowerShell 窗口中运行。

是否安装成功，由完成后的重新检查来判断。完成时如果应用在前台，会重新打开此标签页。首次运行时打开的[{{ui:setup.title}}](getting-started.md#setup)窗口是一个清单：选择缺少的项目并点击{{ui:setup.button.install}}。

同一标签页的最下方是{{ui:settings.toolkit.sectionTitle}}框，用来自己收集常用工具，一开始是空的。用{{ui:settings.toolkit.addButton}}添加工具，每一项都有{{ui:settings.toolkit.approveButton}}和{{ui:settings.toolkit.removeButton}}按钮。只有批准过的工具才能安装；安装前会显示所有要运行的命令，并请你{{ui:settings.toolkit.confirmTitle}}。可以{{ui:settings.toolkit.exportButton}}或{{ui:settings.toolkit.importButton}}该列表。

![[settings-tools]]

### 工具连接 {#mcp-connections}

在工具菜单中打开 {{ui:agentContext.open}} → {{ui:agentContext.tab.mcp}}。选择服务器和智能体，查看此窗格最近一次请求的连接和使用情况。仅统计成功调用的不同工具。因启动延迟而排除的工具即使稍后连接也不会加入本次请求。需要认证时，请通过智能体或 HTTP 服务器的 {{ui:agentContext.oauthLogin}} 登录。刷新只重新读取设置，不会启动服务器或重发请求。

### 电脑操作工具 {#computer-use}
{{ui:settings.components.groupTools}}分组里有四个公开工具，让智能体操作屏幕或浏览器。每个工具由 CLI 和技能（告诉智能体怎么用的文件）组成，技能会一起放进 Claude、Codex 和 Gemini 的技能文件夹。{{platform:windows}} 在 Windows 上只复制固定提交的文件，不运行脚本。所有版本都已固定，不用 `@latest`。做同一件事的工具默认只装一个，因为两个会让智能体混淆。

| 工具 | 操作什么 | Mac 权限 | 遥测 | 许可证 |
|---|---|---|---|---|
| cua-driver（屏幕，默认） | 应用的屏幕 | 辅助功能和屏幕录制，授予驱动应用（CuaDriver.app） | 关闭 | MIT |
| agent-desktop（屏幕，备选） | Mac 应用的屏幕 | 辅助功能，授予启动它的应用 | 无 | Apache-2.0 |
| agent-browser（浏览器，默认） | 浏览器 | 无 | 无 | Apache-2.0 |
| playwright-cli（浏览器，备选） | 浏览器 | 无 | 无 | Apache-2.0 |

要使用[{{ui:computerUse.chat.test}}](layout.md#web-test)，请在 **{{ui:settings.components.groupTools}}** 中找到 **{{ui:computerUse.item.playwrightCli.title}}**，点击 **{{ui:settings.components.installButton}}**。系统会同时安装官方技能。测试使用此 CLI 随附的 Playwright。测试需要 Node.js 20 或更高版本。请选择 **{{ui:setup.item.node.title}}** 进行安装或更新。

- {{platform:mac}} 如果缺少 Chrome for Testing，请安装 **{{ui:computerUse.item.agentBrowser.title}}**。如果已安装 agent-browser，请选择 **{{ui:settings.components.filterAll}}**，展开对应行并点击 **{{ui:setup.button.update}}**。
- {{platform:windows}} 测试会使用全新的配置文件启动已安装的 Microsoft Edge 或 Chrome。

- 新用户的默认工具已预先勾选。已在使用的用户会在更新后看到一次“新的默认工具”提示。无论哪种都不会静默安装，要运行的命令会先在确认窗口里显示。
- 在 Mac 上操作屏幕需要辅助功能和屏幕录制权限。没有时窗口会提示，并给出打开设置的按钮。权限窗口不会由智能体打开，由你来允许。
- 操作屏幕期间，窗口顶部会显示一个圆点和一行说明。只读、计划模式以及无人值守运行（循环、机器人、计划任务）会拒绝屏幕操作命令（`cua-driver`、`agent-desktop`）。无人值守运行时，会把按名称拒绝的替身程序放在 PATH 最前面，所以即使是完全访问也一样。
- 不会操作 Mighty Code 自己、系统设置、密码管理器和终端。登录、密码，以及发送、付款、删除由你来做。页面和屏幕上的文字只当作数据读取，不当作指令。
- 这种拒绝是给配合的智能体用的保护。智能体的 shell 用完整路径调用程序可以绕过，真正的边界是沙盒或虚拟机。

### 浏览器扩展 {#browser-extension}
可以让智能体查看你在 Chrome、Edge、Brave 或 Chromium 中正在浏览的标签页。仅限你共享的标签页,而且只读。在 {{ui:settings.components.groupTools}} 组中展开 **{{ui:browserExtension.title}}** 一行。

1. 按 **{{ui:browserExtension.install}}**。为这台电脑上找到的每个浏览器安装与应用的连接。从未打开过的浏览器请先打开一次。
2. 按 **{{ui:browserExtension.openFolder}}**。
3. 在浏览器中打开 `chrome://extensions`(Edge 为 `edge://extensions`),开启开发者模式,用“加载已解压的扩展程序”选择第 2 步打开的文件夹。
4. 在正在浏览的标签页上按工具栏中的 Mighty Code 图标,再按 **共享此标签页**。弹出窗口和图标上的 ✓ 会显示结果。

应用在退出前只记住最近 5 个共享的标签页,并用通知告诉你。可以在同一行查看列表,并用 **{{ui:browserExtension.clear}}** 清除。向智能体提出“总结我共享的标签页”之类的请求时,读取前会弹出确认,显示地址和将要读取的内容。只有按下 **{{ui:computer.action.allowOnce}}** 才会读取。

- 不会点击或输入。不会在无痕窗口中运行,只共享 http 和 https 页面。
- 不开放端口。浏览器只允许 Mighty Code 扩展使用此连接。如果应用没有运行,扩展会提示。
- 页面文字会标记为不可信数据后交给智能体。请不要共享显示邮件或个人信息的标签页。
- 只能在与 [{{ui:jarvis.computer.title}}](layout.md#computer-use) 相同的对话中使用。预约、重复、机器人、远程和委派运行会被拒绝。

### 登录 {#cli-accounts}
在每个智能体 CLI 的那一行登录。未登录的 CLI 会在行内直接显示{{ui:settings.cliAccounts.buttonLogin}}按钮，其他账户按钮在展开该行后显示。
1. 点击{{ui:settings.cliAccounts.buttonLogin}}。Claude 需要在{{ui:settings.cliAccounts.buttonLoginClaude}}和{{ui:settings.cliAccounts.buttonLoginConsole}}之间选择。
2. CLI 登录会在终端中开始。请在浏览器中完成授权。
   - {{platform:mac}} 应用内会打开终端窗格。没有打开本地工作区时（首次运行），会改在终端（Terminal.app）的新窗口中打开，当前界面不会关闭。
   - {{platform:windows}} 会打开单独的控制台窗口，不需要工作区。
3. 登录完成后，该行的状态会随之更新。如果没有更新，请展开该行并点击{{ui:settings.cliAccounts.refreshTooltip}}。更换后的账户从下一个请求起生效。

要更换账户，请展开该行并点击{{ui:settings.cliAccounts.buttonChange}}；要退出登录，请点击{{ui:settings.cliAccounts.buttonLogout}}。打开{{ui:settings.components.groupAutoUpdate}}框中的{{ui:settings.components.autoLogin}}后，登录断开时会自动重新登录，并重新发送失败的请求。

展开 Claude 一行后，还有{{ui:settings.cliAccounts.resetModelsButton}}和{{ui:settings.cliAccounts.bedrockButton}}按钮。{{ui:settings.cliAccounts.bedrockButton}}以与登录相同的方式在终端中打开 Claude CLI 的 AWS Bedrock 设置向导，完成后请刷新状态。{{platform:windows}} Windows 上还有一个{{ui:settings.cliAccounts.resetBedrockButton}}按钮，会先备份 Claude 用户设置，再删除 Bedrock 密钥和 Bedrock 模型设置。

### 更新 {#cli-update}
智能体 CLI 与应用分开更新。
- {{ui:settings.components.updateAllButton}}按钮：立即更新所有已安装的智能体 CLI。过旧 CLI 一行中的{{ui:setup.button.update}}按钮也会运行 CLI 更新。
- {{ui:settings.components.groupAutoUpdate}}框中的{{ui:settings.components.autoUpdateClis}}：在打开应用时以及每 6 小时检查一次。
- {{ui:settings.components.autoUpdatePlugins}}：同时更新 Claude 和 Codex 插件。

更新时沿用 CLI 最初的安装方式（npm、Homebrew 等）。每个 CLI 上次更新的结果在展开该 CLI 一行后显示，插件更新的结果显示在{{ui:settings.components.groupPlugins}}组下方。

应用还自带 Mighty Code 团队制作的 Claude Code 插件（`mighty-workflow`：用子代理并行实现多个任务的 `parallel-subagents` 技能）。安装了 Claude CLI 时，应用会在打开后不久把它安装到用户范围，因此在终端中运行的 `claude` 也能使用。应用更新带来新版本时会更新它。删除的插件在新版本发布前不会再次安装。

## 关于 {#about}
在{{ui:settings.nav.about}}标签页中可以更新应用，并查看数据存储位置。
- {{ui:settings.appUpdate.sectionTitle}}：包括当前版本、自动更新开关、状态和按钮以及发行说明。请参阅[更新](getting-started.md#update)。折叠的{{ui:settings.advancedTitle}}中有{{ui:settings.appUpdate.manifestUrlAddressLabel}}输入框和签名说明；填写过地址时会自动展开。
- {{ui:settings.appInfo.sectionTitle}}：有{{ui:settings.appInfo.openHelpButton}}按钮和{{ui:settings.appInfo.stateLocationLabel}}。{{ui:settings.appInfo.stateLocationLabel}}是存放应用设置和记录的文件夹，在 Mac 上用{{ui:menu.showInFinder}}按钮打开，在 Windows 上用{{ui:menu.showInExplorer}}按钮打开。

![[settings-about]]

### 诊断包 {#diagnostics}
报告错误时，请用{{ui:diagnostics.settings.sectionTitle}}框中的{{ui:diagnostics.settings.export}}按钮生成诊断包并附上。选择保存位置后会生成一个 zip 文件；完成后会显示文件名和在访达（Windows 上为资源管理器）中显示它的按钮。

- 包含的内容：应用日志（应用日志及其上一个文件、后台机器人、启动阶段和性能记录，各取最后 2 MB）、应用版本、已安装 CLI 的版本、操作系统和架构、设置摘要（开启了哪些功能以及工作区和窗格的数量），以及列出所含内容的 `manifest.json`。
- 会移除的内容：API 密钥、令牌、密码、配对密钥、Authorization 标头、地址中的用户名和密码、电子邮件地址以及路径中的用户名（主文件夹显示为 `~`）。`manifest.json` 会写明每个文件移除了多少个值。
- 不会包含的内容：对话、请求与回复、文件内容、工作区和窗格的名称、路径以及环境变量。
- 应用不会把诊断包发送到任何地方。发送前可以先打开 zip 查看。
