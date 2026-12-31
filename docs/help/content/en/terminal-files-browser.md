---
title: Terminal and files panes
order: 8
section: terminal-files-browser
---
You can keep terminal and files panes open next to your agent panes.

## Terminal pane {#terminal}
A real terminal that opens in the workspace folder.
1. Use {{ui:menu.addTerminalPane}} ({{kbd:⌘T}}), or {{ui:workspace.addPane}} → {{ui:workspace.newTerminal}}.
2. Type commands as usual.

When the workspace already has a terminal pane, a new terminal opens as a tab there instead of splitting the screen again.

If the shell exits, click {{ui:terminal.restart}}. Earlier command history is under {{ui:pane.menu.terminalHistory}} in the pane header's … menu, and under {{ui:terminal.history.title}} when you right-click the pane header. Terminals are not reopened after the app quits.

![[terminal-pane]]

### Reopening a Codex conversation {#terminal-codex-resume}
On the Mac, if you quit the app while the Codex CLI (0.176.0 or later) runs in a terminal pane, the pane reopens the same Codex conversation the next time you open the app. Once the new shell starts, the app types `codex resume <conversation ID>` into the pane.
- Only a pane Codex told about after it saved the conversation is reopened. If you ended Codex with `/quit` or ended the shell, nothing is reopened.
- It runs only when the Codex executable is the same file as before. If an update replaced the file, or the executable is in the project folder or in a folder anyone can write to, it does not run.
- SSH panes, agent terminals and Windows do not reopen conversations. When the app keeps work running after it closes and the shell is still alive, Codex is still there too, so nothing is typed.

In terminals with a slow round trip, such as SSH machines, predictive typing can show what you type faintly before its echo. See [Terminal in Settings](settings.md#terminal).

### Notifications and the bell {#terminal-signals}
When a program in a terminal pane, or a CLI the app does not read, sends a notification or rings the bell, its pane is marked. Notifications come as OSC 9 (`printf '\e]9;Build done\a'`), OSC 777 (`notify;title;body`) and OSC 99 (kitty's, title and body only). The `9;4;…` progress report is not a notification. The text shows without control characters, up to 200 characters, and a pane takes at most one a second.
- While you look at another pane or the app is in the background, the pane's sidebar row and tab get a dot and its border is highlighted. A notification also sends an OS notification; the bell only marks the pane.
- An agent pane waiting for an approval or an answer, and a worktree whose setup failed, are marked the same way. {{ui:phone.dashboard.title}} shows how many panes are waiting; click it to go there.
- Press {{kbd:⇧⌘U}} (Windows: {{kbd:Ctrl+Shift+U}}) to go to the pane that asked most recently. Press it again for the next one. {{ui:attention.next}} in the menu bar's {{ui:menu.workspace}} menu does the same.
- Looking at the pane clears the mark. The pane you are looking at gets neither a mark nor an OS notification.
- To stop them, turn off {{ui:terminalNotifications.toggle}} in [Settings](settings.md#companion).

### Open ports and pull requests {#pane-ports}
Every 10 seconds the TCP ports opened by a pane's shell, agent and run actions, and anything running under them, are read and shown in its sidebar row and on its worktree bar. Only the current workspace's panes are read, while the app's window is showing. Click a port on the worktree bar to open `localhost` in the browser.

A worktree pane also shows its branch's pull request: its number, state (open, draft, merged, closed) and checks (passed, failed, running). It is read again every 2 minutes; click it to open the pull request. When the sidebar is narrow, the ports and pull request show as icons only.

### Agent terminals {#agent-terminal}
When Claude or Codex runs a command you should see (a dev server, a sign-in and so on), a terminal pane of its own opens by itself. You can type into the running command.
- Place: it opens as a tab where the workspace already has a terminal pane, or to the right of the agent pane when there is none.
- The pane you are typing in and the screen you are on stay as they are. When it opens behind another tab, its tab shows that a command is running.
- A pane that opened by itself closes about 5 seconds after its last command ends, or about 30 seconds while the agent is still working. It does not close while you are using it.
- The output is kept. Reopen it with {{ui:agentTerminal.terminalPane.open}} in the agent pane's header; a pane you open this way does not close by itself.
- If you close the pane yourself, the command keeps running until the app quits.

## Files pane {#files}
A read-only pane for browsing the workspace's files. It never changes them.
1. Use {{ui:menu.showFiles}} ({{kbd:⇧⌘E}}) or the folder button in the workspace header.
2. Pick a file in the list on the left. Find names with {{ui:files.tree.filter}}, and move with the arrow keys and {{kbd:Return}}.
3. Read it on the right.

| File | How it shows |
|---|---|
| Source and text | Line numbers and highlighting. Only the first 1 MB of a large file is shown. |
| Markdown | Switch between {{ui:files.markdown.rendered}} and {{ui:files.markdown.source}}. A file over 128 KB is shown as source. |
| HTML | Switch between {{ui:files.markdown.rendered}}, drawn as a page, and {{ui:files.markdown.source}}. |
| Pictures and PDF | {{ui:files.image.fit}}, {{ui:files.image.actualSize}}, {{ui:files.image.zoomIn}}, {{ui:files.image.zoomOut}}. Only the first page of a PDF is shown. A picture over 50 MB is not previewed, and one over 100 megapixels is shown fitted only. |
| Videos | Play MP4, M4V, MOV and WebM files and move to any point. A video that cannot be played here opens in its default app. |
| Anything else | A click opens it straight in its default app. Choosing it with the arrow keys does not: use {{ui:reference.openExternal}} or {{ui:menu.showInFinder}}. A file that may run code is not opened. |

Files outside the workspace are not shown. If files changed, click {{ui:files.tree.refresh}}.

![[files-pane]]

### Open in an editor {#open-in-editor}
To change a file, open it in the editor you use. Where the line is known, the editor goes straight to it.
- Files pane: the {{ui:editor.open}} button in the preview's header, and the menu you get by right-clicking a file or folder in the list ({{ui:editor.openFolder}}).
- Conversation and Mighty flow: {{kbd:⌘}}-click (Windows: {{kbd:Ctrl}}-click) a file name to open it at its line in the editor instead of the preview. The button in the preview's header and on each row of a result's file list do the same.
- Changes: in [reviewing a request's changes](agent-pane.md#request-changes) and in a worktree pane's changes, right-click a line to open the file at that line; the button opens the selected file.
- The worktree pane bar's menu and the [review queue](layout.md#review) open the worktree's folder.

Choose the editor with {{ui:settings.editor.label}} in [Settings](settings.md#agents). Auto uses the first one found of VS Code, Cursor, Zed, the JetBrains IDEs (IntelliJ IDEA, WebStorm, PyCharm and the rest) and Sublime Text. Commands on your login shell's PATH (`code`, `cursor`, `zed`, `idea`, `subl`) come first; then, on the Mac, the command inside the app in your Applications folder, and on Windows the program in its usual install folder. {{ui:settings.editor.system}} opens the file in its default app, without the line, and never opens a file that runs code. A path outside the workspace or worktree is not opened.

## Web links {#web-links}
A web link in a reply, and a page an agent opens, open in your default browser.

## Live preview {#live-preview}
The globe in an agent pane's header ({{ui:preview.button.name}}) finds the dev servers listening in this workspace. It asks each port of the {{ui:preview.menu.main}} and of each worktree pane's port block, and each address the run actions running there found, and keeps only web servers. Pick one and it opens in the preview of the pane it belongs to; with several panes, open all opens one per pane.

1. Each preview opens in a separate window with a fresh profile. On Mac, Mighty Code looks for Chrome for Testing first. On Windows it looks for Chrome first. Both then try Edge, Chromium and Brave in that order. To get Chrome for Testing on Mac, install agent-browser in [Settings → Components](settings.md#computer-use). If you already have agent-browser, run `agent-browser install`. If no supported browser is available, selecting a server address opens your default browser without element picking.
2. A pane with an open preview gets a strip over its composer. Press {{ui:preview.strip.pick}} and click an element in the preview window: its tag, a unique selector, its main styles, some of its text and any React, Vue, Svelte or Angular component hints are attached to the composer, and the app comes back to that pane. Add something like "tighten this button's spacing" and send.
3. {{ui:preview.strip.shotPage}} attaches what the preview shows; once you picked an element, just that element. The console errors and failed requests buttons attach the page's errors since it last loaded in one press (they are off when there are none).
4. {{ui:preview.strip.close}}, or closing the preview window, ends it. When the last preview closes, that browser ends and its profile is removed.

> [!note]
> The preview opens only addresses on `localhost`, `127.0.0.1` or `::1` within that pane's port block or a run action's address. A page that tries to go elsewhere is stopped and the strip says so. A port the pane's programs listen on outside the block is listed in the menu but not opened; start the server on `MIGHTY_PORT` to open it. The previewed page opens in a program other than the app, so it cannot reach the app. SSH and remote workspaces have no preview yet.
