# MCP events from Mighty Code's servers (MC-452, beta prototype)

Claude Code 2.1.345+ can subscribe to events from an MCP server (public beta: `CLAUDE_CODE_EXPERIMENTAL_MCP_EVENTS=1`, a claude.ai
Pro/Max/Ultra sign-in, a local interactive terminal session with Code Mode off, not in `bypassPermissions` or `dontAsk`). The wire
format is the MCP Events extension, `io.modelcontextprotocol/events` (SEP-3415, status Final), defined for protocol revision
2026-07-28. The prototype puts two events on the `mighty-delegation` server so that a Claude session can hear its children finish instead
of polling `child_status` / `list_children`.

## What the server does

Code: `native/tauri/crates/mighty-delegation/src/mcp/events.rs`, wired in `mcp/delegation.rs` and `modes.rs`.

- **Negotiation.** `server/discover` is answered only when the request carries revision 2026-07-28 in
  `_meta["io.modelcontextprotocol/protocolVersion"]` and declares the extension in
  `_meta["io.modelcontextprotocol/clientCapabilities"].extensions`. Every other client still gets `-32601` for it and stays on the
  `initialize` handshake (2024-11-05 to 2025-11-25), so card panes and older CLIs see no change. A request of revision 2026-07-28 gets
  that revision's result fields (`resultType`, and `ttlMs`/`cacheScope` on `tools/list`).
- **Event types** (`events/list`): `child.done` (a child of this pane moved into `reported` or `ended`) and `child.failed` (into
  `failed` or `interrupted`). One optional argument, `child`, narrows a subscription to one child id.
- **Delivery.** Push only (`events/stream` on stdio). The 2.1.352 CLI carries the push notifications (`notifications/events/active`,
  `notifications/events/heartbeat`) and none of poll's fields, so poll and webhook are left out. No replay: every cursor is `null`, and
  a request that asks to resume from a cursor is confirmed with `truncated: true`.
- **Stream.** The first read of the pane's children (the same `list_children` call over the pane's pipe and token, under the same
  rules) checks that the pane may delegate (`Forbidden`, `-32024`, if not) and is the baseline: what is already finished then is not news.
  The stream then reads every 2 s and says each change into the event's states once (`eventId` is `child:state:revision`), with a
  heartbeat when nothing was said for the granted interval (30 s by default, 5 s to 300 s). `notifications/cancelled` ends a stream with no
  answer, and so does the end of the server's input. A later refusal ends it with `notifications/events/terminated`; a failed read is
  `notifications/events/error` and the stream goes on.
- **Limits.** At most 4 streams per server (`ResourceExhausted`, `-32025`, beyond). Each open stream holds one of the loop's 16
  concurrent lines, so the tools always keep 12. SEP-3415 asks servers to exempt streams from such caps; the prototype keeps the cap
  because the loop has no other bound.

## Security boundary

An event can start an agent's work while nobody watches, so its body says only what the app itself knows:

- `data` is `{child, state, agent, revision}`: the child's id, its state's name, its agent's name and its report revision. Ids and
  names that are not short app identifiers (letters, digits, `-`, `_`, `.`, at most 64) are never sent.
- Never a report, a prompt, a branch name, a title or any other text a person, an agent or a web page wrote. The agent reads those with
  `child_status`, where they already arrive as a tool result.
- The stream reaches the app only through the pane's own token and the delegation rules the tools obey. It lists a pane's own children
  only.

## Further events (not built)

Each would need the same check: app facts only, and the app's own rules on who may hear it.

- `child.waiting` (a child waits for a permission only a person can answer): useful to a parent; same body.
- `bot.report` (a bot filed a report): its summary is the bot's own words, which can carry instructions from a page the bot read. Only
  `{bot, status, reportId}` could go, and the agent would read the report itself.
- `loop.turn` (a loop's turn ended): the loop's state and turn number only.
- The `mighty-terminal` server (`run_in_terminal` finished): the exit code and handle only, never the output.

## Manual check (not done)

A Claude started by hand in a terminal pane does not get the `mighty-delegation` server today: the server and its pane token come from
a private `--mcp-config` file that only a card pane's run gets (`agent_io::binding`), deleted when the run ends. Before a real terminal
Claude can subscribe, a terminal pane needs a binding of its own (a token, the delegation handler's rules for a terminal-started
parent, and a config a person can pass with `--mcp-config`). Once that exists:

1. In a terminal pane, start `CLAUDE_CODE_EXPERIMENTAL_MCP_EVENTS=1 CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=0 claude` with that config, on a
   Pro/Max/Ultra claude.ai sign-in and an auto-mode model, in a permission mode other than `bypassPermissions`/`dontAsk`.
2. Ask Claude which MCP events it can subscribe to: `child.done` and `child.failed` from `mighty-delegation` should be listed.
3. Ask it to delegate a small task, then to subscribe to `child.done`, and approve the prompt.
4. When the child reports, Claude should start working on its own with an event naming the child, its state and its revision.
5. `/tasks` shows the subscription; stopping it there (or `/clear`) ends it.

## Tests

- `mighty-delegation/src/mcp/events.rs` unit tests: occurrences, subscription arguments, negotiation predicates.
- `mighty-delegation/tests/mcp_events.rs`: the stdio loop with a fake pane: an older client's traffic unchanged, discovery and
  `events/list` for a declaring client, a `child.done` delivered once with app facts only, cancellation, refusals and the stream cap.
- `mighty-delegation/tests/socket_mcp.rs`: the exe's delegation mode offers the extension only to a declaring client.
