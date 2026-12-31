---
title: 常见问题与故障排除
order: 13
section: faq
---
## 无法发送请求 {#cannot-send}
- 输入框下方会显示无法发送的原因。如果 CLI 未安装或需要登录，请检查{{ui:menu.settings}} → {{ui:settings.nav.tools}}。
- 终端窗格不能附加文件。请使用 AI 窗格。
- 运行期间按{{kbd:Enter}}默认不会立即发送，而是放入队列。如果在输入框下方的{{ui:composer.busySend.title}}中选了代理，则会立即在该代理的新 worktree 中运行。请参阅[运行时继续提出请求](agent-pane.md#queue)。

## 模型列表中没有想要的模型 {#model-missing}
1. 打开模型按钮，点击{{ui:composer.model.refresh}}。
2. 如果仍然没有，请在{{ui:settings.nav.tools}}标签页的 Claude 一行中点击{{ui:settings.cliAccounts.resetModelsButton}}按钮。
3. 自己使用的模型名称，可以添加到{{ui:settings.nav.models}}标签页的{{ui:settings.phaseModels.registeredTitle}}中。

## 登录总是断开 {#login}
请打开{{ui:settings.nav.tools}}标签页中的{{ui:settings.cliAccounts.autoLoginToggle}}。登录一断开就会重新开始登录，并重新发送失败的请求。请参阅[登录断开时](approvals.md#login-recovery)。

## 韩文输入被拆成单独的字母 {#korean-input}
在菜单栏的{{ui:menu.workspace}}菜单中点击{{ui:menu.reconnectInputMethod}}。如果问题仍然存在，请用{{ui:menu.saveInputDiagnostics}}保存诊断文件并发给我们。

> [!warning]
> 应用运行期间，请勿覆盖应用文件，也不要同时打开两个应用。这可能会断开与 macOS 输入法的连接，导致韩文被拆成单独的字母。更新请交给应用在退出时安装已下载的版本，或使用应用内的{{ui:settings.appUpdate.restartNowButton}}（[更新](getting-started.md#update)）。

## Antigravity 拒绝了命令或文件写入 {#antigravity-denied}
Antigravity 在工作过程中无法提问，所以会跳过需要询问的操作并结束这一轮。窗格中随后会出现一张列出被拒绝操作的卡片。点{{ui:permission.allowOnce}}或{{ui:antigravity.permission.allowAlways}}，就会在同一个对话中继续，无需自己修改规则文件。请参阅 [Antigravity 的权限卡片](approvals.md#antigravity-permission)。

## Antigravity 卡片上的{{ui:antigravity.permission.allowAlways}}是关闭的 {#antigravity-once-only}
串联命令、使用管道、重定向或可能删除数据的命令只能{{ui:permission.allowOnce}}。规则会允许以该文本开头的所有命令，长期保留这样的规则有风险。请参阅 [Antigravity 的权限卡片](approvals.md#antigravity-permission)。

## 手机无法连接 {#phone}
- 检查电脑的{{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}}标签页中是否已打开{{ui:settings.mobileRemote.allowToggle}}（Windows 上为{{ui:windows.mobile.allow}}）。
- 如果状态一直停在“正在连接中继”，请点击{{ui:settings.mobileRemote.reconnectButton}}按钮。
- 如果手机的{{ui:phone.tabs.hosts}}标签页中显示{{ui:phone.hosts.reachability.unauthorized}}，说明电脑重新生成了密钥，或解除了这部手机的配对。请用二维码重新连接。
- 电脑处于睡眠状态时无法连接。接通电源时，代理工作期间电脑不会自动睡眠（{{ui:settings.keepAwake.toggle}}），但合上盖子、使用电池或手动睡眠时仍会睡眠。如果没有任务时也想连接，请更改操作系统的睡眠设置（[不自动睡眠](settings.md#keep-awake)）。
- 0.4.58 之前连接的手机如果收不到通知，请用二维码重新连接一次。默认中继已换到新服务器（[通知](phone.md#notifications)）。

## 关闭窗格后，对话会消失吗？ {#history}
不会。对话记录会作为 CLI 的会话保留下来。在同一文件夹中新添加智能体窗格时，选择{{ui:resume.choice.resume}}按钮即可继续。请参阅[继续之前的会话](layout.md#resume)。

## 窗格很多、对话很长时会变慢吗？ {#many-panes}
不会，应用就是为此设计的。界面只保留每个窗格最近的块（屏幕上的窗格 120 个，被其他标签遮住的窗格 24 个）。向上滚动对话时，顶部会显示更早的块数，接近顶端时每次再加载 100 个，正在阅读的位置保持不变。长的工具输出只在展开该块时获取，图片只在出现在屏幕上时获取。不使用的工作区的窗格过一会儿会转存到磁盘，打开时再恢复。应用为每个窗格最多保留最近 400 个块，完整对话保存在 CLI 的会话中。窗格菜单中的{{ui:pane.menu.copyLog}}会复制应用持有的全部记录，而不只是屏幕上的部分。

## 我的数据保存在哪里？ {#data}
应用的设置和记录只保存在这台电脑上。位置可以在{{ui:settings.nav.about}}标签页的{{ui:settings.appInfo.stateLocationLabel}}中查看。发送给 AI 的请求由各个 CLI 发送到各自公司的服务。使用手机远程时，内容会以加密状态经过中继。
