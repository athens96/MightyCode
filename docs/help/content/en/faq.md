---
title: FAQ and troubleshooting
order: 13
section: faq
---
## I can't send a request {#cannot-send}
- The reason is shown under the composer. If a CLI isn't installed or needs a sign-in, check {{ui:menu.settings}} → {{ui:settings.nav.tools}}.
- Terminal panes can't take attachments. Use an AI pane.
- While a task runs, {{kbd:Enter}} by default queues instead of sending right away. If you pick an agent under {{ui:composer.busySend.title}} below the composer, it runs right away in a new worktree with that agent. See [Keep asking while it runs](agent-pane.md#queue).

## The model I want isn't in the list {#model-missing}
1. Open the model chip and click {{ui:composer.model.refresh}}.
2. If it's still missing, click {{ui:settings.cliAccounts.resetModelsButton}} on the Claude row of the {{ui:settings.nav.tools}} tab.
3. You can add model names of your own under {{ui:settings.phaseModels.registeredTitle}} on the {{ui:settings.nav.models}} tab.

## My sign-in keeps dropping {#login}
Turn on {{ui:settings.cliAccounts.autoLoginToggle}} on the {{ui:settings.nav.tools}} tab. Sign-in starts again the moment it drops, and the failed request is resent. See [When the sign-in drops](approvals.md#login-recovery).

## Korean input breaks into separate letters {#korean-input}
In the menu bar's {{ui:menu.workspace}} menu, click {{ui:menu.reconnectInputMethod}}. If it keeps happening, save a diagnostics file with {{ui:menu.saveInputDiagnostics}} and send it to us.

> [!warning]
> Don't overwrite the app's files while it runs, and don't open a second copy of the app. That can break the connection to the macOS input method, so Korean breaks into separate letters. Let the app install a downloaded update when it quits, or use {{ui:settings.appUpdate.restartNowButton}} inside the app ([Updates](getting-started.md#update)).

## Antigravity declines a command or a file write {#antigravity-denied}
Antigravity cannot ask while it works, so it skips what it would have to ask about and finishes the turn. The pane then shows a card listing what it declined. {{ui:permission.allowOnce}} or {{ui:antigravity.permission.allowAlways}} continues in the same conversation; you do not need to edit the rules file yourself. See [Antigravity's permission card](approvals.md#antigravity-permission).

## {{ui:antigravity.permission.allowAlways}} is off on an Antigravity card {#antigravity-once-only}
A command that chains, pipes, redirects or may delete data offers only {{ui:permission.allowOnce}}. A rule allows every command that starts with its text, so keeping such a rule would be risky. See [Antigravity's permission card](approvals.md#antigravity-permission).

## My phone won't connect {#phone}
- Check that {{ui:settings.mobileRemote.allowToggle}} ({{ui:windows.mobile.allow}} on Windows) is on in the {{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}} tab on the computer.
- If the status is stuck on connecting to the relay, click {{ui:settings.mobileRemote.reconnectButton}}.
- If the phone's {{ui:phone.tabs.hosts}} tab shows {{ui:phone.hosts.reachability.unauthorized}}, the computer made a new key or unpaired this phone. Pair again with the QR code.
- A sleeping computer can't be reached. While it is plugged in, it does not go to sleep by itself as long as an agent works ({{ui:settings.keepAwake.toggle}}), but it does when you close the lid, run on battery or put it to sleep yourself. To reach it when nothing is running too, change the operating system's sleep settings ([Stay awake](settings.md#keep-awake)).
- If a phone paired before 0.4.58 gets no notifications, pair it again once with the QR code: the default relay moved to a new server ([Notifications](phone.md#notifications)).

## Does closing a pane lose the conversation? {#history}
No. The conversation stays as a CLI session. When you add an agent pane on the same folder, choose {{ui:resume.choice.resume}} to continue it. See [Continue an earlier session](layout.md#resume).

## Does the app slow down with many panes or long conversations? {#many-panes}
It is built not to. The screen keeps only the latest blocks of each pane (120 for a pane on screen, 24 for one hidden behind another tab). When you scroll up, the top of the conversation shows how many earlier blocks there are, and near the top it loads 100 more. You stay where you were reading. A long tool output is fetched only when you open its block, and a picture only when it comes on screen. Panes of a workspace you are not using go to disk after a while and come back when you open them. The app keeps up to the latest 400 blocks of each pane; the whole conversation stays in the CLI's session. {{ui:pane.menu.copyLog}} in the pane menu copies everything the app has, not only the part on screen.

## Where is my data kept? {#data}
The app's settings and history stay on this computer. See where under {{ui:settings.appInfo.stateLocationLabel}} on the {{ui:settings.nav.about}} tab. Requests to the AI are sent by each CLI to its own company's service. With the phone remote, content passes the relay encrypted.
