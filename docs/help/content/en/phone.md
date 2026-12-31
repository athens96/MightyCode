---
title: Phone remote
order: 10
section: phone
---
With the phone app you can follow and drive Mighty Code on your Mac or Windows PC while you're away: check on tasks, send requests, and answer approvals and questions.

The computer and the phone connect through a relay server. The default relay is built into the app, so there is nothing to set up. Everything is encrypted end to end, so the relay can't read it. You don't need to open router ports or use a VPN. If you use Tailscale, the phone can also [connect directly](#direct) without the relay.

## Get the phone app {#get-app}
Download the Android app (APK) from the [download page](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/index.html) and install it.

Small fixes reach the app on their own. When the app downloads a new version as it opens, a notice appears at the top of the {{ui:phone.tabs.hosts}} tab; tap **{{ui:phone.bundleUpdate.restart}}**, or it takes effect the next time you open the app. A version that changes the app's built-in parts (permissions, notifications, features such as speech) still needs the APK from the download page.

## Pair your phone {#pair}
On the computer:
1. Open {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → the {{ui:settings.remote.phoneTab}} tab.
2. Turn on {{ui:settings.mobileRemote.allowToggle}}. On Windows it is {{ui:windows.mobile.allow}}. Its state shows beside it; if it stays stuck connecting to the relay, click {{ui:settings.mobileRemote.reconnectButton}}.
3. Under {{ui:windows.mobile.pairingTitle}}, a QR code appears beside three steps.

On the phone:
1. Open the phone app and tap {{ui:phone.hosts.addHost}} on the {{ui:phone.tabs.hosts}} tab. The first time, a connection guide shows first.
2. Scan the computer's QR code with {{ui:phone.pair.mode.qr}}. If you can't use the camera, click {{ui:settings.mobileRemote.copyLinkButton}} on the computer, send yourself the link and paste it in {{ui:phone.pair.mode.manual}}. The link carries the key, so it is copied as a secret and cleared from the clipboard after a minute.
3. Tap {{ui:phone.pair.connect}}. The computer shows a "new device" window and a notification, and the phone asks you to allow it on the computer. Click {{ui:settings.mobileRemote.approval.allow}} on the computer and the phone connects and appears under {{ui:settings.mobileRemote.connectedDevicesTitle}}. Without an answer in 60 seconds, or with {{ui:settings.mobileRemote.approval.refuse}} (the default button), it does not connect. Allow only a phone you are pairing yourself.

Next to the QR code are the {{ui:settings.mobileRemote.hostIdLabel}} and the {{ui:settings.mobileRemote.keyLabel}}. The key shows only when you click its show button. The QR code, the link and the key are a one-time pairing code: it keeps working while it is on screen, expires 10 minutes after you close the screen, and is replaced once a device connects or is refused. Devices already paired connect with their device token and are not asked again.

{{ui:windows.mobile.connectionTitle}} offers two ways to connect.
- {{ui:windows.mobile.relayTitle}}: the default. Nothing to do.
- {{ui:mobileRemote.direct.toggle}}: set the port and apply it; its state shows below. See [Connect directly over Tailscale](#direct).

![[settings-mobile]]

Paired phones and [paired computers](remote.md#pair) are listed one per row under {{ui:settings.mobileRemote.connectedDevicesTitle}}; a computer shows a computer icon (kept after the app restarts). The list is shown whenever there is a paired device, even with the phone connection switch off. When you stop using a device, click {{ui:settings.mobileRemote.revokeRowButton}} on its row. Only that device is unpaired; your other phones and computers stay connected. The pairing code on screen is renewed at the same time. Pairing a phone again with the QR code asks for your approval like a new device (it says it replaces one), and once allowed its old pairing stops working.

> [!warning]
> {{ui:settings.mobileRemote.regenerateKeyButton}} unpairs every paired phone and every paired computer and makes this computer's relay ID and encryption key anew, so every device has to pair again with a new QR code or link. Use it if someone connected without your permission or you lost a device.

## Workspaces the phone sees {#workspaces}
In the {{ui:settings.remote.phoneTab}} tab, {{ui:settings.mobileRemote.workspacesTitle}} chooses which of this computer's workspaces a paired phone sees.
- {{ui:settings.mobileRemote.workspacesAll}}: the default. The phone sees every workspace on this computer and opens its panes, files (a file like `.env` too) and runs.
- {{ui:settings.mobileRemote.workspacesShared}}: the phone sees only the workspaces [{{ui:settings.remote.shareTitle}}](remote.md#share) is sharing right now. With sharing off it sees no workspace at all; it cannot open another workspace's panes, files or work map or send to them, and gets no notifications from their panes.

A change applies from the phone's next request; the connection stays up.

## Connect directly over Tailscale {#direct}
When the Mac and the phone are on the same [Tailscale](https://tailscale.com) network, the phone connects straight to the Mac without the relay. Pairing and encryption stay the same, and when the Mac can't be reached directly the phone uses the relay on its own.

1. Turn on Tailscale on the Mac and the phone and sign in with the same account.
2. In the {{ui:settings.remote.phoneTab}} tab on the computer, check that {{ui:mobileRemote.direct.toggle}} is on (it is by default). When the line below it shows Tailscale addresses, you're set. If it says {{ui:mobileRemote.direct.status.notFound}}, Tailscale is off on the Mac.
3. Phones you already paired don't need pairing again. The Mac tells them its addresses the next time they connect.

On the phone, the Mac's card in the {{ui:phone.tabs.hosts}} tab shows {{ui:phone.direct.route.direct}} or {{ui:phone.direct.route.relay}}.

It works the same with a Windows PC, which needs one Windows Firewall rule so the connection isn't blocked. In the {{ui:settings.remote.firewallTitle}} group under the {{ui:settings.remote.phoneTab}} tab, click {{ui:remote.windows.firewall.add}} and allow Windows' administrator prompt. The rule lets only connections from Tailscale addresses reach this app. Once the rule exists, {{ui:remote.windows.firewall.update}} fits it to the ports in use now and {{ui:remote.windows.firewall.remove}} removes it. Turning the direct connection or phone access off removes the rule too (it stays while this computer is [sharing workspaces](remote.md#share), which still need its port), and Windows asks for administrator approval again. It is one rule that opens both the phone's direct port and the workspace-sharing port, so a change on the {{ui:settings.remote.shareTitle}} tab changes the same rule ([Windows Firewall](remote.md#firewall)).

## What you can do on the phone {#use}
The phone app has four tabs along the bottom. Turn on {{ui:phone.settings.showBots}} in {{ui:phone.settings.title}} on the {{ui:phone.tabs.hosts}} tab to add a fifth, {{ui:phone.tabs.bots}}.

| Tab | What it shows |
|---|---|
| {{ui:phone.tabs.dashboard}} | {{ui:phone.dashboard.title}}: the counts of running, waiting and finished work across every paired computer, then each computer's workspaces and sessions in turn. Open a session to read the conversation and send requests. |
| {{ui:loop.ui.tab}} | Every paired computer's loops. Loops waiting for you come first, and the tab's number counts them. See [Loops on the phone](loops.md#phone). |
| {{ui:phone.tabs.alerts}} | Approvals and questions waiting for you, and finished work |
| {{ui:phone.tabs.bots}} | Every paired computer's bots and how they stand, the approvals waiting and the bot reports ({{ui:badge.beta}}). Hidden at first. See [Bots](#bots). |
| {{ui:phone.tabs.hosts}} | Your paired computers (Mac or Windows) and whether they are connected |

When you open the app it first shows what it received last time, and replaces it once the computer is connected. Until then you can only read it.

Inside a session you can send and stop requests, change the model, permission and thinking effort, run slash commands, attach files and browse the workspace's files (read-only).

While a session's task runs, the send button becomes {{ui:queue.add}}, and what you send waits in the queue as that pane's next request. Nothing you send goes into the running task.

Queued requests show a {{ui:queue.runNow}} button when the computer's app is new enough. It runs the request in a new worktree child pane on the computer, or in this pane, as the computer decides. A greyed-out one says why when you tap it. The phone does not pick the agent.

When the computer's app supports editing the queue, each request also shows {{ui:queue.edit}} and ↑ ↓ buttons. {{ui:queue.edit}} edits the words in place and {{ui:queue.editSave}} saves them (empty words are not saved). ↑ and ↓ change the order, and the computer runs the queue in that order. Rows the computer holds for the pane cannot be edited, moved or removed.

In the {{ui:phone.session.view.blocks}} view a finished request shows the request and its {{ui:phone.blocks.finalResult}} at once. Its steps are folded into one row that opens when you tap it. A request still running shows every step.

Tap an underlined file name or image in the {{ui:phone.blocks.finalResult}} to preview the file for that request. The same links work in {{ui:phone.session.view.log}} when the desktop app identifies the answer that names the files. Files the desktop app cannot verify appear as names or paths. External images open in your browser only when you tap their links. A collapsed answer shows up to five more web links and file names from the hidden text. Tap {{ui:phone.blocks.resultMore}} to see the rest.

Even when a long answer is collapsed, you can find files under the card in {{ui:graph.resultFiles.title}}. Each file shows its folder below its name. The list shows the first five files. Tap the button below them to see the rest. The desktop app sends files from successful requests, giving priority to recent requests. The list is unavailable for workspaces on another computer or older versions that omit it.

If the desktop app supports file changes and the request edited a source or Markdown file, the preview offers {{ui:files.changes.show}} and {{ui:files.changes.full}}. It opens on the changed lines with their old and new line numbers. Added lines are green and removed lines are red.

A child pane made in the desktop app (Mac and Windows) by [Mighty Orchestration](delegation.md) is listed one step in under its parent pane, with its state ({{ui:delegation.child.state.reported}}, {{ui:delegation.child.state.merged}} and so on) on the right. An older app doesn't send this, so its child panes are listed like any other pane. Merging or discarding a child can't be done from the phone; it is done in the desktop app (Mac or Windows). Only the children of a compare run can be merged or discarded from the phone, in the compare view described below. Gemini panes of a desktop app that runs Antigravity (Mac 0.4.23 or later, Windows 0.4.28 or later) are shown as Antigravity ({{ui:badge.beta}}); those of an older app are shown as Gemini.

A pane that works in its own worktree shows the worktree bar at the top of its screen. Next to PORT you see the port range given to that worktree (for example `:41010–41019`), and under it the [run actions](delegation.md#mighty-yaml) running there with their dev-server addresses. An address is the computer's own, so tapping it only copies it. With a computer on Mighty Code 0.6.0 or later, {{ui:phone.worktree.runStart}} and {{ui:phone.worktree.runStop}} start and stop those run actions from the phone. Only the run actions of a `.mighty.yaml` you approved on the computer are offered (the phone sends a name, never a command), nothing runs in an SSH or remote workspace, and each start or stop leaves a line in the pane on the computer. When the computer is on [Tailscale](#direct) and the dev server also listens on its Tailscale address (for example a server started with `--host 0.0.0.0`), the address shows the Tailscale one and tapping it opens the server in the phone's browser; the phone has to be on the same Tailscale network. A server that listens only on `localhost` is never exposed: its address is copied as before. Tap {{ui:git.checks.tab}} to see, read-only, what the desktop app's checks tab shows: uncommitted changes, the PR's state, CI checks, unresolved review threads and remaining to-dos. When you merge and these checks still warn about something, the phone lists it and asks once more; tap {{ui:git.checks.merge.confirm}} to merge.

A pane that started a [compare run](delegation.md#compare) shows a compare card under the bar. Tap it to open {{ui:compare.view.title}}: each child's agent and model, state, changed files, time, cost and test result. You can {{ui:compare.action.merge}} a child that has reported, or {{ui:compare.action.discard}} a child. After a merge the phone asks whether to discard the other children at once ({{ui:compare.rest.title}}).

An orange dot next to a pane title marks a terminal notification or bell, an approval or question, or a setup failure. On {{ui:phone.tabs.dashboard}}, {{ui:myWork.title}} lists panes with pending requests. Other notifications appear in a separate row below it. Tap the row to open the pane with the latest notification. A [forked pane](delegation.md#fork) shows a link to the pane it came from, and a pane running in the sandbox shows a {{ui:sandbox.badge}} badge and the last thing the sandbox blocked. These marks need a desktop app that sends them (0.6.0 or later).

## See activity and usage on your home screen {#glance}
Pair a computer, then open {{ui:glanceMobile.short}} on the {{ui:phone.tabs.dashboard}} tab. On iPhone or Android, you can also add a small, medium or large Mighty Code widget from the home screen widget picker.

- The widget shows each task with a bar of its steps and a count such as 3/7. Tasks waiting for your reply come first. The large widget also shows the limits you have left on its top line. On Android, go to {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}} → {{ui:glanceMobile.layout}} to choose {{ui:glanceMobile.layoutProgress}} (the default), {{ui:glanceMobile.layoutLimits}}, {{ui:glanceMobile.layoutRings}} or {{ui:glanceMobile.layoutTasks}}.
- Where you tap the widget decides what opens on the app's {{ui:glanceMobile.nowTitle}} screen. A task opens its sheet, {{ui:glanceMobile.answer}} opens the sheet ready for your reply, and the limits open {{ui:glanceMobile.limitsTitle}}. Answer approvals and questions right in the sheet; requests that need the chat, such as plan approvals, open with {{ui:glanceMobile.openTask}}. The app checks the task's status and your access before it opens a task.
- The {{ui:glanceMobile.nowTitle}} screen shows, from the top, your computers, tasks waiting for an answer, {{ui:glanceMobile.limitsTitle}} and running tasks. Today's usage is under {{ui:glanceMobile.usageMore}} at the bottom. The app adds today's usage across computers only when their dates and time zones match. Turn on sharing for account limits under {{ui:settings.remote.phoneTab}} on each computer. A shared account may show the same limit on several computers.
- The widget follows the notifications your computers send, even with the app closed. When none arrive, the Android widget refreshes itself about every 30 minutes, or later when the battery is low or the phone is saving power. To refresh right away on Android, tap ↻ at the top right of the widget. It asks the computers again without opening the app. After 15 minutes the time turns orange, and after an hour tasks are hidden. In the app, tap ↻ on the {{ui:glanceMobile.nowTitle}} screen or pull down to refresh.

Names are hidden by default. On your phone, go to {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}} and enable {{ui:glanceMobile.showNames}} to title each task row with what the task does (its request or loop title), with the custom task, bot or workspace name and the computer name on the line below. Text that looks like a path, an address or a secret is not shown; the name becomes the title instead.

## Bots {#bots}

Share a link, text, photo or PDF to Mighty Code from Android. Check the paired computer and bot, then tap Send. Turn schedules and triggers on or off in bot details. Repository jobs are read-only.

The {{ui:phone.tabs.bots}} tab is the desktop app's [Bots tab](agent-pane.md#bots) on your phone, a {{ui:badge.beta}} feature. It shows every paired computer on one screen, split under each computer's name when there are several. Bots are still a beta, so the tab is hidden at first: turn on {{ui:phone.settings.showBots}} in {{ui:phone.settings.title}} on the {{ui:phone.tabs.hosts}} tab to show it in the tab bar. While it is hidden, tapping a bot notification still opens this screen.

- {{ui:automation.approvals.title}} at the top lists the trigger actions a [policy](agent-pane.md#bots) holds for your approval: the event, the {{ui:automation.approvals.rule}}, {{ui:automation.approvals.what}} and {{ui:automation.approvals.when}}. {{ui:automation.approvals.run}} asks once more and then runs it on the computer; {{ui:automation.approvals.skip}} skips it at once. You approve only inside the app: the notification has no buttons, so nothing is approved from a locked phone.
- Below come the bots, {{ui:bot.sidebar.otherBots}} first, then {{ui:bot.sidebar.workspaceBots}}, a bot waiting for you at the top of its group. Each row shows the state dot and word ({{ui:bot.sidebar.state.needsYou}}, {{ui:bot.sidebar.state.working}}, {{ui:bot.sidebar.state.idle}}, {{ui:bot.sidebar.state.asleep}}), the @name and workspace, what it is doing or its next run, and its last report, with a small dot while that report is unread.
- Tap a bot to open its screen. {{ui:automation.jobs.runNow}} runs one of its schedules or triggers now (pick one when it has several), {{ui:bot.menu.sleep}} and {{ui:bot.menu.wake}} put it to sleep or wake it, and {{ui:bot.report.open}} opens its pane. Its recent reports are listed below.
- {{ui:phone.bots.view.reports}} lists every bot's reports, the newest first. Opening a report marks it read and shows its links, what fired it, {{ui:bot.report.rerun}} and {{ui:bot.report.open}}. A report carries links only, never file paths or records.
- If the phone sees only the shared workspaces, it sees only their bots, those bots' reports and their triggers' approvals.
- The number on the tab counts the approvals and the bots waiting for you.
- The tab needs a desktop app that has it. With an older desktop app the tab asks you to update it. A phone paired with a very old app version is refused Run now, Run again and approving; pair it again.
- **Bot home and 모두 멈춤**: a bot's screen shows its figures for the last 7 and 30 days and its last five runs, and {{ui:botHome.mute}} turns that bot's notices off or on. At the top of the bots tab each computer has an emergency button, {{ui:automation.paused.pauseAndStop}}. After one confirmation, every bot on that computer stops starting from schedules and triggers and the ones working now are stopped. Any paired phone can use it. While it is on, a banner and a {{ui:automation.paused.resume}} button show. Lifting it works only from a current phone that sees every workspace; a phone that sees only some must lift it on the computer.
- **One-time requests**: when a bot proposes in its chat to check something once (say, to tell you once when a new post appears on a board), the same {{ui:botOnce.title}} card as on the desktop shows on that bot's screen and above its chat. Read where it looks, for what and until when, then press {{ui:botOnce.start}} to start it; {{ui:botOnce.cancel}} registers nothing. Turn on {{ui:botOnce.ask.yes}} to confirm a proposed end. Anything still open, such as the address or the words to look for, and any change you want go in the chat, and the bot shows the card again ({{ui:botOnce.fix}} fills the chat's box). A started request shows under {{ui:botOnce.wait.title}} on the bot's screen with its status, end, and last and next check, and {{ui:botOnce.wait.cancel}} stops that request alone. A run the daily budget kept from starting has a {{ui:phone.bots.usage}} button that opens today's usage.

## Approvals and questions {#approvals}
Tap **{{ui:myWork.title}}** on {{ui:phone.tabs.dashboard}} to open {{ui:phone.tabs.alerts}}. Two questions and one permission request in the same window count as one window and three requests. The tab badge shows three. Bot approvals and results to review are listed separately.

Check the computer name and window title, then tap the row to open the conversation. Reading a question leaves it pending. Answering on another device clears only that request. Tap {{ui:graph.block.nextRequest}} to see another question in that window. If the connection drops, the phone shows {{ui:myWork.checking}} for that computer and leaves its requests out of the count until a fresh list arrives.

- Permission requests: tap {{ui:permission.allow}} or {{ui:permission.deny}}.
- Antigravity permission card: each declined action shows its kind and its command, address or path. Choose {{ui:permission.allowOnce}}, {{ui:antigravity.permission.allowAlways}} or {{ui:antigravity.permission.deny}}; allowing continues the same conversation ([Antigravity's permission card](approvals.md#antigravity-permission)). A card with only actions no rule can allow offers just {{ui:antigravity.permission.deny}} and tells you to change the permission mode. When a command chains, pipes, redirects or may delete data, {{ui:antigravity.permission.allowAlways}} is not shown. If the host cannot take your answer, the card stays with the reason. An older phone app that does not know the card shows it as an ordinary permission request.
- Questions: pick your answers and tap {{ui:phone.questionnaire.submit}}.
- Plan cards: answer with the same buttons as on the Mac ({{ui:plan.card.approveAuto}}, {{ui:plan.card.revise}} and so on).

## Notifications {#notifications}
Your phone gets a notification when a run on a connected computer (Mac or Windows) finishes or fails, and when an agent needs you: a permission request, a question, a plan to approve or an expired sign-in. Only the Android app gets them for now.
- The first time you open the app (Android 13 or later) it asks once whether to allow notifications. To turn kinds off, open {{ui:phone.settings.title}} on the {{ui:phone.tabs.hosts}} tab and change the {{ui:phone.settings.notifications}} switches. If notifications for the app are off in the system settings, {{ui:phone.settings.title}} tells you so.
- On a permission request you can tap {{ui:permission.allow}} or {{ui:permission.deny}} right in the notification. An Antigravity card offers {{ui:permission.allowOnce}}, {{ui:antigravity.permission.allowAlways}} and {{ui:antigravity.permission.deny}}. A card that can only be allowed once, such as a chained command or one that can delete data, has no {{ui:antigravity.permission.allowAlways}}. A question with one answer to pick has its choices as buttons, and with two choices or fewer {{ui:phone.push.action.answerText}} lets you type a reply. With four choices or more only the first two are buttons. For several questions, a question with several answers, or a plan, tap the notification and answer in the app. An Antigravity card with nothing that can be allowed also comes without buttons; tap it and answer in the app.
- The buttons work only after you unlock the phone. If you tap one while it is locked, the notification changes to "{{ui:phone.push.outcome.locked}}" and keeps its buttons. If you already answered on the computer it changes to {{ui:phone.push.outcome.already}}, and if the answer could not be sent it changes to {{ui:phone.push.outcome.failed}}. In that last case, tap the notification and answer in the app.
- When you answer a permission request, question or plan on the computer, on the web or in the app, its notification disappears from the phone too. The same goes for a loop's question about a direction, a question a bot left, and the approval of a bot's run. If the phone was off or offline, it disappears after the phone reconnects. If that took more than an hour, it disappears once you open the app and it connects to that computer. On an iPhone it may stay until you open the app.
- With {{ui:phone.settings.liveProgress}} on, a running task shows as a progress card in the notification shade. The number in the circle (such as 3/7) is which step it is on, the large text is the step it is doing now, and the small text is the task's name. The bar below is split into one part per step, so you can see which steps are done and which are left. Expand the card to see a list of the step just finished, the current step and the next two; the rest are counted, as in "+2 more steps". Several tasks gather into one group per computer; collapsed, the group shows one line per task, "task name · 3/7 · step", with tasks that wait for you on top. On Android 16 and later one task also shows in the status bar, as 3/7: a task that waits for you if there is one, else the one already there. Its card shows the step name and the bar without the list.
- Choose how these notifications look in {{ui:phone.settings.title}} → {{ui:phone.settings.liveLayout}}. {{ui:phone.settings.liveLayoutCards}}, the default, keeps one card for each task, and the same card goes from progress to question to result. {{ui:phone.settings.liveLayoutBoard}} gathers two or more tasks on one card, with how many wait for you, run and are done, and a line for each task. Its buttons answer the task that has waited longest.
- The progress card's buttons work without opening the app. While the task runs it has {{ui:phone.push.action.stop}} and {{ui:phone.push.action.open}}. Tapping {{ui:phone.push.action.stop}} asks "{{ui:phone.push.action.stopPrompt}}" first; tap it again within 15 seconds to stop. While it waits for your permission, it shows what is asked with {{ui:permission.allow}} and {{ui:permission.deny}}, and an answer given here shows on the permission request notification too. When the task finishes you see a one-line result, the changed files and {{ui:phone.push.action.result}}; when it fails, {{ui:phone.push.action.retry}}. {{ui:phone.push.action.retry}} sends "{{ui:phone.push.retryPrompt}}" to that pane. These buttons also work only after you unlock the phone.
- You can turn notifications off for each workspace. Tap the bell next to a workspace's name to turn its notifications off; the bell is then struck through. Tap it again to turn them back on. Every workspace starts on, and the choice is for this phone only, so other phones connected to the same computer still get them. A notification can still arrive if the app has not seen that workspace yet, or has not had the computer's list for over a day.
- Tapping a notification opens that session. You get no notifications about a session while it is on your phone's screen.
- Tapping a notification that a trigger action waits for approval opens {{ui:automation.approvals.title}} on the {{ui:phone.tabs.bots}} tab. A bot report's notification without a pane opens {{ui:phone.bots.view.reports}}.
- Notifications are private on the lock screen: if you chose to hide sensitive content there, the title and text are hidden.
- The computer encrypts each notification so only this phone can read it; the relay and Google can't. Notifications go through the relay, so over a direct Tailscale connection they still arrive, as long as the computer can reach the internet.
- Both the desktop app and the phone app need a version with this feature. A desktop app without it sends no notifications. If you paired with a very old phone app, pair again.
- The default relay moved to a new server in 0.4.58. If a phone paired before then gets no notifications, pair it again once with the QR code.
- While phone access is off on the computer it sends nothing, and when you turn it back on it does not report what happened in the meantime.
- In the iPhone app (not released yet) running tasks show as one Live Activity on the Lock Screen and in the Dynamic Island. With one task it shows the current step's name and number, a list of steps (the one just finished, the current one and the next two), a bar of the steps and the time it has run. With several, it shows "3 tasks · 1 need you" and a line for each task with its name, 3/7 and a small bar, up to three lines; the rest are counted, as in "+1 more". A task that waits for you turns orange and comes first, and the Dynamic Island shows it too; touch and hold the Dynamic Island to see the list of steps. Tap a line or the Open button to open the session. A task that ended stays as a result line for a few minutes and then goes away. A Live Activity starts while the app is open. Once it has started, the computer keeps changing it through the relay even after you close the app (this needs the relay and the APNs key in Firebase to be set up). What it sends about your tasks is encrypted, so the relay, Google and Apple cannot read it. If it has not changed for a while, it says "No update". Turn it off with {{ui:phone.settings.liveProgress}} in {{ui:phone.settings.title}} (shown only when Live Activities are allowed for the app in the iPhone's Settings).
- On iPhone, touch and hold a permission notification to see {{ui:permission.allow}} and {{ui:permission.deny}}. On iOS 17 and later the waiting line of the Live Activity has the same buttons. Whichever you tap, iPhone first asks you to unlock, then the answer is sent and the result, such as "{{ui:phone.push.outcome.allowed}}", shows in its place.

When the app crashes it sends the developers only where it stopped, never conversations, commands or paths. You can turn {{ui:phone.settings.crashReports}} off in {{ui:phone.settings.title}}.

## Screen view {#screen}
Watching a computer's screen from the phone and, if you allow it, controlling it is a {{ui:badge.beta}} feature.

> [!warning]
> Since 0.4.58, screen view & control is paused (on the Mac and on Windows). The phone offers no screen button, and Settings on the computer has nothing for screen view. The access you set for each phone and the permissions you granted are kept and come back when it returns.

## Desktop app update {#desktop-update}

When the Mac or Windows app has a new version, a **{{ui:phone.appUpdate.title}}** strip appears above that computer's session list on the phone. Press **{{ui:phone.appUpdate.install}}** and the computer downloads the new version, installs it and restarts the app. You do not need to be at the computer.

- When requests are running, it first tells you how many will stop and goes on only once you confirm.
- The connection drops for a moment while the app restarts and comes back by itself.
- The computer downloads the update from the official address and installs it only after checking its signature. The phone only tells it to start.
- This works with computers on 0.4.55 or later.

## Change the relay address {#own-relay}
The default relay (Cloudflare) is built into the app, so usually there is nothing to change. To use another relay, open the folded {{ui:settings.advancedTitle}} group at the bottom of the {{ui:settings.remote.phoneTab}} tab.
- {{ui:settings.mobileRemote.relayLabel}}: enter the relay's address (`wss://…`) and click {{ui:settings.mobileRemote.applyButton}}. Leave it empty to use the default relay.
- {{ui:settings.mobileRemote.legacyAppsToggle}}: off by default. Turned on (after a warning), very old phone apps without a device token connect with the {{ui:settings.mobileRemote.legacyKeyLabel}} shown below it alone, without approval. Anyone who knows that key can control this computer remotely, so turn it on only when you need it and off again afterwards. The current app does not need it.
