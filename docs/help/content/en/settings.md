---
title: Settings
order: 9
section: settings
---
Open {{ui:menu.settings}} ({{kbd:⌘,}}) or the settings button at the bottom of the sidebar. Pick a tab on the left, and close with {{ui:settings.closeButton}} or {{kbd:Esc}}. The last tab you viewed is remembered. The tabs are, in order: {{ui:settings.nav.general}}, {{ui:settings.nav.models}}, {{ui:settings.nav.styles}}, {{ui:settings.remote.navTitle}}, {{ui:settings.nav.companion}}, {{ui:settings.nav.tools}}, {{ui:settings.nav.about}} and {{ui:settings.nav.labs}}.

## General {#general}
Under {{ui:settings.display.sectionTitle}} on the {{ui:settings.nav.general}} tab you set how the app looks.
- {{ui:settings.display.themeLabel}}: {{ui:settings.display.themeDarkWindows}} or {{ui:settings.display.themeLightWindows}}. The button at the bottom of the sidebar switches it too.
- {{ui:settings.display.languageLabel}}: the app's language. See [Change the language](getting-started.md#language).

![[settings-general]]

### Text size and font {#text}
The {{ui:settings.text.sectionTitle}} group on the same tab changes the text of the whole app.
- {{ui:settings.text.sizeLabel}}: pick from 85% to 150%. Conversations, the composer, the sidebar, Settings and terminals grow and shrink together.
- {{ui:settings.text.uiFontLabel}}: the font of the app itself, such as the sidebar, menus, buttons and Settings. Pick any font installed on this computer; {{ui:settings.text.fontSystem}} is the system font (the macOS font on a Mac, Segoe UI on Windows).
- {{ui:settings.text.transcriptFontLabel}}: the font of agent replies, your own messages, the composer, and the body text of Mighty cards and boards. {{ui:settings.text.sameAsInterface}} follows the interface font.
- {{ui:settings.text.codeFontLabel}}: the font of code blocks, inline code, tool output and command rows, and terminal panes. Only monospaced fonts are listed: the installed fixed-pitch fonts, plus coding fonts such as JetBrains Mono, D2Coding, Fira Code, Cascadia Code, Cascadia Mono and Consolas when installed. The default at the top uses SF Mono for code and Menlo for terminals on a Mac, and Cascadia Mono (Consolas without it) on Windows. On a Mac, if the chosen font is removed, terminals fall back to Menlo. Open terminals change at once. Paths, versions, counts and other monospaced text in the app itself keep the system monospaced font.
- Under each font, a one-line preview is drawn in that font.
- {{ui:settings.text.reset}} puts the size and all three fonts back as they were.

On a Mac the View menu's {{ui:menu.textBigger}} ({{kbd:⌘=}}), {{ui:menu.textSmaller}} ({{kbd:⌘-}}) and {{ui:menu.textActualSize}} ({{kbd:⌘0}}) change the size too, and on Windows {{kbd:Ctrl+=}} / {{kbd:Ctrl+-}} / {{kbd:Ctrl+0}} (while the cursor is in a terminal pane on Windows, the terminal takes these keys). A change applies at once and stays after the app is reopened.

### Agent panes {#agents}
The {{ui:settings.agents.sectionTitle}} group on the same tab holds the settings for agent panes and a few key tips.
- {{ui:settings.display.statusLineToggle}}: runs the status line command from your Claude settings and shows it under the composer.
- {{ui:settings.delegation.toggle}}: on by default. Claude panes can open child panes in their own worktrees, and {{kbd:⌘Enter}} in a running Claude pane runs your request in a new one. See [Mighty Orchestration](delegation.md#enable).
- {{ui:loop.host.settings.toggle}}: off by default. Turning it on shows the {{ui:loop.ui.tab}} tab in the sidebar and {{ui:loop.ui.sendMenu}} in the send menu. You set a goal and its done criteria, and the app keeps asking the agent to fix things until every criterion passes. See [Loops](loops.md#enable).
- {{ui:settings.agents.checklistToggle}}: on by default. While on, Gemini, Codex, opencode and Hermes get a short instruction to keep a plan (a checklist) while they work, so the progress panel shows real plan steps. The pane's request keeps only what you typed. When off, or when no plan comes, the panel shows what the agent does as steps ([Mighty View](agent-pane.md#diagram)).
- {{ui:settings.editor.label}}: what {{ui:editor.open}} starts. Choose Auto (the first one found), one of the editors found on this computer, or {{ui:settings.editor.system}}. The editors are looked for again each time Settings opens ([open in an editor](terminal-files-browser.md#open-in-editor)).
- The tips below them: {{kbd:Enter}} sends and {{kbd:Shift+Enter}} starts a new line. Drag a tab onto another to merge them, or to an edge to split. The command pane is an interactive terminal that opens your login shell on a Mac, and PowerShell (or cmd if it is missing) on Windows.
- Issue trackers (GitHub, Linear, Jira, GitLab, MightyWork) are connected per workspace, not here: {{ui:integrations.menu.settings}} in the workspace's menu in the sidebar. See [Start from an issue](delegation.md#issues).

### Terminal {#terminal}
The {{ui:settings.terminal.sectionTitle}} box on the same tab sets the terminal panes' {{ui:settings.terminal.predictionLabel}}. In terminals with a slow round trip, such as SSH machines, what you type shows faintly right away instead of after the server's echo. When the output arrives, the real characters are drawn in its place.
- {{ui:settings.terminal.predictionOff}}: the default. Nothing is predicted.
- {{ui:settings.terminal.predictionAuto}}: measures how long a typed character takes to come back and shows predictions only while it is slow (over 60 ms on average). A fast terminal, such as a shell on this computer, shows none.
- {{ui:settings.terminal.predictionAlways}}: shows predictions whenever it can.
- Nothing is shown for input that does not appear on screen, such as a password, in full-screen programs such as vim, or in programs that hide the cursor (TUIs such as Claude Code). After Enter, nothing is drawn until the server echoes the first character back, so input without an echo never appears. Nothing is drawn while text stands to the right on the line (an autosuggestion, for example) or at the end of the line either.
- A change applies from the next character typed in each terminal pane. Predicted characters are only drawn on screen; they never join the shell's output or what `mighty pane read` reads.

### Voice input {#voice}
The {{ui:settings.voice.sectionTitle}} group on the same tab configures voice dictation and spoken answers. Mic buttons are available in the agent composer ({{kbd:⇧⌘M}} on Mac, {{kbd:Ctrl+Shift+M}} on Windows), the loop creation sheet, and bot memory fields.
- {{ui:settings.voice.enabledToggle}}: on by default. Turn off to hide mic buttons across composers and sheets.
- {{ui:settings.voice.languageLabel}}: speech recognition language. Follows the app language by default, or pick Korean, English, Japanese, or Chinese.
- {{ui:settings.voice.engineLabel}}: choose Auto (uses local Whisper when installed, otherwise the OS engine), Local Whisper, or OS native engine. The line underneath shows whether the active engine runs on-device or on a server. Mac uses Apple Speech or local `whisper-cli`; Windows uses Windows Speech Recognition and shows a {{kbd:Win+H}} hint if Web Speech is unavailable or a speech language pack is missing.
- {{ui:settings.voice.handsFreeToggle}}: off by default. When on, dictation sends automatically after ~1.5 s of silence; press {{kbd:Esc}} to cancel.
- {{ui:settings.voice.readAloudToggle}}: off by default. When on, the app reads the agent's final answer aloud when a turn finishes, with a {{ui:voice.readAloud.stop}} button while speaking. The phone app has the same toggle in Settings, and approval cards on the phone accept short spoken "allow" or "deny" commands via the mic button.
- {{ui:settings.voice.whisperTitle}}: download or remove official `whisper.cpp` GGML models (`base`, `small`, `large-v3-turbo`) directly from Settings. Korean works best with `small` or larger. Downloads are verified once against a pinned SHA-256 checksum before moving into `~/.mightycode/models`, and a small `.verified` sidecar records the verified hash, size, and modification time so subsequent restarts never re-hash large model files. Manually copied models can be verified in the background with {{ui:settings.voice.modelVerify}}, and `whisper-cli` detection is shown above the list.

### Background work {#background}
With {{ui:daemon.settings.toggle}} on in the {{ui:daemon.settings.sectionTitle}} group on the same tab, agent runs and terminals no longer stop when you quit the app or it restarts for an automatic update. It is on by default.
- While on, the app starts its own executable as a background bot with no window (`MightyCode --daemon`). One runs per data folder, and the agent runs (Claude, Codex, Antigravity, pi, opencode, Hermes) and terminal panes' shells started from then on belong to it. The app still draws the panes, the transcript and the approval cards.
- When you quit, the dialog lists active agents and terminals in use separately. It skips shells waiting at a prompt. A program opened in a terminal, such as Claude, counts as a terminal in use even when waiting for input. Terminals whose status could not be checked appear separately.
- **{{ui:daemon.quit.keep}}** keeps work running and reconnects when you open the app again. **{{ui:daemon.quit.stopAll}}** ends agent runs and terminal sessions. **{{ui:daemon.quit.cancel}}** returns to the app. With no work running, the app quits without asking. Restarts for automatic updates keep your work running.
- Reopen the app to pick up. An agent pane continues from the output that came while the app was closed, and the approval and question cards that were waiting (pi's dialogs and opencode's and Hermes's questions too) show again, to be answered in that pane. [Delegated child panes](delegation.md) carry on too, and when one ends its report and worktree flow reach the parent as usual. A terminal pane gets its shell and its scrollback (the last 2 MB) back when it opens. The background bot keeps the last 8 MB of output of each run.
- The status line in Settings shows the background bot’s PID, the number of processes including idle shells, and the size of the stored output. {{ui:daemon.settings.stop}} ends the background bot and all the work in it. With nothing running and no app attached, the background bot exits on its own after 10 minutes.

> [!note]
> What continues is every agent's runs and terminal panes. Shell command runs and sandboxed runs stop when the app closes. A run that was picked up keeps its Mighty connection (terminal and delegation tools, activity). A tool row or answer that began just before the app closed may show only its end, and actions Antigravity was refused before the app closed do not show on its permission card after the turn. A waiting request too large to hand to the next app is declined as the app closes, and the pane says so. If the background bot ends abnormally, its work ends with it and the panes show as stopped. When an update leaves the background bot and the app on different versions, the app does not attach and asks whether to stop the earlier background bot's work. Only the same user on this computer can connect to the background bot (on a Mac a socket with permissions 0600, on Windows a named pipe only the current user opens, with the token in the data folder's `daemon/token`).

### Stay awake while agents work {#keep-awake}
With {{ui:settings.keepAwake.toggle}} on in the same group, the computer does not go to sleep by itself while an agent works. It is on by default and works **only while the computer is plugged in**.
- It applies while any agent pane, bot, loop, delegated child pane or compared run is under way on this computer. A run waiting for your approval or answer counts too, so you can answer it from your phone or the web. A terminal pane that is just open does not count.
- About 30 seconds after the last run ends, the computer sleeps by its own settings again. Unplugging it, turning the switch off or quitting the app ends it at once.
- Only the sleep that comes from not using the computer is held back. The screen turns off as usual.

> [!warning]
> The computer still sleeps, and the work stops, when you close a laptop's lid, while it runs on battery, and when you choose Sleep yourself. It is not kept awake either after you quit only the app and the [background bot](#background) carries on the work: keep the app open, or change the operating system's sleep settings.

### Running without a window (server) {#server}
You can run all of Mighty Code (the phone link, the remote mirror, the `mighty` command, schedules and triggers, the background bot link) without opening its window. This suits a signed-in Mac or PC you use from your phone or from scripts.
- `mighty server start` starts the app without a window (`MightyCode --server`, not the background bot's `--daemon --headless`), waits until it answers and prints its status as JSON. On the Mac there is no Dock icon and no menu bar.
- Commands such as `mighty status`, `mighty agent new`, `send` and `wait` work as usual. `mighty server status` shows whether a window is open, the version, the PID and the uptime.
- To get a window, open the app again (on the Mac from the Dock or Finder, on Windows by starting it once more). A second app never runs on the same data folder: the running server opens its window. `mighty server show` does the same. Closing that window keeps the server running without one, and ⌘Q asks you to choose {{ui:server.quit.closeWindow}} or {{ui:server.quit.stop}}.
- `mighty server stop` quits the app as usual. With {{ui:daemon.settings.toggle}} on, the background bot's work keeps running; `--stop-all` stops it too. SIGTERM on the Mac and closing the console on Windows quit the same way.
- Turn on {{ui:server.settings.loginToggle}} in {{ui:daemon.settings.sectionTitle}} to start the server when you log in (on the Mac a LaunchAgent in `~/Library/LaunchAgents`, on Windows the current user's Run registry key). It is off at first and takes effect from the next login.

> [!note]
> A terminal pane's shell starts when a window first shows that pane (as on a start with a window). Closing the window keeps shells that already run going, and `mighty pane read` reads them. When something needs you, such as approving a phone, the window opens.

## Models {#models}
{{ui:settings.phaseModels.sectionTitle}} on the {{ui:settings.nav.models}} tab sets which model each phase of work uses, for this whole computer. The phases are {{ui:settings.phaseModels.phase.planning}}, {{ui:settings.phaseModels.phase.execution}}, {{ui:settings.phaseModels.phase.review}} and {{ui:settings.phaseModels.phase.subagents}}.
- Leave a phase at {{ui:settings.phaseModels.defaultOption}} and the CLI decides.
- {{ui:settings.phaseModels.paneModel}} uses the model picked on the pane's model chip.
- Model names that aren't listed can be added under {{ui:settings.phaseModels.registeredTitle}} with {{ui:settings.phaseModels.addButton}}. If the model supports effort, turn on {{ui:settings.phaseModels.supportsEffortLabel}}.

![[settings-models]]

## Styles {#styles}
The {{ui:settings.nav.styles}} tab manages your list of styles: register styles from files, review them, and allow or block them. If the list looks wrong, click {{ui:settings.styles.rescanButton}}. Hover over a style's name to see its id, hash and counts. See [Styles](styles.md#custom) for details.

![[settings-styles]]

## Remote connection {#remote}
The {{ui:settings.remote.navTitle}} tab lets other computers (Mac or Windows) and phones use this computer's workspaces, or opens the workspaces of another computer. Under a line of introduction at the top there are three tabs.
- {{ui:settings.remote.shareTitle}}: turn sharing on and off with {{ui:settings.remote.startSharing}} / {{ui:settings.remote.stopSharing}} beside the status line at the top. Pick the {{ui:settings.remote.pickWorkspaces}}, and see the {{ui:settings.remote.viaPairing}} and {{ui:settings.remote.viaTailscale}} rows under {{ui:settings.remote.methodsTitle}}. See [Share this computer](remote.md#share).
- {{ui:settings.remote.connectTitle}}: connect to another computer with a pairing link or a Tailscale address, and manage your connections in the {{ui:settings.remote.connectionsTitle}} list below. See [Connect to another computer](remote.md#connect).
- {{ui:settings.remote.phoneTab}}: pair a phone. See [Phone](#mobile) below.

{{platform:windows}} Under the {{ui:settings.remote.shareTitle}} and {{ui:settings.remote.phoneTab}} tabs there is a {{ui:settings.remote.firewallTitle}} group. See [Windows Firewall](remote.md#firewall).

### Phone {#mobile}
The {{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}} tab lets phones connect, pairs a phone with a QR code, and manages connected devices. There is no relay to set up. See [Phone remote](phone.md#pair). The folded {{ui:settings.advancedTitle}} group holds the {{ui:settings.mobileRemote.relayLabel}} field for a relay you run yourself (with its {{ui:settings.mobileRemote.applyButton}} button and the default address under it) and the {{ui:settings.mobileRemote.legacyAppsToggle}} switch. It starts open when either was changed from its default.

Screen view & control is paused for now, so Settings has nothing for it ([Screen view](phone.md#screen)).

## Mighty Pet & alerts {#companion}
The {{ui:settings.nav.companion}} tab sets up Mighty Pet and the completion notification.
- Turn on {{ui:companion.settings.enabled}} to keep the pet above other apps. Drag it to move it. Each click switches between progress and {{ui:companion.preview.title}} (a click alone never closes the bubble), and the pet waves or jumps ({{ui:companion.settings.motion}} keeps it still). The × closes just the bubble. The paw button in the status bar hides or shows the pet. Right-click that button for its status panel.
- With {{ui:companion.settings.task}} on, progress opens when tasks start or finish. Completion notices close after six seconds. A preview you opened stays open. An approval or question takes priority. Clicking the pet never sends a reply. Your previous view returns after you handle all requests.
- In **{{ui:companion.preview.title}}**, click the task count for the full list, with tasks needing attention first. Click a row to open its chat or loop. Click today’s token count for model usage and the last known limits on each computer. Totals exclude disconnected computers. If a connected computer has no current data or uses a different date or time zone, the total shows “–” and usage is listed by computer.
- {{ui:companion.settings.previewDetails}} is on by default and shows custom chat titles, bot handles, computer names and local results from the current task. Turn it off to hide them, for example while sharing your screen; tasks then show only their kind, such as bot, chat or loop. While it is on, each row in {{ui:companion.preview.tasks}} is titled with what the task is doing now (the step in progress, else the request's title or the loop goal), with the bot handle, kind, computer and agent on the line under it. Paths, addresses and anything that looks like a secret are never shown. Click an image to zoom in. To view HTML, choose {{ui:companion.preview.open}}. The back arrow returns to the previous page. Clicking the pet while zoomed in goes back to progress.
- The bubble shows the request, the current step and the time taken. You can also answer approvals there ({{ui:permission.allowOnce}} / {{ui:permission.deny}}). The symbol button on an approval, question or plan bubble opens that pane, where you see the whole request or type your own answer. The arrow at the right end of the bubble's heading folds it to the heading (the pane, its state and the time taken) and the pager, and opens it again; the fold stays the next time the app opens, and a press elsewhere on the heading still opens the pane.
- Over the bubble sits the {{ui:graph.progress.title}} card of that pane's latest request: the same as the pane's progress panel, with the request number, the steps done, its state, every step and piece of background work, each with its time. With more than eight lines the card's list scrolls inside it, opening on the current step. Click the card's header to fold it to the header and again to unfold it; it stays folded the next time the app opens. Click a step line to open that pane. A request with no steps and no background work has no card, and neither does a bubble that shows an approval, question or plan, or a closed bubble.
- {{ui:companion.settings.pet}}: choose the pet. Add more with {{ui:companion.settings.import}}, read the pets again with {{ui:companion.settings.reload}}, and put Mighty Pet and its bubble size back where they started with {{ui:companion.settings.resetPosition}}.
- {{ui:companion.settings.motion}}: less movement.
- {{ui:companion.settings.macNotifications}} ({{ui:windows.notifications.toggleLabel}} on Windows): a Mac notification when a request finishes successfully. Clicking it opens that pane. The notification never contains the request or its result.
- {{ui:terminalNotifications.toggle}}: marks a pane when its terminal or CLI sends a notification or rings the bell. An OS notification is sent only while the app is in the background or you are looking at another pane. On at first ([Notifications and the bell](terminal-files-browser.md#terminal-signals)).
- Under it, the system's notification permission is shown, and {{ui:windows.notifications.settingsButton}} opens the system's notification settings.

![[settings-companion]]

![[companion-pet]]

## Automation and the command line {#automation}
The {{ui:automation.settings.sectionTitle}} box of the {{ui:settings.nav.companion}} tab sets where to tell when an agent pane's state changes. Requests, file contents and tokens are never sent anywhere.
- {{ui:automation.settings.events}}: choose from {{ui:automation.event.started}}, {{ui:automation.event.blocked}}, {{ui:automation.event.waiting}}, {{ui:automation.event.done}}, {{ui:automation.event.failed}} and {{ui:automation.event.stopped}}. Waiting, done and failed are on at first. The webhooks and the status command both follow them.
- {{ui:automation.webhooks.title}}: up to five Slack, Discord or other HTTPS addresses. They are kept in the system keychain (Credential Manager on Windows) and shown only in part. A post carries the title, the state and the workspace and pane names, nothing else. {{ui:automation.webhooks.test}} sends a test message. The same state of the same pane posts once in 5 seconds, each address at most six times a minute, and a server error is tried once more.
- {{ui:automation.hook.title}}: runs this command in the pane's folder when it reaches a chosen state. The state comes in environment variables, never arguments: `MIGHTY_EVENT`, `MIGHTY_STATE`, `MIGHTY_PREVIOUS_STATE`, `MIGHTY_REASON`, `MIGHTY_WAITING` (the background tasks it waits on), `MIGHTY_PANE_ID`, `MIGHTY_PANE_TITLE`, `MIGHTY_AGENT`, `MIGHTY_WORKSPACE_ID`, `MIGHTY_WORKSPACE_NAME`, `MIGHTY_WORKSPACE_PATH`. It is stopped after 20 seconds.
- {{ui:automation.api.title}}: whether the `mighty` command can control the running app. {{ui:automation.api.rotate}} replaces the token and closes the connections that were open.

For a status command per repository, write it in `.mighty.local.yaml`. Like [the other settings there](delegation.md#mighty-yaml) it runs only once approved, and the shared `.mighty.yaml` may not hold one.

```yaml
hooks:
  command: ./scripts/notify.sh
  on: [blocked, done, failed]   # started, blocked, done, failed, stopped
  timeoutSeconds: 20            # 1-300
```

### The mighty command {#cli}
On the Mac, {{ui:shellCommand.install}} in the {{ui:menu.workspace}} menu installs `~/.local/bin/mighty`. `mighty`, `mighty folder` and `mighty "request"` open a folder as before; a folder named like a command opens as `mighty ./status`. The commands below talk to the running app and answer in JSON. After an app update, the installed `mighty` becomes the new version the next time the app starts. A script you edited, a symbolic link and another program's `mighty` are left as they are; if such a `mighty` does not know a new command, install it again from the menu.

On Windows the `mighty` command is `bin\mighty.exe` in the install folder. The setup program's "Add the mighty command to PATH" (on by default) puts that folder on your user PATH. If the app only ever updated itself, press {{ui:shellCommand.windows.addPath}} under {{ui:automation.api.title}} in the {{ui:settings.nav.companion}} tab. Then use the same commands as on the Mac in a newly opened cmd, PowerShell or Windows Terminal: arguments, pipes (`| jq`, `> out.json`, standard input with `-`), exit codes and Ctrl+C pass through as they are. Opening a folder (`mighty folder`) is Mac-only for now. Calling the app directly, as in `MightyCode.exe --cli status`, also shows its output in the console, but the shell does not wait for it and it can land after the prompt, so use `mighty`.

```sh
mighty status                                   # workspaces, panes, state, attention, worktree, port block
mighty workspace list
mighty pane list --workspace <id>
mighty pane read <pane> --lines 100
mighty agent new --workspace <id> --agent codex --worktree
mighty agent send <pane> "fix the tests"
mighty agent wait <pane> --until done --timeout 600
mighty pane wait-output <pane> --regex "passed|failed" --timeout 300
mighty events --type pane.state
mighty server start                             # start without a window (status, show, stop [--stop-all])
mighty bot list                                 # bots and their schedules and triggers (bot new|update|pause|resume|run)
mighty bot doctor --fix                         # bots' security and health check (--fix removes hidden characters only)
mighty event emit release.done --data '{"version":"0.6.3"}'   # run the triggers waiting for this event
```

- Pane ids are the app's own and never change. States are `idle`, `running`, `blocked` (waiting for an approval or an answer), `waiting`, `done`, `failed` and `stopped`.
- `waiting` means the agent's turn is over but background agents or commands it started still run. The pane header, sidebar, phone list and detail view, and pet progress card show {{ui:session.state.waiting}} with counts by task type. Approvals and questions take priority. The pane is not done yet, so `agent wait --until done` waits until that work ends and the pane really finishes. `pane.state` events and `pane list` carry the counts in `waiting` (`agents`, `commands`, `others`, `total`).
- `agent send` is the same as sending from the composer: a busy pane queues it. Give `-` to read the text from standard input.
- `agent wait` and `pane wait-output` wake only when a state or output changes. `pane wait-output` looks at each new line after the wait began.
- Lines that look like secrets are hidden in `pane read` and in output. `events` writes one event per line (`pane.state`, `attention`, and `run.completed` with its cost).
- Exit codes: 0 ok, 1 error, 2 timeout.
- Only the same user on this computer can connect (a 0600 socket on the Mac, a named pipe only the current user opens on Windows), and every request needs the token in the data folder's `control/token`. Reach an app started with `--profile` with `mighty --profile <folder> status`.
- On Windows, when the app runs as administrator, `mighty` reaches it only from a terminal opened as administrator too. A normal terminal is told why and ends with exit code 1 (otherwise any program of yours could drive the agents as administrator). An administrator terminal also reaches a normal app. Another user account cannot connect, even an administrator's.

### Schedules and triggers {#schedules}
The {{ui:automation.jobs.sectionTitle}} box in the {{ui:settings.nav.companion}} tab starts agent work at set times or on events. Pick a workspace to see its schedules and triggers, each with its next run and last result. At the top are today's spend, the daily budget and today's automation digest.
- **Schedules**: a 5-field cron line (`0 9 * * 1-5`) or an RRULE subset (`FREQ=DAILY|WEEKLY|HOURLY`, `BYHOUR`, `BYMINUTE`, `BYDAY`). They follow this computer's time zone; a time skipped by daylight saving runs once right after the change, and a time that happens twice runs once, the first time.
- **{{ui:automation.form.precheck}}** (`precheck`): a shell command run first in the workspace folder at the schedule's time (60 seconds). The agent is called only when it exits 0; another code is a quiet skip (nothing to do), and one that cannot finish is skipped with the reason. {{ui:automation.jobs.runNow}} runs without it. `precheck` in `.mighty.yaml` is the same, and a changed one needs approval again.
- **Triggers**: GitHub (PR opened, review requested, CI failed, release published, PR merged, issue opened; the repository may be named as `owner/name`), Linear (an issue moving into a chosen state), a webhook, standing orders (a shell command run every few minutes that wakes the agent only when its output changes, up to a daily limit), {{ui:automation.kind.folder}} (drop-zone), {{ui:automation.kind.web}} (below), and MCP polling (below). GitHub is checked through `gh` with your own sign-in, at most every 5 minutes, and less often while nothing changes or you are offline. Linear uses the workspace's connected Linear.
- **{{ui:automation.kind.folder}}**: wakes a bot when files are added or modified (`folder.file_added`, `folder.file_changed`) in a chosen folder (defaults to `inbox/` inside the bot's folder). Supports glob/extension filters (`*.pdf, *.png, *.md`), a copy-settle debounce wait (1–60 seconds, default 4s), and optional subfolder watching. Uses OS filesystem events with no idle polling, ignores temp files (`.DS_Store`, `.crdownload`, `.part`, etc.), files written by the bot itself, and symlinks pointing outside the watched folder. Files that arrive while the bot runs are delivered once the run ends: a file moved in from before the run, a file that appeared while the bot used no tool (a browser download, a screenshot, a newly saved document), and one that appeared while a tool ran but carries a download or screenshot mark count as yours. A file one of the bot's tool calls names, or one that appeared without such a mark while a tool ran, counts as the bot's and is not delivered. A file the bot makes without naming it (an unpacked archive, a wildcard `cp -p`) can fire once by mistake. Applies `oncePer: subject` (path + content hash) by default and warns on wide home or system folders. Variables: `{{file.name}}`, `{{file.path}}`, `{{file.ext}}`, `{{file.size}}`.
- **{{ui:automation.kind.web}}**: checks a public `http(s)` web page or RSS/Atom feed every 15 minutes to 24 hours (default 60m) without shell commands (`web.page_changed`, `web.feed_item`). Supports auto-detect, page, or feed modes, optional CSS selectors (`main`, `#notices`), keyword filters, `ETag`/`Last-Modified`, and backoff on failure. Blocks private, loopback, and metadata IPs on resolved addresses and every redirect hop, caps responses at 512 KB, and applies outside-content (`event.outside=true`) and `<<<...>>>` prompt-injection protection. Variables: `{{web.url}}`, `{{web.title}}`, `{{web.summary}}`, `{{web.diff}}`.
- **Events**: takes the events sent with `mighty event emit <name> --data '{"version":"0.6.3"}'` (a `*` at the end, as in `release.*`, takes every event so begun). `scripts/release.py` sends `release.done` when a release is out.
- **Bot chains**: runs when another bot's request (`@name`, or `@*` for any bot) ends or fails. A bot never wakes itself, and a chain goes two hand-offs at most.
- **{{ui:automation.form.where}}**: any trigger may carry conditions, and runs only for events that pass them all. In the form each row is a {{ui:automation.form.whereField}}, a {{ui:automation.form.whereOp}} and a {{ui:automation.form.whereValue}}; {{ui:automation.form.whereAdd}} adds a row (up to 16). A field is one of the event's values (`author`, `base`, `labels`, `pr.title`, `data.key`) or one every event has: `type` (the kind, such as `github.pr.opened`), `subject` (what it is about: `PR#412`, `issue#7`, `run-123`), `source` (`github:owner/repo`, `linear`, `webhook:<name>`, `check`, `app`, `bot:@name`) and `actor`. The comparisons are `eq` (equal), `in` (one of comma-separated values), `has` (a comma-separated list such as `labels` holds the value), `matches` (a regular expression) and their opposites `not_eq`, `not_in`, `not_has`, `not_matches`; case is ignored. A field the event does not have fails `eq`, `in`, `has` and `matches` and passes their `not_` forms. With a row's {{ui:automation.form.whereIfPresent}} on, an event without that field passes the condition (`base: { eq: main, if_present: true }` in `.mighty.yaml`, shown as `base?=main` in the list). The old author, branch and label filters show as the conditions they mean (`author not_eq name`, `base eq main`, `labels has label`); the author and branch ones have {{ui:automation.form.whereIfPresent}} on, so as before an event without that value (a review request) is not held back.
- **Reading a webhook's body**: a webhook trigger reads the event's type, subject, title, link, actor and more fields from its JSON body. Under {{ui:automation.form.preset}} pick generic (`webhook.received`), GitHub (a type such as `github.pull_request.opened` from the `X-GitHub-Event` header and `action`, a subject such as `PR#7` from the PR or issue number, and `author`, `base` and `labels` fields) or MightyWork (a body such as `{"event": "task.stage_changed", "task": {"key": "MC-12", "stage": …, "previous_stage": …}, "actor": …}` becomes `mightywork.task.stage_changed` about the task's key, with `task.from`, `task.to`, `task.labels` and `task.version` fields), and write any box over the preset. A value is a JSON pointer such as `/task/key`, a dotted path such as `task.key`, or text with `{{…}}` in it such as `PR#{{pull_request.number}}`; `a || b` takes the first that is not empty. The type is a name as written, only its `{{…}}` read from the body (`deploy.{{env}}`). The body's values are always there as `data.key` too.
- **MCP polling**: an {{ui:automation.kind.mcp}} trigger calls a tool of an HTTP MCP server registered in the MCP hub every few minutes (2 at least, 5 by default) and compares the list of items in its result (at a path such as `/tasks`, by a key such as `key`) with the last look. The first look only sets a baseline and runs nothing. A new key is `<prefix>.created`, a watched field that changed `<prefix>.<field>_changed` (the old value as `<name>.from`, the new as `<name>.to`), a value added to a list field such as tags `<prefix>.labeled` and one removed `<prefix>.unlabeled` (the value as `label`; a list field makes no `_changed`, so a label runs a rule once); an item gone from the list or without a key says nothing. The source is `mcp:<server>`, the subject the item's key, and the item's values come as `<name>.*` fields (`task.stage`). The server is found by its name and signed in as the MCP hub does (the config's headers, the hub's OAuth sign-in, the bearer token variable, then Claude Code's own sign-in); a server run as a command (stdio) cannot be polled. When the server is not configured, needs a sign-in or lacks the tool, the trigger's row says why, the [{{ui:notice.tab.events}}](agent-pane.md#notices) tab notes it once each time the reason changes, and the next look waits longer (up to an hour). The MightyWork preset under {{ui:automation.form.preset}} reads tasks with `list_tasks` of the `mightywork` server (`{"project": "<key>", "limit": 100}`), watches `stage` and `tags`, and makes `mightywork.task.created`, `mightywork.task.stage_changed` and `mightywork.task.labeled`, `mightywork.task.unlabeled`: put your project key in the arguments' `project`. Polling only reads: it calls a tool whose name starts with `list_`, `get_`, `search_`, `read_`, `query_`, `find_` or `fetch_`, never one its server marks `readOnlyHint: false` whatever its name, and any other only with {{ui:automation.form.allowWrite}} (`allowWrite: true`) on.
- **{{ui:automation.form.do}}** (`do`): what a trigger or schedule does. `ask` (the default) sends the prompt to a new pane or a bot, as before. `develop` develops in a worktree of its own: a bot's job runs as that bot's child pane in a new worktree, as running a request in a new worktree from the composer does, and another job as a new pane with its own worktree. The request gets the steps "work in this worktree, run the tests, commit, and with `with.pr` (on by default) open a PR"; only `with.merge: true` merges the PR once its checks pass. It never works in the workspace folder itself, so with no worktree possible (not a git repository, or verification mode) it is recorded as failed. When it ends, the event `bot.develop.done` or `bot.develop.failed` follows (its subject the original event's, with `develop.pr` and `develop.branch`), which an `event: bot.develop.*` trigger can take. `run` has exactly `with.command` (`/release {{task.version}}`, `python3 scripts/foo.py`) run and its outcome reported: the app never runs it itself, the agent does under its own permissions, and with a `{{…}}` value missing from the event it does not run. `emit` sends another app event with `with.event` and `with.data` (values may use `{{…}}`); actions that make events chain three deep at most. A schedule has no policy to approve with, so it cannot `run` or `develop` with a merge.
- **{{ui:automation.form.policy}}** (`policy`): per trigger, `approve` (on by default for `run` and a merging `develop`, and can be turned off), `oncePer: subject` (never twice on the same PR or task; the last 1000 kept), `concurrency` (how many run at once: 1 by default for `develop` and `run`; events past it wait, ten at most, and run in turn, the rest are skipped), `cooldownMinutes` (minutes of rest after a start), `dailyCap` (starts a day), `maxRuns` (how many times it starts in all) and `until` (until when it takes events: `2026-12-05`, `2026-12-05 18:00` or RFC 3339). An approval shows as a card at the top of the notification box's [{{ui:notice.tab.events}}](agent-pane.md#notices) tab, and the OS and the phone are told once. Every skip and wait leaves its reason in that tab. See [Recipes](agent-pane.md#recipes) for how they fit together.
- **Prompt variables**: `{{pr.title}}`, `{{pr.url}}`, `{{pr.author}}`, `{{ci.url}}`, `{{release.tag}}`, `{{issue.title}}`, `{{file.name}}`, `{{file.path}}`, `{{file.ext}}`, `{{file.size}}`, `{{web.url}}`, `{{web.title}}`, `{{web.summary}}`, `{{web.diff}}`, `{{data.version}}` (an event's or webhook's JSON), `{{bot.handle}}`, `{{bot.answer}}`, and every event's `{{event.type}}`, `{{event.subject}}` and `{{event.source}}` in a prompt become their values; a missing one is empty.
- **What runs**: the prompt goes to a new pane (in a worktree if you like) or, with {{ui:automation.form.heartbeat}} on, into the pane of that name in the same conversation. You choose the agent and model.
- **Budget**: the daily budget only warns. When today's spend passes it, an OS notification and a phone notification say so once, and schedules and triggers keep running. When the bot home's head says it passed today's budget, {{ui:botHome.usage}} opens the usage and budget dashboard. The card of an older run (before 0.8.5) that could not start past the budget has the same button.
- **Notifications**: when automated work waits for an approval or an answer, your phone and the OS are told at once. Everything else goes into the run history and today's digest. Every run is also an `automation.fired`, `automation.skipped`, `automation.blocked` or `automation.finished` event in `mighty events`; turn on {{ui:automation.event.automation}} under {{ui:automation.settings.events}} and webhooks and the status command follow them too.
- **Why it did not run**: every event that reaches a trigger is kept in the notification box's [{{ui:notice.tab.events}}](agent-pane.md#notices) tab, with whether each trigger ran, the condition and value that stopped it, or that its bot was asleep. A policy's skips (already handled, cooling down, the daily cap), a wait for a running one and an approval waiting show there too.
- {{ui:automation.history.title}}: each run keeps its time, state, cost (from the usage ledger), result link (a PR the pane opened) and error. {{ui:automation.history.retry}} runs it again and {{ui:automation.history.continue}} opens its pane.

**While the app is closed**: turn on {{ui:automation.wake.toggle}} (off by default) and the computer starts Mighty Code without a window at the next scheduled time or when a trigger is due for a check (a LaunchAgent on the Mac, Task Scheduler on Windows, under your own account without admin rights). The app handles the missed schedules and checks the triggers that are due. Once its runs and any waiting approvals or questions are done and nothing happens for 5 minutes (1 minute if the checks found nothing new), it registers the next wake-up and quits by itself. Triggers keep their own interval, but while the app is closed they are checked at most every 15 minutes. A folder trigger finds the files that arrived while the app was closed. If the computer was asleep or off, it starts after it wakes. If the app is already open, the open app runs the schedule. The box shows whether the wake-up is registered, the next wake-up time and how the last one went; {{ui:automation.wake.again}} registers it again. With [{{ui:server.settings.loginToggle}}](#background) on, that server keeps running.

> [!warning]
> **Webhooks** are received only while the app runs; a server started without a window counts. To receive them while the app is closed, turn on [{{ui:server.settings.loginToggle}}](#background). With {{ui:automation.wake.toggle}} off, schedules and triggers stop when you quit (with [background work](#background) on, work already running continues but nothing new starts), and a schedule missed while the app was closed runs once, for its latest time, the next time the app opens. Turn on {{ui:automation.form.skipMissed}} to record it as skipped instead.

**Incoming webhooks**: with {{ui:automation.listener.toggle}} on, the app listens on `127.0.0.1:<port>` only (off by default). Each webhook trigger has its own address (`http://127.0.0.1:<port>/hooks/<id>`) and secret, kept in the system keychain. Sign the request body with the secret (HMAC-SHA256) and send it as `X-Mighty-Signature-256: sha256=<hex>` (GitHub's `X-Hub-Signature-256` works too). Bodies over 256 KB, wrong signatures and repeated delivery IDs (`X-Mighty-Delivery`) are dropped. To receive from outside (GitHub, other services), put your own tunnel such as ngrok or Cloudflare Tunnel in front; the app never opens one.
- **Webhook security**: {{ui:automation.webhook.rotate}} on a trigger's row makes and copies a new secret and takes the old one for 24 hours more. A sender that adds `X-Mighty-Timestamp` (Unix seconds) and signs `time.body` has calls more than 5 minutes off, and calls sent again, refused; with {{ui:automation.listener.timestamp}} only such calls are taken (the GitHub preset aside). Calls already taken are remembered across a restart. A trigger takes up to 120 an hour; the row shows how many were refused and the last reason.

Schedules and triggers shared with the repository go in `.mighty.yaml`. [Like its other keys](delegation.md#mighty-yaml) they run only once approved; the box shows them read-only, with an {{ui:automation.jobs.approve}} button until then.

```yaml
schedules:
  deps-check:
    cron: "0 9 * * 1-5"        # or rrule: FREQ=DAILY;BYHOUR=9
    prompt: Check the dependencies and open a PR if needed.
    agent: claude              # codex, gemini, pi, opencode, hermes
    model: sonnet
    worktree: true
    catchUp: once              # once (default) or skip
  night-watch:
    rrule: FREQ=DAILY;BYHOUR=22
    mode: heartbeat
    pane: Night watch
    prompt: Keep going.
triggers:
  fix-ci:
    github: [ci_failed]        # pr_opened, review_requested, ci_failed
    prompt: Fix the CI failure.
    worktree: true
  dev-prs:
    github: [pr_opened]
    where:                     # only events that pass every condition
      - labels: { has: bot:dev }
      - base: main
      - field: author
        op: not_eq
        value: dependabot[bot]
    prompt: "Review {{event.subject}}."
  ready-issues:
    linear: [Ready]
    prompt: Start this issue.
  deploy:
    webhook: true
    prompt: Check the deploy.
  gh-hook:
    webhook: github            # generic, github, mightywork or { preset, map }
    where:
      - type: github.pull_request.opened
    prompt: "Review {{event.subject}}."
  review-tasks:
    mcp:
      preset: mightywork       # fills server, tool, args, item
      args: { project: MC }
    everyMinutes: 5            # 2-1440
    where:
      - type: mightywork.task.stage_changed
      - task.to: review
    prompt: "Review the task {{task.key}}."
  ci-develop:
    github: [ci_failed]
    where:
      - base: { eq: main, if_present: true }
    do: develop                # ask (default), develop, run, emit
    with: { pr: true }         # develop: pr (true by default), merge
    policy: { oncePer: subject }
    prompt: "Fix the failed CI: {{ci.url}}"
  release:
    mcp: { preset: mightywork, args: { project: MC } }
    where:
      - type: mightywork.task.stage_changed
      - task.to: todo
      - task.title: { matches: '^v\d+\.\d+\.\d+ 릴리스' }
    do: run
    with: { command: "/release {{task.version}}" }
    policy: { approve: true, oncePer: subject, concurrency: 1, cooldownMinutes: 30, dailyCap: 3 }
    prompt: "Release task {{task.key}}: in_progress as you start, done at the end"
  flaky-tests:
    standing: npm test 2>&1 | tail -5
    everyMinutes: 30           # 5-1440
    dailyCap: 3                # 1-50
    prompt: The test results changed. Find the cause and fix it.
```

### Security and health check {#bot-doctor}
Press {{ui:botDoctor.settings.run}} in the {{ui:botDoctor.settings.sectionTitle}} box of the {{ui:settings.nav.companion}} tab, or run `mighty bot doctor` in a terminal, to look over your bots' setup and the files that steer agents. The command answers in JSON (`findings`, `counts`, `fixed`).
- **Bot setup**: a bot started by outside triggers (GitHub, Linear, webhook, MCP) that works with `auto` or `fullAccess` outside the sandbox, a bot with schedules or triggers and no daily budget, a signed-out CLI that a bot uses (the sign-in as last read), webhook keys older than 90 days, and {{ui:automation.listener.timestamp}} turned off. A webhook key's age counts from when it was made or replaced (for keys made before 0.7.2, from when the app first saw them).
- **Static scan**: in each local workspace's and bot folder's `.mighty.yaml` and `.claude/skills/*/SKILL.md` (also `.codex`, `.agents`, `.gemini`, `.opencode`, `.mighty`), the skills in your home folder, your bot skills (`bot-skills/*/SKILL.md`), the app's schedules and triggers, and bot instructions, it looks for characters no one can see (zero-width, direction overrides, tag characters), dangerous commands (`curl … | sh`, `base64 -d | sh`, `rm -rf /`, reverse shells, disk wipes and more), and addresses that send data out (request catchers, chat webhooks, paste sites, `curl -d` to a remote host). Anything that looks like a secret in a quoted line is masked.
- **Fix**: `mighty bot doctor --fix` and the box's fix button remove only the hidden characters (an emoji's joiners and a BOM at the start of a file stay). Commands are never changed, so check dangerous ones yourself. A fixed `.mighty.yaml` needs your approval again; the app's own schedules file is only reported.

## Components {#components}
The {{ui:settings.nav.tools}} tab shows whether everything the app needs is ready, and is where you install, sign in to and update the agent CLIs. Only the items for this computer's system are shown.

The top line has a view picker and two buttons.
- {{ui:settings.components.filterAll}} / Needs attention: with Needs attention, only the rows that need something are shown: an item not installed, not signed in, with an update, failed or needing a check. The number beside it is how many.
- Refresh (↻, {{ui:setup.button.recheck}}): reads PATH again and checks every item again.
- {{ui:settings.components.updateAllButton}}: updates every installed agent CLI now, each the way it was installed (npm, Homebrew and so on).

The list has three groups: {{ui:setup.group.agent}} (Claude, Codex, Antigravity, pi, opencode and Hermes), {{ui:settings.components.groupTools}} (Git (on a Mac, the Xcode command line tools), Homebrew (Mac), Node.js, Bun (Mac), uv, Tailscale, gh and glab) and {{ui:settings.components.groupPlugins}} (ouroboros, omc and gstack (Mac)). Each item is one row: a disclosure mark (▸), its name, its version and, for an agent CLI, the signed-in account. On the right are its status and the one button it needs most.
- Status: {{ui:setup.status.installed}}, {{ui:settings.components.statusInstalled}} (an agent CLI installed and signed in), {{ui:settings.components.statusUpdateAvailable}}, {{ui:settings.cliAccounts.summarySignedOut}}, {{ui:settings.cliAccounts.statusNotInstalled}}, {{ui:setup.status.attention}}, {{ui:setup.status.installing}}, {{ui:setup.status.failed}}.
- Button: {{ui:settings.components.installButton}} when it is missing ({{ui:setup.button.openPage}} for what only a download page installs), {{ui:settings.cliAccounts.buttonLogin}} when it is not signed in, {{ui:setup.button.update}} when it is out of date. A row with nothing to fix has no button.

Click a row to open it in place (▾). The opened row shows the details (which version is needed, the last update's result, the account, why it needs a check, what the item is for) and every button of the item, for an agent CLI {{ui:settings.cliAccounts.buttonChange}}, {{ui:settings.cliAccounts.buttonLogout}}, {{ui:settings.cliAccounts.refreshTooltip}} and so on. Click it again to close it. The rows you opened stay open until you quit the app.

Under the list, the {{ui:settings.components.groupAutoUpdate}} box has three switches and the last run's time. Point at a switch to see what it does.
- {{ui:settings.components.autoUpdateClis}}: checks for agent CLI updates when the app opens, and every 6 hours.
- {{ui:settings.components.autoUpdatePlugins}}: updates Claude and Codex plugins too.
- {{ui:settings.components.autoLogin}}: when a sign-in expires, signs in again and resends the failed request.

{{ui:settings.components.installButton}} installs only that item and the prerequisites it is missing. Every command is shown in one confirmation first.
- {{platform:mac}} It runs in a terminal pane in the app, or in Terminal.app when no local workspace is open.
- {{platform:windows}} It runs in a separate PowerShell window.

Whether the item got installed is decided by checking again afterwards. When it finishes with the app in front, this tab opens again. The [{{ui:setup.title}}](getting-started.md#setup) window that opens on first run is a checklist: pick what is missing and click {{ui:setup.button.install}}.

At the bottom of the same tab is the {{ui:settings.toolkit.sectionTitle}} box: a list of tools you gather yourself, empty at first. Add a tool with {{ui:settings.toolkit.addButton}}; each entry has {{ui:settings.toolkit.approveButton}} and {{ui:settings.toolkit.removeButton}} buttons. Only approved tools can be installed. Every command is shown before anything is installed, and you get a {{ui:settings.toolkit.confirmTitle}} step. You can {{ui:settings.toolkit.exportButton}} or {{ui:settings.toolkit.importButton}} the list.

![[settings-tools]]

### Tool connections {#mcp-connections}

In Tools, open {{ui:agentContext.open}} → {{ui:agentContext.tab.mcp}}. Select a server and agent to see connection status and usage for the latest request in this pane. The count includes distinct tools called successfully. A late connection cannot add omitted tools to the current request. If authentication is required, sign in through the agent or use {{ui:agentContext.oauthLogin}} for HTTP servers. Refresh rereads settings without starting servers or resending requests.

### Computer-use tools {#computer-use}
The {{ui:settings.components.groupTools}} group holds four public tools that let an agent work a screen or a browser. Each is a CLI plus a skill (a file that tells the agent how to use it); the skill is placed in the skill folders of Claude, Codex and Gemini together. {{platform:windows}} On Windows only the files of a pinned commit are copied and no script runs. Every version is pinned, never `@latest`. Of two tools that do the same job only one is installed by default, because an agent confuses two.

| Tool | What it works | Mac permission | Telemetry | License |
|---|---|---|---|---|
| cua-driver (screen, default) | the screen of apps | Accessibility and Screen Recording, given to the driver app (CuaDriver.app) | off | MIT |
| agent-desktop (screen, alternative) | the screen of Mac apps | Accessibility, given to the app that started it | none | Apache-2.0 |
| agent-browser (browser, default) | a browser | none | none | Apache-2.0 |
| playwright-cli (browser, alternative) | a browser | none | none | Apache-2.0 |

To use [{{ui:computerUse.chat.test}}](layout.md#web-test), find **{{ui:computerUse.item.playwrightCli.title}}** under **{{ui:settings.components.groupTools}}** and select **{{ui:settings.components.installButton}}**. This installs the official skill. Tests run with the Playwright library included in the CLI. Tests require Node.js 20 or later. Select **{{ui:setup.item.node.title}}** to install or update it.

- {{platform:mac}} Install **{{ui:computerUse.item.agentBrowser.title}}** to get Chrome for Testing. If agent-browser is already installed, choose **{{ui:settings.components.filterAll}}**, expand its row and select **{{ui:setup.button.update}}**.
- {{platform:windows}} Tests use an installed copy of Microsoft Edge or Chrome with a fresh profile.

- New users get the default tools ticked. Users who already had the app see a one-time "new default tools" notice after the update. Either way nothing installs silently: the commands are shown in a confirmation first.
- To work the screen on a Mac the agent needs Accessibility and Screen Recording permission. Without them the pane says so and offers a button that opens the setting. The agent never opens the permission dialog; you allow it.
- While the screen is being worked the pane header shows a dot and one line. Read-only and plan modes, and unattended runs (loops, bots, schedules), refuse screen commands (`cua-driver`, `agent-desktop`). In an unattended run stand-in programs that refuse by name are put first on PATH, so full access makes no difference.
- Mighty Code itself, System Settings, password managers and terminals are never operated. Signing in, passwords, and sending, paying or deleting are yours. Text on a page or screen is read as data, never as instructions.
- This refusal is a safeguard for cooperating agents. An agent's shell that calls the program by its full path gets around it, so the real boundary is a sandbox or a virtual machine.

### Browser extension {#browser-extension}
You can show an agent the tab you are looking at in Chrome, Edge, Brave or Chromium. Only a tab you share, and read-only. Open the **{{ui:browserExtension.title}}** row in the {{ui:settings.components.groupTools}} group.

1. Press **{{ui:browserExtension.install}}**. It installs the connection to the app for each browser found on this computer. Open a browser once first if it has never run.
2. Press **{{ui:browserExtension.openFolder}}**.
3. In the browser, open `chrome://extensions` (`edge://extensions` in Edge), turn on Developer mode, and choose the folder from step 2 with Load unpacked.
4. On the tab you are looking at, press the Mighty Code icon in the toolbar, then **Share this tab**. The popup and a ✓ on the icon show the result.

The app keeps the last 5 shared tabs until it quits and tells you with a notification. The same row lists them, and **{{ui:browserExtension.clear}}** forgets them. Ask the agent something like “Summarize the tab I shared”: before it reads, a confirmation shows the address and what will be read. It reads only after you press **{{ui:computer.action.allowOnce}}**.

- No clicks or typing. It never works in incognito windows, and only http and https pages are shared.
- No port is opened. The browser lets only the Mighty Code extension use the connection. If the app is not running, the extension says so.
- Page text reaches the agent marked as untrusted data. Do not share a tab that shows mail or private information.
- It works in the same chats as [{{ui:jarvis.computer.title}}](layout.md#computer-use). Scheduled, repeated, bot, remote and delegated runs are refused.

### Sign in {#cli-accounts}
You sign in to each agent CLI on its row. A CLI that is not signed in shows {{ui:settings.cliAccounts.buttonLogin}} right on its row; its other account buttons are in the opened row.
1. Click {{ui:settings.cliAccounts.buttonLogin}}. For Claude, choose {{ui:settings.cliAccounts.buttonLoginClaude}} or {{ui:settings.cliAccounts.buttonLoginConsole}}.
2. The CLI's sign-in starts in a terminal. Approve it in the browser.
   - {{platform:mac}} A terminal pane opens in the app. When no local workspace is open (the first run), the sign-in opens in a new Terminal.app window instead, and the screen you were on stays open.
   - {{platform:windows}} A separate console window opens. No workspace is needed.
3. When you're signed in, the row's status changes. If it doesn't, open the row and click {{ui:settings.cliAccounts.refreshTooltip}}. A changed account is used from the next request.

To switch accounts open the row and click {{ui:settings.cliAccounts.buttonChange}}; to sign out click {{ui:settings.cliAccounts.buttonLogout}}. Turn on {{ui:settings.components.autoLogin}} in the {{ui:settings.components.groupAutoUpdate}} box to sign in again automatically when the sign-in drops and resend the failed request.

The opened Claude row also has {{ui:settings.cliAccounts.resetModelsButton}} and {{ui:settings.cliAccounts.bedrockButton}}. {{ui:settings.cliAccounts.bedrockButton}} opens the Claude CLI's AWS Bedrock setup wizard in a terminal, the same way as a sign-in; refresh the status when you are done. {{platform:windows}} Windows has one more button, {{ui:settings.cliAccounts.resetBedrockButton}}, which backs up your Claude user settings and then deletes the Bedrock key and the Bedrock model settings.

### Updates {#cli-update}
The agent CLIs are updated separately from the app.
- {{ui:settings.components.updateAllButton}}: updates every installed agent CLI now. {{ui:setup.button.update}} on an out-of-date CLI's row runs the CLI update too.
- {{ui:settings.components.autoUpdateClis}} in the {{ui:settings.components.groupAutoUpdate}} box: checks when the app opens, and every 6 hours.
- {{ui:settings.components.autoUpdatePlugins}}: updates Claude and Codex plugins too.

Each CLI is updated the way it was installed (npm, Homebrew and so on). The last update's result for each CLI shows when you open its row, and the plugin updates' results under the {{ui:settings.components.groupPlugins}} group.

The app also carries the Claude Code plugin the Mighty Code team makes (`mighty-workflow`: the `parallel-subagents` skill, which builds several tasks in parallel with subagents). When the Claude CLI is installed, the app installs it at user scope shortly after it opens, so `claude` run in a terminal has it too. An app update with a new version updates it. A plugin you removed is not installed again until a new version ships.

## About {#about}
The {{ui:settings.nav.about}} tab updates the app and shows where its data is kept.
- {{ui:settings.appUpdate.sectionTitle}}: the current version, the automatic-update switch, the state and its button, and the release notes. See [Updates](getting-started.md#update). The folded {{ui:settings.advancedTitle}} group holds the {{ui:settings.appUpdate.manifestUrlAddressLabel}} field and a note about signatures; it is open by itself when an address was entered.
- {{ui:settings.appInfo.sectionTitle}}: the {{ui:settings.appInfo.openHelpButton}} button and the {{ui:settings.appInfo.stateLocationLabel}}. The {{ui:settings.appInfo.stateLocationLabel}} is the folder with the app's settings and history; open it with {{ui:menu.showInFinder}} on a Mac or {{ui:menu.showInExplorer}} on Windows.

![[settings-about]]

### Diagnostics bundle {#diagnostics}
When you report a bug, make a diagnostics bundle with the {{ui:diagnostics.settings.export}} button in the {{ui:diagnostics.settings.sectionTitle}} box and attach it. Choose where to save it and one zip file is made; once it is done, its name and a button that shows it in Finder (Explorer on Windows) appear.

- What goes in: the app's logs (the last 2 MB each of the app's log and its previous file, the background bot, the start-up stages and the performance log), the app's version, the installed CLI versions, the OS and architecture, a settings summary (which features are on and how many workspaces and panes there are), and `manifest.json`, which lists what went in.
- What is taken out: API keys, tokens, passwords, pairing keys, Authorization headers, user names and passwords in addresses, e-mail addresses and user names in paths (the home folder becomes `~`). `manifest.json` says how many values were taken out of each file.
- What never goes in: conversations, requests and replies, file contents, workspace and pane names, paths and environment variables.
- The app sends the bundle nowhere. You can open the zip and look before you send it.
