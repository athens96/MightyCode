# Agent Terminal and Web-Open Bridge

Every Claude and Codex agent pane in Mighty Code gets a dedicated terminal pane and a URL-opening flow through a per-pane bundled stdio MCP server. This document explains the routing rules, the run/read/stop cycle, URL opening, pane lifetime, permission handling, and the per-pane token rules.

> **0.5 note:** the type and test names below (`PaneMCPToolManifest`, `AgentProcessRegistry`, the `--filter` table) are the Swift 0.4 app's, removed in MC-125. In 0.5 the tools live in `native/tauri/crates/mighty-delegation/src/agent_io/` (`tools.rs`, `server.rs`) and the app side in `native/tauri/src-tauri/src/agent_io.rs`. 0.5.1 removed the in-app browser: `open_url` always opens the page in the default browser (see §3).

---

## 1. Routing: what goes to the terminal, what stays in Bash

The per-pane MCP server exposes exactly four tools under the name `mighty-terminal`:

| Tool | Purpose |
|------|---------|
| `run_in_terminal` | Run a command in the user's dedicated terminal pane where they can watch it live. Use for commands the user should see and for long-running processes such as dev servers, watchers and long builds. |
| `read_latest_output` | Read the output produced since the last read by a process started with `run_in_terminal`. |
| `stop` | Stop a process started with `run_in_terminal` with an escalating signal sequence (see §2). |
| `open_url` | Open an http or https URL in the user's default browser. |

The tool descriptions deliberately guide the agent: **short internal work** (grep, file reads, quick build or test checks) stays in the agent's built-in Bash tool and runs quietly. Only commands the user should observe, and long-running processes, go through `run_in_terminal`. The server also sends this instruction at `initialize` time, so it reaches the agent even before it reads any one tool's description. The same instruction (`PaneMCPToolManifest.webGuidance`) tells the agent that when the user asks it to show or open a web page, it opens the page with `open_url` — so the page opens in the user's default browser — and never with shell commands such as `open`, `xdg-open` or `osascript`.

The routing choice is made by the agent following the tool descriptions; the Mac app adds no extra approval surface beyond the agent's own permission mode (see §5).

---

## 2. The run / read / stop cycle

### Running a command

`run_in_terminal` launches the command in the agent pane's dedicated terminal pane, then waits until the process exits or a fixed **12 seconds** (`AgentTerminalRunner.initialWaitSeconds`) pass.

- If the process exits within 12 seconds, the response has `status: done`, the full captured output, and the exit code. No handle is needed for follow-up.
- If the process is still running after 12 seconds, the response has `status: running`, the output captured so far, no exit code, and a **handle** (a UUID string). The agent stores the handle and polls with `read_latest_output`.

The wait and the stop timers below all read an injectable clock, so the timer logic is tested with a fake clock. A few tests also run real PTY processes, and those take real time (the stubborn-process stop test takes about 8 seconds).

### Reading output

`read_latest_output(handle)` returns:

- `output` — combined process output and user-typed text captured since the last read for that handle, capped at **64 KB** (65,536 bytes, `AgentTerminalRunner.readChunkBytes`) per call. The cut never lands inside a UTF-8 character.
- `status` — `running` or `done`.
- `exitCode` — set once `status` is `done` and the process exited normally.
- `signal` — set once `status` is `done` and a signal ended the process instead.
- `outputDropped` — `true` if older bytes were evicted from the ring buffer since the caller's last read.
- `moreRemains` — `true` if more unread bytes follow; call again to continue reading.

Each call advances an internal read cursor so successive reads do not repeat the same bytes.

**Ring-buffer limit:** each process keeps the most recent **1 MB** (1,048,576 bytes, `PTYAgentTerminalPane.ringBufferMaxBytes`) of combined output and user-typed text. Bytes beyond that limit are evicted from the oldest end and `outputDropped` is set.

**User input** typed into the terminal pane does not get appended to the output buffer directly. It is written to the command's PTY, and the tty's own echo writes it back into that same PTY's output stream — the same path a real terminal uses — so it shows up in the next `read_latest_output` exactly as the terminal displayed it. Input the program hides (a password prompt with echo off) is never echoed, so it never appears in the agent's output either.

**Agent-facing cleanup:** the text handed back to the agent has ANSI/VT escape sequences (CSI, OSC, and other ESC-introduced sequences) stripped, CR LF normalized to LF, and a bare CR treated as a terminal treats it — the cursor returns to the line's start, the next text overwrites it and `ESC [ K` erases the rest — so a progress bar's redraws reach the agent as the line last read, not one line per redraw (`AgentTerminalOutputCleaner`). A line still being redrawn when a read ends is handed over as it stands; if a later read rewrites it, the new state follows on its own line. The tool output shown in the app (`ActivitySupport.clean`) resolves CRs the same way, since a text view draws nothing for a CR and the redraws would otherwise run together. This cleanup applies only to what the agent reads — the visible terminal pane and the raw per-handle buffers are untouched, so colours, cursor movement and progress bars still render normally on screen.

### Stopping a process

`stop(handle)` sends an escalating signal sequence to the command's process group:

1. **SIGINT** immediately.
2. **SIGTERM** after 3 seconds, if the process is still running.
3. **SIGKILL** after 5 more seconds, if the process is still running.

The result — the final output plus the exit code or, when a signal ended it, the signal — is reported within 10 seconds of the call, whatever the process does. The agent does not need to poll after calling `stop`.

---

## 3. Opening URLs

Since 0.5.1 there is no in-app browser. `open_url` opens the page in the user's default browser (the OS's handler) at once and answers `{"destination": "external", "url": …}` (`src-tauri/src/agent_io.rs` `open_url`). There is no choice card, no 30-second fallback, no remembered per-workspace choice and no "Open agent links" setting any more; the 0.4 settings `agentWebOpenChoices` and `browserEngineEnabled` are dropped when an old state file is read (`crates/mighty-core/src/model.rs`, `normalize.rs`).

**Accepted URLs:** absolute `http` and `https` URLs (including localhost) with a host, no userinfo and no control characters, 8,192 characters or fewer (`agent_io/tools.rs` `validate`). Everything else — `file:`, `javascript:`, `data:`, empty or over-long input — is rejected with an error and opens nothing.

---

## 4. Pane lifetime

### Terminal pane

One PTY-backed terminal pane is created for an agent pane on the **first use** of `run_in_terminal` and reused for every later command from the same agent pane. It joins the workspace's terminals as a tab, behind the one shown there, or opens to the right of the agent pane when the workspace has no terminal (MC-579). Either way it opens **without taking focus**: the pane in use, the tabs shown and the screen the person is on stay. The terminal uses the app's existing Ghostty-based terminal view, the same one manual terminal panes use.

**Typing:** the user can type into the terminal pane. Keystrokes go to the most recently launched command that is still running; if none is running, keystrokes are dropped. What is typed reaches the agent's `read_latest_output` through the tty's echo (see §2).

**Closing by itself (MC-579):** a pane that opened by itself closes once no command runs in it: 5 seconds later when the agent is done, 30 seconds later while it still works (its next command would open the pane again). It stays while the person uses it, and a pane the person opened (the header's terminal button, a code block's run) never closes by itself. Only the pane goes; the output stays.

**Closing:** closing the terminal pane leaves the running processes and the pane's scrollback alone — nothing is torn down. While the agent pane is still open, its header's terminal button, or the agent's next `run_in_terminal` command, reopens the same terminal pane with its history intact. A closed agent pane cannot be reopened; once it is closed, its processes keep running until the app quits and can only be reached by typing in its terminal pane (if that is still open).

### Process lifetime

Processes started through the terminal tool keep running after the terminal pane or the agent pane that started them is closed. They are stopped only when the app quits: `AgentProcessRegistry.terminateAll` sends SIGTERM to every still-running process group, waits up to a 1-second grace period, then sends SIGKILL to whatever is still running. The app does not rely on the OS to reap them.

The `AgentProcessRegistry` is keyed by agent pane id and lives for the app's lifetime. Every new agent run in the same agent pane gets a **new MCP token** (see §6) but re-attaches to the same runner, so it can call `read_latest_output` or `stop` on handles started by earlier runs in that pane.

### Relay pane list

The terminal pane appears in the relay pane-list payload alongside the agent pane that owns it, so the phone can see them. It carries `terminal: true` and are view-only from the phone: the phone lists it but does not let the user send commands to it. Rendering its contents on the phone is out of scope.

---

## 5. Permission handling

Commands sent through `run_in_terminal` follow the agent's **own permission mode**:

- For Claude: the run's own `--permission-mode` (`default`, `acceptEdits`, `bypassPermissions`, and so on) and its own prompt flow.
- For Codex: the run's own approval policy and sandbox mode. A `codex exec` run (every mode but onRequest) cannot ask, and Codex refuses an MCP call that needs an approval it cannot ask for, so the app approves some tools ahead by mode (`PaneMCPBinding.codexMCPArgs`):
  - **fullAccess**: `-c mcp_servers.mighty-terminal.default_tools_approval_mode="approve"`, so all four tools run unprompted, as everything else does in that mode.
  - **acceptEdits** (workspace-write sandbox): only `read_latest_output`, per tool (`-c mcp_servers.mighty-terminal.tools.<tool>.approval_mode="approve"`, `CODEX_APPROVED_IN_ACCEPT_EDITS` in `agent_io/binding.rs`). `run_in_terminal` would run a command outside the sandbox unprompted, so it is not approved ahead and Codex refuses it there; `stop` has nothing to stop then; `open_url` is not approved ahead either since 0.5.3's hardening (a page opened in the user's browser carries whatever its address holds out of the sandbox, network off or not).
  - **manual** (read-only): nothing is approved ahead, so Codex refuses the tools.
  - **onRequest** (app-server): nothing is approved ahead; Codex asks through the app's approval cards.
  The delegation server (`mighty-delegation`, Mac) is attached to a Codex run only in acceptEdits and fullAccess, and its tools are approved ahead there; its merge tool is refused by the app unless the run started in fullAccess (`merge_human_only`).

The Mac app adds no extra approval window of its own. The terminal tool is subject to the same permission checks as any other tool the agent calls; the user's existing permission settings govern whether the tool call proceeds.

Claude also keeps the user's own configured MCP servers for the run: the per-pane server is added to the run's `--mcp-config` alongside them, and the app does not pass `--strict-mcp-config` (which would otherwise limit the run to only the servers named there).

---

## 6. Per-pane token rules

### Generation

A fresh **256-bit random token** (32 bytes, hex-encoded) is generated for each agent pane immediately before the CLI is spawned, held only in memory:

- **Claude** gets `--mcp-config` naming a file, never the JSON itself: the config (the `mighty-terminal` server, and `mighty-delegation` when attached, each with an `env` block holding the token and the socket path — `MIGHTY_PANE_TOKEN`, `MIGHTY_AGENT_IO_SOCKET`, `MIGHTY_AGENT_IO_PIPE` on Windows) is written to `mcp-<random>.json`, 0600, in the agent IO's private folder (the socket's 0700 folder; on Windows a folder under the user's temp folder). It is deleted when the run ends or its binding is revoked, and files an earlier app left behind are swept when the agent IO starts (`agent_io/mcp_config.rs`). The Claude CLI's own environment never holds the token.
- **Codex** keeps the token in its own process environment and gets `-c mcp_servers.<server>.env_vars=["MIGHTY_PANE_TOKEN", …]` to pass it to the servers, plus `-c shell_environment_policy.exclude=[…, "MIGHTY_*"]` so the commands its shell tool runs do not inherit it. The override replaces only `exclude` (the user's `inherit`, `include_only`, `set`, `ignore_default_excludes` stand); the user's own top-level `exclude` from `$CODEX_HOME/config.toml` is kept in the list. Not handled: a policy that uses Codex's newer `filters` (Codex refuses `exclude` beside it, so nothing is added and that shell keeps what the filters let through), and an `exclude` set in a project's `.codex/config.toml` or a profile (the override takes its place).
- Neither CLI's arguments ever hold the token: every local user can read any process's arguments (`ps aux`).
- **Codex guidance flag.** Codex does not show MCP server instructions to the model, so without help it runs sign-ins such as `glab auth login --web` in its own hidden shell. Each Codex run with a pane binding (exec and app-server alike) therefore also gets `-c developer_instructions=<PaneMCPToolManifest.codexDeveloperInstructions>`, which tells it to start prompts, sign-ins and long-running commands with `run_in_terminal` and to open web pages with `open_url` rather than shell `open`/`xdg-open`/`osascript`. That flag replaces any `developer_instructions` the user configured (Codex has no additive key), so `CodexUserInstructions` reads the user's value first — `$CODEX_HOME/config.toml` (a `[profiles.<profile>]` value wins when a top-level `profile` names one), overridden by the project's `.codex/config.toml` layers from the git root down to the run's folder only when the home config marks that root `trust_level = "trusted"`, just as Codex does. No user value → our text alone; a user value → the user's text, a blank line, then ours; a value it cannot confidently read (an array or inline table, a malformed or oversized file, or a project value in a folder that is not trusted) → no `developer_instructions` flag at all, so the user's own value is never clobbered and an untrusted repository's text is never promoted into developer instructions.

### Transport: the unix socket

The per-pane MCP server forwards each tool call over an app-side unix socket. The socket lives in a directory created with **0700** permissions, and the socket file itself is **0600**; the server only accepts connections from a peer running as the same user. The preferred path is under the profile's data directory; when that path is too long to fit a `sockaddr_un`, it falls back to a short, stable path under `$TMPDIR` (an FNV-1a hash of the profile path, so it stays the same across runs for the same profile).

### Scope and rejection

Every tool call arriving on the socket carries the token. `PaneMCPBindingRegistry` resolves the token to the one agent pane that owns it, using a constant-time comparison; no pane id travels as a tool argument. A foreign or unknown token resolves to no pane, and the call fails with an error telling the agent to reopen the pane. A handle from another pane is rejected the same way: each pane's runner only recognizes handles it issued itself, so a foreign handle passed to `read_latest_output` or `stop` returns an "unknown handle" error rather than reaching another pane's process.

### Never logged

The token is never written to disk and never logged. `PaneMCPBinding`'s `description` and `debugDescription` substitute `<pane-token-redacted>` so that interpolating the binding into a log line cannot leak the token, and `redactingToken(in:)` replaces the token in any other text before it reaches a log.

### Revocation

- **Pane close** — `PaneMCPBindingRegistry.revoke(agentPaneId:)` removes the entry immediately. Any tool call with the old token then resolves to no pane.
- **App quit** — `PaneMCPBindingRegistry.revokeAll()` clears every entry.
- **New run in the same agent pane** — the run gets a new token and a new MCP server binding, but re-attaches to the same `AgentProcessRegistry` entry and its surviving process handles (see §4).

Tokens are never reused across runs.

## 7. Running a shell block from a reply

The user can run a command the agent showed instead of copying it into a terminal. No agent tool takes part: the click is the user's own action, so it does not go through the agent's permission flow.

### Which blocks get a Run button

- Only fenced code blocks in an **assistant reply** (never a user turn, a tool row, a system or log entry), in the pane transcript and in the Mighty view's blocks alike.
- The info string's first word (case-insensitive) is `sh`, `bash`, `zsh`, `shell` or `console`. PowerShell blocks (`ps1`, `powershell`, `pwsh`) get a button only on Windows.
- A `console` block runs only its lines that start with `$ ` or `% `, without the prompt; its other lines are sample output and are dropped. With no such line it gets no button.
- What runs is the block as drawn, its trailing newline trimmed (`ShellBlocks.command`). A block that holds characters which make the text differ from what is shown (bidi controls U+202A–202E and U+2066–2069, zero-width and format characters U+200B–200F, U+2060, U+FEFF, C0 controls other than tab and newline, DEL) gets no button. The command rides on the Run link's own characters, so a click can only run what the user sees.
- A block whose closing fence has not arrived yet (the reply is still streaming it) gets no button until it has (`ShellBlocks.endsInOpenFence`).

### Where it runs

The command goes to the agent pane's **one terminal pane**, the same one `run_in_terminal` uses (§4): `AppStore.agentTerminalRunner(for:)` gets or makes the pane's `AgentTerminalRunner` in `AgentProcessRegistry`, in the folder the pane's runs work in (a delegated child's worktree included), through the user's shell. A launch puts the terminal pane on screen beside the agent pane. A pane whose workspace is on another host shows no buttons.

One command at a time per pane: while a run started from a reply is going, every other Run button of that pane is shown without its link, with the tooltip `run.shellBlock.busy`.

### What the transcript shows

On the block's language label line, at the trailing side:

| State | Shown |
|-------|-------|
| not run | `▶ Run` (tooltip `run.shellBlock.help`) |
| running | the running status square, `Running`, and `Stop` |
| completed (exit code 0) | the done square, `Done`, and `Run again` |
| failed (another exit code, a signal as 128 + signal, or no start) | the error square, `Exit code {code}`, and `Run again` |
| stopped (the user pressed Stop) | the stopped square, `Stopped`, and `Run again` |
| interrupted (still running when the app quit) | the stopped square, `Interrupted (the app closed)`, and `Run again` |

Under the code box, once there is output, the run's output in the transcript's code style: the terminal's bytes for that run cleaned like a tool result (`AgentTerminalOutputCleaner`), read a few times a second while it runs (`AgentTerminalRunner.start` then `readLatestOutput`), keeping the last 16 KB. Stop sends the same SIGINT → SIGTERM → SIGKILL escalation as `stop` (§2).

### What is kept

Each run is a `ShellBlockRun` in the pane's `RunSession.shellRuns` (optional, so older saves read as none), keyed `<entryId>#<n>`: the reply's id and the block's 0-based place among that reply's runnable blocks, stable while the reply grows. A record keeps the command, its state, the exit code, the output tail and the start and end times. Running a block again replaces its record. A record is shown under a block only while its command is still that block's text; a reply rewritten under the same key shows the block idle. A run whose handle the runner no longer knows ends `failed` (or `stopped`), so the pane never stays busy. The pane keeps its newest 64 runs; their output counts against the pane's log budget. A run still going when the app quits is `interrupted` when the state is next read.

---

## How to check it

The checks are the Rust tests, run from `native/tauri`:

```sh
cd native/tauri && cargo test -p mighty-terminal -p mighty-delegation
```

`mighty-terminal/tests/agent_terminal.rs` (and `agent_terminal_mac.rs`) covers `run_in_terminal`, the long-running handle path and stop; `terminal_pane.rs` one terminal pane per agent pane and its reuse; `shell_blocks.rs` the reply blocks' Run button, keys, run records and restore; `mighty-delegation` (`src/agent_io/`, `src/mcp/terminal.rs`) the per-pane MCP tokens and the exposed tools. The Swift test filters this section used to list went with the Swift app in MC-125.
