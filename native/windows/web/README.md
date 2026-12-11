# The desktop page

The desktop app's front end as one React page, drawn by the Rust + Tauri host (`native/tauri`, `src-tauri/src/main.rs`) in the
system webview on both systems (WebView2 on Windows, WKWebView on the Mac). The folder keeps its old place under `native/windows/`
from when the page started as the Windows app's front end (plan: `.omc/plans/windows-web-ui-migration.md`); the C# WinUI app that
hosted it then was removed in MC-125.

Vite + React 19 + TypeScript (strict), no UI library. Strings come from the repo's `locales/*.json` and colours and
metrics from `native/contracts/fixtures/design-tokens.json`, both imported where they live (aliases `@locales`, `@tokens`).

## Build

```
npm ci
npm run build -- --mode tauri   # → dist-tauri/, relative asset paths: what the app ships
npm run build        # → dist/, the build without tauri mode, which no app ships
npm run typecheck
npm test             # vitest: store and deltas, bridge, locale, tokens, conversation (Markdown, references, questionnaire, windowing, views), composer (keys, slash palette, attachments, menus, clock), cards (question steps, card keyboard, the cards push), mighty (graph vectors, layout rules, run sharing, render cost), shell (layout geometry, search, shortcuts, chosen pane, dialogs, panel sizes), panes (files tree keys and source spans, terminal keys and output, browser slot bounds, slim kinds), native (views, node placement and controls, text setting)
```

The app's build runs the page's build itself: `npm run tauri build` in `native/tauri` runs `npm run build -- --mode tauri` here
first (`tauri.conf.json`'s `beforeBuildCommand`) and builds `dist-tauri/` into the exe (`frontendDist`); `npm run tauri dev` serves
the page with Vite at `http://localhost:5173` (`--mode tauri`) instead. The release scripts (`scripts/build-tauri-macos.sh`,
`scripts/build-tauri-windows.ps1`) run `npm ci` here before it. In tauri mode the page talks to the host through Tauri's IPC
(`src/bridge/tauriPort.ts`), and the build's content security policy lets it (`vite.config.ts`).

Building needs Node 22 (CI pins it with actions/setup-node).

## Run in the app

The app's one window shows this page; there is no other front end. How to build and start the app, and its command line, are in
`native/tauri/README.md`.

## Smoke, perf and CI

- Smoke: `MightyCode --smoke-test --smoke-exit --profile <folder>` checks the page and the host together
  (`native/tauri/src-tauri/src/smoke.rs` and its `smoke_*.rs` steps: the frame, terminals where the page draws them, the files
  pane and the reference bubble, history and resume, Settings and native dialogs, and with the stand-in CLI the composer, the
  cards and the Mighty diagram) and writes `smoke-result.json`. `native/tauri/scripts/smoke.ps1` seeds a demo profile and runs
  it (details in `native/tauri/README.md` § Smoke).
- Perf: `powershell -File scripts/perf-scenario.ps1 -Executable <exe> [-State <folder>] [-Runs N]` runs the app's
  `--perf-scenario` (`native/tauri/src-tauri/src/perf.rs`) and measures the page: each
  op (tab clicks, the Default | Mighty switch, the add-pane menu and tab close, typing into the composer during a streamed
  answer) is timed in the page with `performance.now()` until the animation frame after the DOM shows the result; each phase
  keeps the host's stall probe and adds `pageLongTasks` (PerformanceObserver 'longtask': count, sum, max, over 100/250 ms).
  Each run's `perf-result.json` and `perf.log` go to `release/perf/`.
  MC-299: `.github/workflows/perf.yml` runs it on GitHub's Mac and Windows runners (idle, memory, bigState, pushVolume:
  `docs/performance.md`), and `src/app/longTasks.ts` reports the page's long tasks to the host's everyday perf.log line.
- CI (`.github/workflows/native-tauri.yml`): `npm ci`, `npm run typecheck` and `npm test` here before the app's build, then the
  smoke on Windows and the Mac, its result and logs kept as the `tauri-smoke-<os>` artifact.

## Develop

`npm run dev` serves the page in a browser with a stand-in host (`src/bridge/devHost.ts`) and fixture panes.

## Layout

- `src/bridge/` — the host protocol (`protocol.ts`; the host's side is `native/tauri/src-tauri/src/host.rs`: calls arrive through
  the `host_post` command, results and pushes leave on the `host-message` event, `tauriPort.ts`) and the call/push client.
  `devHost.ts` is the stand-in host of `npm run dev`.
- `src/store/` — wire models (`models.ts`, the state as the host writes it, mighty-core's models), the pure state reducer and the
  pane deltas (`delta.ts`: a pane's changed fields, and its `logs` / `graphRuns` as dropped, prepended, replaced and added records
  by id; `native/tauri/src-tauri/src/delta.rs` is the host's half). A pane's `logs` is a window of its last entries, `logsBefore`
  the older ones the host keeps; the conversation asks `extendLogWindow` as it scrolls up (MC-329).
- `src/conversation/` — the agent pane's conversation: Markdown (`markdown.ts`, the old WinUI transcript's subset and limits, no
  dependency), file references and questionnaires (ported from the C# Core), the windowed list (`virtual.ts`, `Conversation.tsx`). A file
  named in a conversation, a diagram block or a timeline row (`referenceClick.ts`) opens in the pane's reference bubble
  (`src/pane/ReferenceBubble.tsx`, sizing rules ported in `src/pane/reference.ts`), drawn with the files pane's preview. Host
  methods it calls: `openUrl` (`methods.rs`), `imageBase` and `activityOutput` (`page_logs.rs`, MC-330), `referencePreview`, `referenceOpen`, `referenceReveal`,
  `referenceSize` (`files.rs`), and `openInEditor` (⌘-click, Ctrl+click on Windows, or the bubble's button: the external editor at the
  line; `editor.rs`); the host files named here and below are under `native/tauri/src-tauri/src/`. A reply's closed `sh`/`bash`/`zsh`/`shell`/`console`/`ps1`/`powershell`/`pwsh` block gets a Run
  link (`shellBlocks.ts`, `ShellBlock.tsx`): `shellBlockRun` / `shellBlockStop` (`terminal.rs`) run it in the
  agent's terminal pane, and the pane's `shellRuns` field carries its state and output back. The provider marks come from
  `mobile/src/lib/provider-marks.ts` (alias `@mobile`).
- `src/composer/` — the agent pane's composer and header figures. The draft is mirrored into the host's pane view of the pane
  (`panes.rs`, `composer.rs`, over mighty-composer), so send, queue, stop, block reasons, attachments, the pills' menus, run
  settings and session info are the host's rules; the host pushes a `composer` state per pane when it changes. Pure parts here:
  Enter rules (`keys.ts`), slash palette ranking and keys (`slash.ts`, the same rules as mighty-composer's `slash`), attachment
  limits, the header clock. Host methods: `composerState`,
  `updateDraft`, `send`, `stop`, `queueRemove`, `queueRunNow` (`{paneId, itemId, agent?}`: 바로 실행 on one row, with the row's agent pick), `setBusySend` (`{paneId, agent}`: 실행 중 보내기, null for the queue), `installCli`, `pickAttachments`, `addAttachments`,
  `removeAttachment`, `dismissAttachmentError`, `attachmentPreview`, `slashCommands`, `slashAction`, `composerMenu`,
  `composerMenuChoose`, `toggleFast`, `runSettings`, `applyRunSettings`, `sessionInfo`, `newConversation`.
  `send` takes `{paneId, text, second, attachments, clientId?}` and answers `{accepted, outcome, entryId?, runId?, clientId?, draft,
  state}` (mighty-composer's `pending`, docs/interaction.md "보내기 응답"). The draft is written with `updateDraft` once
  typing rests 300 ms; Enter drops that write, empties the editor and adds the request to the store's `pending` before calling
  `send` (natural submit B1, `src/pending/`).
- `src/pending/` — natural submit on the page: the pending display rule and the submit answer (`display.ts`, checked against
  `native/contracts/fixtures/pending.json`), `usePending` / `<Pending>` (the one loading mark every wait shows; it replaced
  `.spinner` and `.card-spinner`), the sent requests the conversation and the three Mighty views draw with 전송 중 until the
  host's blocks replace them (`requests.ts`), and where each view moves on an own send (`submitScroll.ts`, `scrollTargets`).
- `src/cards/` — the cards over the composer (spec §4) and the status line in it (§5): next actions, plan history, background
  work, the waiting tool permission / question / plan (Markdown by `src/conversation`), the Antigravity card and the sign-in
  card. The host works them out from the same pane view (`panes.rs`, mighty-composer's `cards`) and pushes
  `{kind:'cards', paneId, cards}` when they change; every answer goes through the host's method for it (`cards.rs`). Pure parts
  here: the question card's steps (`questionnaire.ts`) and the card keyboard (`keys.ts`). A next action's words come back from
  the host and reach the composer as the store's `fill`. Host methods: `cards`, `permissionAnswer`, `questionnaireAnswer`,
  `planAnswer`, `antigravityAnswer`, `loginAction`, `backgroundWork`, `nextActionFill`, `statusLineTrust`.
- `src/mighty/` — the Mighty views in place of the conversation when the pane is in Mighty mode (spec: `.omc/plans/mighty-spec.md`).
  The diagram is laid out here: `layout.ts` and `camera.ts` port MightyGraphLayout (as mighty-graph's `layout` and `camera` do), the camera, follow, zoom and wheel, dot grid and
  activity outline rules, `prefs.ts` the saved-size rules, checked against `native/contracts/graph-vectors.json` (alias `@contracts`).
  Each block's copy, the layout's inputs (waiting plan, answered plans, pictures, executions, result files, history), the timeline's
  groups and the pipeline's boards come from the host (`mighty.rs`, mighty-graph's `view::project`) as `{kind:'mighty'}`, only
  while the page shows the view, at most every 120 ms, blocks by id. `share.ts` keeps a streamed run's unchanged lists, so only the
  changed blocks draw (`data-renders` counts each block's draws); a block out of view draws its header alone, and a block's
  transcript is windowed as the conversation is. Blocks resize from any border (`resize.ts`, the ResizeEdgeRules) with the
  opposite corner pinned. The structure view's pan, wheel tracker, column follow and board navigation are ported in
  `structureMotion.ts`; a revealed structure card or an opened timeline row aims the diagram (`Aim` in `Diagram.tsx`). Host
  methods: `mightyVisible`, `mightySetPresentation`, `mightySaveSize`, `mightyExpand`, `mightyResultFiles`,
  `mightyLoadOlder`, `mightyImages`, `mightyTimelineFlip`, `mightyOpenDashboard`.
- `src/review/` — 검토 대기열 (the host's `review.rs`): the queue's model and its `{kind:'review'}` push (`queue.ts`), the panel
  opened from the sidebar's 검토 entry, ⇧⌘R and Ctrl+Shift+R (`ReviewPanel.tsx`), each item's actions through the existing methods
  (`paneWorktreeAction`, `childAction`, `reviewChanges`, `openInEditor`, `selectSession`, `reviewDismiss`, 요청 변경 검토).
- `src/shell/`, `src/layout/`, `src/dashboard/`, `src/dialogs/` — the frame (spec: `.omc/plans/shell-spec.md`): sidebar, banners,
  workspace header, status bar and usage popover, the layout of splits and tab groups (each group keeps the panes it has shown
  mounted, hidden behind the selected one, so a tab switch draws no pane again), the dashboard and the empty states, and the
  window's shortcuts (`shortcuts.ts`; the Mac's menu bar is the host's, `menu.rs`). Every word, count and order comes from the
  host as one model (`{kind:'shell'}`, mighty-core's `shell.rs`, pushed by `host.rs`); every action is a host method (`methods.rs`,
  `frame.rs`). A click shows its pane at once (the store's `chosen`) until the host's state follows. The
  dialogs of the window's flows (remove workspace, delegation, parent close, rename, resume) are pushed as `{kind:'dialog'}` and
  answered with `dialogAnswer` (`dialogs.rs`); the flow itself stays the host's. Ported here only for the drag preview and the scroll area:
  PaneLayout's drop zone, share bounds and minimums (`layout/geometry.ts`) and the sidebar search (`shell/filter.ts`). A tab
  moves on pointer events, not HTML5 drag-and-drop, whose OS drag found no drop target in the WebView2 the page was first hosted in
  (`layout/tabDrag.ts`: slack, target under the pointer, release docks, Esc / no target cancels). Host
  methods: `shellState`, `selectWorkspace`, `selectSession`, `activatePane`, `showDashboard`, `hideDashboard`, `toggleDisclosure`,
  `setSidebarWidth`, `setSidebarCollapsed`, `applyLayoutPreset`, `resizeSplit`, `resetSplit`, `dockSession`, `closeSession`,
  `renameSession`, `renameWorkspace`, `renameCheck`, `removeWorkspace`, `showInExplorer`, `openFiles`, `focusPane`, `childAction`,
  `addMenu`, `addPaneEntry`, `newPane`, `pickFolder`, `connectRemote`, `openSettings`, `openSetup`, `openHelp`, `setTheme`,
  `textSize`, `dismissError`, `dismissResource`, `restartForUpdate`, `postponeUpdate`, `usageRefresh`, `usageDirect`,
  `dialogAnswer`, `resumeRows`. A notification's click pushes `{kind:'select'}`.
- `src/panes/` — the panes that are not a conversation, under the slim bar with their kind in words (spec §4; the layout's pane slot activates on a press). The host side is `files.rs` (over mighty-files) and `terminal.rs` (over mighty-terminal). `files/`: the tree and the preview; folders, the filter and opened folders are the workspace's FilePaneTree, listings WorkspaceFiles.List under the workspace, previews FilePreviewLoader and SourceHighlighter (with their caps and notes); Markdown renders with `src/conversation`; pictures, SVG and a PDF's first page come as data URLs; up/down/left/right/Enter as the old WinUI tree. `terminal/`: xterm.js 6.0.0 and @xterm/addon-fit 0.11.0 as npm packages (MIT, `NOTICE.md`), loaded as their own chunk with the first terminal, where the page draws terminals (Windows; on the Mac a terminal pane is a native Ghostty view the host lays over the pane's slot, `surface.rs`, `surface_terminal.rs`, as the `host` push says); the shell's or agent terminal's lifecycle stays the host's (the PTY, flush, exit, restart), which pushes `{kind:'terminal'}` (output as base64 UTF-8, the footer when it changes); a remote workspace's shell keeps the conversation and composer. There is no browser pane: a web link (a reply's, an agent's) opens in the system's default browser (`openUrl`). A pane kind the page does not know (an older computer's browser pane, mirrored) shows its name under the slim bar over an empty body. Host methods: `terminalOpen`, `terminalMessage`, `terminalRestart`, `terminalHistory`, `filesState`, `filesToggle`, `filesReveal`, `filesFilter`, `filesSelect`, `filesRefresh`, `filesPreview`, `filesShowInExplorer`, `filesOpen`.
- `src/native/` — the host's native forms drawn by the page (`native.rs` over the mighty-native crate): Settings (its categories, the saved pane, each category's sections), the setup screen and its never-show box, the plugin browser, the style approval sheet and every dialog a flow shows (terminal history, model id, the settings, setup, styles, phone and screen-share confirmations, attachments, pictures, the plan document), and the companion popover. Each form is built on the host from mighty-native's controls (`ui`, `kit`: a small control tree in the shape of the old C# settings builders), and its reader (`reader`, the port of C#'s WebNativeReader) reads it as a node tree (text, switches, segmented pickers, pop-ups, fields, buttons, pull-down menus, grids and boxes with their token colours, pictures such as the pairing QR as data URLs) pushed as `{kind:'native', id, place, view}` when it changed; the page's input comes back to the same controls (`nativeAction`), so every rule stays the host's. Every popup is drawn in the popup standard (`.omc/plans/popup-standard.md`,
  numbers from `metrics.dialog`/`metrics.settings` as `--dialog-*`/`--settings-*`): one dialog (`src/dialogs/DialogShell.tsx`) for
  alerts (A, 400), form sheets (B, 360/460/560) and panels (C: ✕ in the header, dimmed with `dialog.closeBusy` and Esc refused
  while busy, a corner grip, the header's double-click fits the window, the last size kept per panel in the page's storage),
  used by the page's own sheets and by the host's dialogs, whose `chrome` (mighty-native's `view.rs`) names the kind,
  panel, icon, subtitle, header tools, footer status and actions; one popover (`src/shell/popover.ts`, `.popover`) for kind D.
  Settings rows the host marks (mighty-native's marks: `row`, `wideRow`, `settingsRow`, `loading`) take the one row pattern
  (name and caption at the left, the control at the right, 1px rules inset 16). The text setting comes as `{kind:'text'}` and sets `--text-scale`, the `--type-*` sizes and the families (`theme/text.ts`). The status bar's paw and agent capsule come in the frame's model (`companion`). Host methods: `nativeAction`, `nativeNav`, `nativeButton`, `nativeClose`, `nativeState`, `companionStatus`, `companionToggle`.
- `src/pane/` — one pane (header, conversation or Mighty, cards, composer). `src/i18n/`, `src/theme/` — strings and design tokens.
- `src/icons/` — the icons in the place of the Mac's SF Symbols: `lucide.ts` holds the Lucide icons the page draws (ISC, `native/licenses/lucide-LICENSE`, which the Mac build copies into `ThirdPartyLicenses`), generated by `scripts/lucide-icons.mjs` from an unpacked `lucide-static` package (not a dependency); `Icon.tsx` draws one at the Mac's point size. `src/assets/app-icon.png` is the app icon at 64 px for the sidebar's footer.
- Help pictures: `MightyCode --help-capture --smoke-exit --profile <empty dir> -language ko` (`native/tauri/src-tauri/src/help_capture.rs`). `VISUAL-PARITY.md` is the historical comparison of the page, as the C# app hosted it, with the Swift Mac app's pictures.

## Known gaps

What the page does not do yet, or does differently:

- Settings and other native forms: the generic node-tree renderer (`src/native/`) draws the control kinds mighty-native's
  reader writes; anything outside them is skipped or shown as a plain box, and layout is approximated.
- Structure view: a browser wheel event carries no trackpad gesture, so every wheel event is a step of the tracker; the
  column under the pointer and inner scroll views take the wheel by the browser's own rules.
- Timeline: an opened row aims the diagram when the diagram is shown next (the page keeps one Mighty view mounted).
