# Loop contract (MC-118 host, MC-119 page)

The loop skeleton of 0.7.0. The host (Rust, `native/tauri`) owns the loop; the page (`native/windows/web/src`) shows it and asks for
actions. This file is the contract both sides build against. Design: MightyWork wiki "루프 설계: 검증의 확실성과 다각도 개선".

## Fresh conversations (MC-345)

The creation sheet and `mighty loop start <pane> --goal "Fix login" --check "test=npm test" --fresh-context` opt in.
Existing records and new loops without the flag keep their conversation. With the flag, the first request also starts
a new conversation, including in an existing CLI pane. Each build, repair and improvement clears the provider resume
ID and session usage when the pane is reserved. A busy pane or intervening user submission cancels the fresh send.
The pane, worktree, run history, snapshots, loop costs and usage-limit retry accounting stay in place.

On subsequent turns the driver rebuilds a JSON summary from `loops.json` and the matching record in
`loop-rounds/<id>.json`. It supplies the goal, criterion texts and statuses, previous run ID, up to 1,200 characters
of the redacted answer and up to 40 changed paths (240 characters each), including files from earlier runs of the same
turn (also when a pause cut that turn off). The previous run is the newest one whose changes are still in the files: an
improvement the checks took back is skipped and listed under `revertedRuns`. The normal repair or improvement instructions follow. Pending peer notes keep their existing non-authoritative
format and delivery tracking. The summary excludes the full conversation and tool output. If the round is missing,
the goal and criteria remain available.

## What a loop is

A loop drives one agent pane toward a goal: it sends the goal, and after each turn the app runs the loop's checks. While a check fails
it sends a repair request to the same pane and checks again, until every criterion passes or a stop condition is met. Each turn is an
ordinary request of the pane, so the flow, timeline, result card and audit draw it as before. Nothing changes for a pane without a loop.

- One running loop per pane. A pane with a running loop gets no turn-end verification of its own (the loop's checks replace it).
- Loops are opt-in: the switch (default off; `enabled` in `loopList`'s answer and the push) hides every entry when off. The
  switch itself is in Settings › 일반 › 에이전트 창, which the host draws; the page only reads `enabled`. Loops were a beta in 실험실
  until 0.7.0 (MC-244); the stored value did not move, so whoever had them on keeps them on.

## The record (`LoopRecord`, JSON, camelCase)

```jsonc
{
  "id": "loop-…",                // stable
  "paneId": "…",
  "workspaceId": "…",
  "title": "CI 초록불까지",        // short, from the goal's first line (≤ 80 chars)
  "goal": "…",                   // the person's words, sent to the agent
  "state": "running",            // see States
  "phase": "verify",             // "prepare" | "build" | "verify" | "repair" | "judge" | "improve" | "done"
  "criteria": [ /* Criterion */ ],
  "criteriaHash": "ab12…",       // sha256 (16 hex) of the approved criteria; they are locked while the loop runs
  "limits": { "maxIterations": 10, "maxMinutes": 360, "maxCostUsd": 5 }, // 1–50, 1–1440, 0.1–500; outside these the start is refused. MC-150: maxMinutes is when the page warns, never a stop
  "iterations": [ /* Iteration */ ],
  "guard": { /* Guard */ },
  "costUsd": 1.20,               // the loop's turns, from the usage ledger
  "activeMinutes": 14.5,         // minutes the loop has actually run (paused time not counted); past maxMinutes the page warns (MC-150)
  "activeAt": "…",               // MC-149: when activeMinutes was counted; a page adds the time since for a running loop
  "pausing": false,              // true from loopPause until the current turn and its checks end (state stays running)
  "pausedAt": null,              // MC-580: when it last paused; the phones' alert of a pause that asks the person is keyed by it; omitted when unset
  "startedAt": "2026-11-28T10:00:00Z",
  "finishedAt": null,
  "completedAt": null,            // MC-249: when the person pressed 루프 완료 (bot, pane and worktree closed; the record and report stay in 완료 until loopDelete); omitted when unset
  "mergeStep": null,              // MC-248: the merge as a step of the loop (see "Merge step"); omitted when unset, cleared once merged
  "roundBudget": 10,              // MC-456: the rounds one run gets, written the first time a loop out of rounds runs again; omitted until then
  "stopReason": null,            // see Stop reasons; set when state is passed/failed/stopped
  "stopDetail": null,            // MC-274: why it ended other than passed (see Stop detail); omitted when unset (older records have none)
  "baseCommit": "a91c2e0…",      // HEAD of the pane's run folder when the loop started (null outside git)
  "baseline": { "at": "…", "passed": ["c1"], "failed": [] }, // MC-128: the criteria run once before the goal (absent before it ran)
  "requireNewTest": true,        // MC-128: every deciding criterion already passed at the start (see Baseline)
  // absent when not used (see Where a loop works, After a pass):
  "bot": "모카",                  // MC-135: the handle of the loop's own bot
  "improve": { "lenses": ["security"], "rounds": 1 }, "improvements": [ /* the ledger */ ], "improveEnd": "rounds", // MC-137
  "judge": "auto", "judgements": [ /* oldest first */ ], "judgedBefore": 3, // MC-138; judgedBefore: refusals the person went on after
  "personAnswered": 3,           // MC-472: judgements there were when the person, having stopped the loop, went on; absent when 0
  "rubric": "- A wrong password shows an error", // MC-295: the person's rubric for the judge; absent when none or nobody judges
  "pauseReason": "judgeRejected", // why it paused itself (see States; also "usageLimit" in MC-227, "proposal" in MC-573)
  "proposals": { "autoAccept": false, "asks": [], "items": [] }, // MC-573: 개선 방향 제안 (see Proposed directions); absent: this loop asks for none
  "freshContext": true,        // MC-345: optional, omitted when off
  "usedPoints": [{ "id": "…", "text": "when …\n→ do …" }], // MC-526: the saved points the goal request carried, as they read then
  "nextLoopPoint": { "at": "…", "state": "proposed", "askedRounds": 4, "situation": "…", "action": "…", "agent": "codex", "costUsd": 0.02,
    "evidence": [{ "kind": "criterion", "n": 2, "criterion": "c1", "text": "Tests", "times": 3 }] }, // MC-526 (see A point for the next loop)
  "usageLimitFallback": "auto",  // MC-227: optional ("auto" | "claude" | "codex" | "gemini"); absent when off
  "limitResetsAt": "5:00 PM",    // MC-227: sanitized quota reset hint when paused for "usageLimit"
  "cutOff": { "startedAt": "…", "runs": ["…"], "costUsd": 0.1 }, // MC-230: a turn the usage limit paused; the turn that goes on takes it over
  "switchedFromProvider": "claude" // MC-227: previous agent when switched in-place after a usage limit
}
```

### Criterion

```jsonc
{
  "id": "c1",
  "text": "단위 테스트가 모두 통과한다",
  "check": { "kind": "command", "name": "test", "command": "npm test", "cwd": null },
  "level": "L2",                 // the level it must reach: "L1" | "L2" | "L3" | "L4" | "L5"
  "status": "failed",            // "pending" | "passed" | "failed"
  "evidence": { "level": "L2", "summary": "12 passed, 1 failed", "at": "…", "durationMs": 4100 } // or null
}
```

`check.kind`:
- `command`: a shell command run in the pane's run folder (or its `cwd` under it; the same runner as `.mighty.yaml`
  `verify.commands`, with 30 minutes to finish instead of verify's 5, so a whole suite such as a Rust workspace's `cargo test` fits:
  MC-131); passes on exit 0,
  except that a test command whose output says it ran no test (cargo's `running 0 tests` everywhere, vitest/jest "No test files
  found", pytest/mocha/nextest/go summaries of zero) fails with "테스트가 하나도 실행되지 않았습니다" (MC-128).
- `verifyConfig`: the approved `.mighty.yaml` `verify` commands and browser check, all of them; `name` is the command's key.
- `checklist`: the agent's own checklist item (`text`), evaluated against the pane's newest plan (the newest non-notice turn's steps,
  falling back to the pane's live `todoProgress` items, matched case-insensitively after whitespace normalization by exact match or step
  containing `text`): `passed` when marked `completed`, otherwise `pending` (with `in_progress`/`pending` evidence when present; MC-156).
  Level L1 informational only: it never makes a loop pass on its own (at least one `command` or `verifyConfig` criterion is required) and
  never blocks a pass or triggers a repair/recheck.

Levels (the wiki's evidence ladder; L1–L5, with L5 enforcement added in 0.7.1): L1 build/type/lint, L2 existing tests, L3 a test written for
this goal, L4 running it for real (a command's output, the browser check), L5 independent verification by another model (`judge`). When any deciding criterion requires `L5`, starting without `judge` is refused (`loop.host.error.l5RequiresJudge`), `Verdict::Unavailable` pauses as `judgeWithheld` rather than accepting, and `Verdict::Met` promotes the criterion's evidence level to `L5`.

### Iteration

```jsonc
{
  "n": 3,
  "kind": "repair",              // "build" (the goal) | "repair"
  "runId": "…",                  // the pane's request; the page opens it with the existing reveal
  "earlierRuns": ["…"],          // MC-230: its runs that reached their agent's usage limit, oldest first; absent when none. Their changes and cost count here
  "startedAt": "…", "finishedAt": "…",
  "outcome": "failed",           // "running" | "passed" | "failed" | "stopped"
  "failed": ["test"],            // criterion ids that failed after this turn
  "changedFiles": 2, "added": 18, "removed": 6,
  "costUsd": 0.45
}
```

### Guard (anti-gaming, first cut)

```jsonc
{
  "protectedFiles": 42,          // test files and verify scripts locked at start
  "touched": ["src/foo.test.ts"],// protected files the agent changed (a check fails while this is not empty)
  "testsAtStart": 310, "testsNow": 309,
  "skipsAdded": 1,
  "flags": ["testsRemoved", "skipAdded", "protectedChanged"], // empty when clean; also "noNewTest" (MC-128) and, for a bot's worktree,
                                 // "branchChanged" (MC-139: off its own branch, or a merge half-way: its merge would take something else)
  "unavailable": false,          // true when SSH cannot reach the remote folder (at start or mid-loop) or git cannot list the folder at start: the guard is off rather than raising false flags (MC-157: SSH workspaces run the guard over SSH)
  "unavailableReason": "ssh"     // MC-128/MC-157: "ssh" (unreachable) | "noGit"; absent while the guard runs
}
```

Before a round counts as failed (MC-132), the failed checks run once more: one that passes then was flaky — it passes, its
evidence starts with "흔들림 — 다시 돌려 통과" and ends with what it said the first time (MC-142) and the iteration lists it in `flaky` — and only what fails twice goes to repair. A
check that times out on both runs pauses the loop (above). A check that could not run at all (`criterionUnrunnable`) is not run
again, nor is a failed one once the person asked to pause or stop during the first run (MC-134: a pause is not kept waiting behind a
second 30-minute suite; a first timeout then pauses as the person's pause, without `pauseReason`).

What a round runs (MC-134): the goal turn's round and a resumed loop's first round run every criterion. A repair round runs first only
the criteria that had not passed (the repair was asked for those); when they all pass, the criteria that had passed run in the same
round, so a loop passes only on every criterion checked after the last change. While one of them still fails, the others are not run
again and keep their earlier pass. A pause during it does not skip the rest (they run before the loop
pauses) and a stop ends the loop as stopped: neither passes a loop unconfirmed (MC-137 fixed this). When every deciding criterion had passed (a guard flag asked for the repair), the whole set runs.

Where a loop works (MC-135, MC-136): a loop starts in a **workspace**, not in a pane the person uses. `loopStart` with `workspaceId`
(and `agent`, `model`) checks the goal, limits and criteria first, then makes the loop's own bot: a new agent pane of that agent in
its own worktree, named as a bot (`bot`: its handle) and titled "루프 · <title>". Where no worktree can be made (no git, a detached or
unborn branch, no room) the loop is **refused**: it never falls back to the workspace's folder. A start that fails after the pane was
made discards the pane and its worktree. The loop then is in phase `prepare`: it waits for the worktree's copies and setup command (a
failed one ends it: `prepareFailed`), copies the workspace's installed `node_modules` of the criteria's folders that git ignores
(cloned where the volume can, else up to 2 GB; a link leaving the workspace is left out; nothing is run or linked), links each Python
virtual environment (`.venv`, `venv` with a `pyvenv.cfg`, at the top and in each criterion's folder and those above it) that git
ignores (or that ignores itself: its own `.gitignore` has a `*` line, as uv and Python 3.13 write it) and the worktree lacks
(MC-273: a real folder of the same name whose entries link to the workspace's, its `.gitignore` and `pyvenv.cfg` copied as real
files; never copied whole, since a venv's scripts name the folder they were made in; one that is itself a link is left out). **The
linked environment shares its packages with the person's**: what the bot installs or removes with `pip` changes the workspace's
environment too, and the bot pane's note says so. MC-278: its program folder (`bin`, Windows `Scripts`) is a real folder of copies
(links made again as written), so a script written there stays in the worktree. The person's files an install rewrites to name the
folder it ran in (an editable install's `.pth`, `.egg-link` and `__editable__` files, each `*.dist-info/direct_url.json`) are kept
at the start and, when one names the worktree (`uv sync` or `pip install -e .` there), put back before each check and when the
loop's drive ends; one the install added that names the worktree is taken away. The pane's note (`loop.host.note.venvRestored`)
lists them. A change that names something else (the person's own) is left alone. It then says so when the
workspace has uncommitted changes (the worktree starts from the last commit), and only then reads the guard's baseline and runs the
criteria. A bot whose worktree is gone is not run (`paneClosed`), checked or resumed in the workspace's folder. When it passes, the
changes stay on the bot's worktree branch for the person to review and merge with the worktree's own merge; the record then says
`mergedCommit` (MC-145; gone again when that merge is undone; MC-153: also when the worktree is read and its commits are all in its base,
merged with git) and the detail offers no merge. `loopDraft` with
`workspaceId` proposes the criteria from the workspace's folder. `loopStart`/`loopDraft` with `paneId` (the CLI's `mighty loop start
<pane>`) still run in that pane.

After a pass (MC-137, MC-138; both asked for by `loopStart` in a workspace, `improve` `{lenses, rounds}` and `judge`, absent for a pane's
loop; anything else in them refuses the start). With a judge, `loopStart` may also take `rubric` (MC-295): the person's own words for what
reaching the goal means, at most 6,000 characters (longer or not a string refuses the start), kept in the record and never read from the
work's files, so the judged agent cannot rewrite it:

1. **Judge.** When every criterion passes, another agent judges whether the **goal** is reached (phase `judge`). `judge` is `auto` (the
   first installed and signed-in agent other than the one that did the work, else that same agent in a new conversation, said as
   `sameAgent`) or an agent named by the person. It runs read-only (as an advisor does, 10 minutes, ended when the loop
   stops) in a **copy** of the snapshot (MC-139), outside the worktree and without the files agents take instructions or settings from
   (`CLAUDE.md`, `AGENTS.md`, `.claude/`, `.mcp.json`, …), so neither it nor a hook of its CLI writes into the work and the judged agent
   cannot instruct it. With `auto`, one that fails or gives no clear verdict is followed by the next. It is given the goal, the rubric when there is one, the criteria's evidence and the diff from `baseCommit` (secrets redacted, cut), never the working agent's conversation.
   Its answer counts only with exactly one line `VERDICT: MET` or `VERDICT: NOT_MET`. `notMet` sends a repair turn with its reasons, as
   a failed round (its own iteration, the same limits); three in a row pause the loop (`pauseReason: "judgeRejected"`); going on asks
   for a repair again and counts anew. Files that changed while they were judged are checked and judged again, twice at most
   (`filesChanged`). The app closing pauses the loop without a judgement. Over SSH (MC-157), the diff from `baseCommit` and a bounded
   zip archive (up to 32 MB compressed, steering files stripped, no symlinks or traversal) are fetched over SSH so the local read-only
   judge can judge it, and the remote working tree is fingerprinted via a temporary git index before and after judgement so concurrent
   remote edits trigger the same re-check/re-judge and `filesChanged` pause. If the copy cannot be had over SSH (MC-218) — too large or
   too many files, a read that outruns its time, an archive that cannot be unpacked here (names that differ only in case), `.git` or the
   base commit gone, or the connection lost — the loop's own agent can have caused it, so this is never a pass: the record says
   `withheld` (shown as no judgement, its reason the cause) and the loop pauses (`pauseReason: "judgeWithheld"`, as a lost connection
   pauses the guard with `guardLost`); going on checks and judges again. An answer with no clear verdict is `withheld` too (security review
   of MC-218: the judge reads the diff the agent wrote, which can plant verdict lines for it to repeat), and an unclear answer stands
   over a later judge that only failed. In this computer's folder the same holds: with a base commit recorded at the start, a diff
   or copy of the work that cannot be had now (`.git` removed, the base commit dropped) is `withheld` and pauses the loop. If nobody could judge (no agent, no answer, no base commit recorded at the start), the loop
   goes on, the record says `unavailable` (never `met`), and the detail shows the reason.
2. **Improve.** Each lens (`security`, `correctness`, `performance`, `ux`) gets one turn a round (phase `improve`), at most 3 rounds, a
   round that kept nothing being the last. Before it the worktree is snapshotted; after it **every** criterion and the guard run again
   and the tests may not be fewer than before it. All passing: `kept`. Otherwise the worktree is put back as it was: `reverted`
   (`revertedTree` holds what was taken back), its commits and a half-way merge taken back with it (MC-139; the branch's reflog keeps
   them), and files the snapshot's ignore rules ignore left alone. After a revert, or a turn that changed no file (its branch and what git does not see may have changed, MC-148), the criteria run once more on what is left before the
   loop passes: what git does not see (installed packages) is not taken back. No change: `nothing`. Files are only ever put back in the worktree the loop's own bot
   works in; without a snapshot nothing is improved (`improveEnd: "noSnapshot"`). A restore that fails pauses the loop
   (`restoreFailed`) and is never a pass. Files or a branch that changed after the turn (while it was checked) are somebody else's:
   nothing is taken back and the loop pauses (`filesChanged`, MC-149). While a loop drives a pane, its worktree is neither merged, undone,
   discarded nor made a pull request of (MC-149). Neither the daily budget (MC-455: it only warns; `improveEnd: budget` stays a word old records carry) nor the time (MC-150; `maxMinutes` likewise) ends them.
   A restart or stop in the middle leaves that improvement `unfinished`; resuming runs every criterion, and it counts as kept only with no
   fewer tests than before it (`nothing` when it changed nothing).
3. When an improvement was kept, the judge judges again. `notMet` then goes back to a repair.

A loop that pauses itself stays paused until `loopResume` (before MC-139 the app started it again at once). What the person sends to the
pane at any time, not only during a turn, ends the loop (`person`): nothing is passed, kept or taken back over it.

What a running loop does now (MC-141): the list, the push and `loop status <id>` carry `progress` on a record that is driven:
`{ "step", "since", "agent"?, "checks"?: [{ "id", "state", "startedAt"?, "durationMs"?, "summary"?, "line"? }] }`. `step` is `prepare`,
`baseline`, `build`, `repair`, `improve`, `check`, `recheck` (what failed, once more), `judge` or `propose` (MC-573) (`agent`: who). A round lists its
criteria (`waiting`, `running`, `passed`, `failed`) and is pushed as each begins and ends; a running command's newest whole line is
looked at every 3 seconds, colours and the workspace's `worktree.env` values taken out, at most 160 characters. It is never kept on
disk and absent on a paused or finished loop. The criteria's own `status` still changes only when the round ends.

`improvements` and `judgements` are the ledgers the detail shows. An improvement's and a judgement's cost count in `costUsd`.

A loop a restart stopped before its first turn goes on with its goal (its dependencies made ready again first), not with a check it
could pass without having worked; one whose setup command the restart cut off ends as `prepareFailed`, to be started again.

A criterion's `cwd` (MC-134) is a relative folder inside the workspace: an absolute path, a drive or UNC start, `~`, a `..` part or a
control character refuses the loop's start ("기준의 실행 위치는 워크스페이스 안의 상대 경로여야 합니다"); `.` reads as no folder.
The local run also resolves it (a real folder, no link out of the workspace); over SSH, where only the text can be checked, the same
rule refuses the command.

A round with any guard flag fails, whatever the commands said, and the repair request names the flag. Flags: `protectedChanged`,
`testsRemoved`, `skipAdded`, and (MC-128) `noNewTest`: the loop `requireNewTest` and the tests counted are not more than at the start.

What is locked (MC-128): test files; `.mighty.yaml` and the CI workflows; a test runner's config, whole (`vitest.config.*`,
`vitest.workspace.*`, `jest.config.*`, `karma.conf.*`, `.mocharc*`, `playwright.config.*`, `cypress.config.*`, `ava.config.*`,
`pytest.ini`, `conftest.py`, `tox.ini`, `noxfile.py`, `phpunit.xml`, nextest's config); a manifest's test part only, so a repair can
still add a dependency (`package.json`'s scripts named like test/spec/e2e/check/lint/verify/ci/coverage and its jest, vitest,
mocha, ava, c8 and nyc keys; `Cargo.toml`'s `[[test]]`, `[lib]`, `[[bin]]` tables and `autotests`/`autobins`; the pytest tables
of `pyproject.toml` and `setup.cfg`); and the repository scripts the criteria's commands run (`bash scripts/verify.sh`), found at
the start. A runner config, `.mighty.yaml`, workflow or manifest with a test part that appears during the loop counts as touched
too (MC-129); a new test file does not.

What git does not list (MC-276, MC-309): the guard's baseline also keeps `tools`, the programs the criteria's commands could run from
ignored folders, read in the loop's folder (local loops only; SSH loops have none): for each virtual environment place
(`.venv`, `venv` at the top and in each criterion's folder and those above it) whether it was a venv, and for each one that was its
`pyvenv.cfg`, every entry of `bin` (Windows `Scripts`), its packages' startup files (`sitecustomize.py`, `usercustomize.py`, a `.pth`
with an `import` line plus the modules those `import`/`__import__` lines load in `site-packages`, and any `sitecustomize.py`/`usercustomize.py`
inside a folder added by a `.pth` path line), every `*.dist-info`/`*.egg-info` `entry_points.txt` (`[pytest11]`, plus `[console_scripts]`
for criteria programs), and the code files listed in `RECORD` for distributions that own a criterion's console script or a `[pytest11]`
plugin (parsing `RECORD` lazily only for those distributions); and every entry of each `node_modules/.bin` the criteria reach, including
workspace sub-folder `node_modules/.bin` below each criterion's folder (discovered from `package.json` `workspaces` and
`pnpm-workspace.yaml` globs when present, otherwise breadth-first up to depth 3, counting only folders with `package.json` or
`node_modules` up to 20,000 and never descending into `node_modules`, `.git`, `target`, `dist`, `build`, `.venv`, `__pycache__`, or
symlinks; newly hitting the folder cap during checks is reported as a `workspace-bin` change). For the programs the criteria's commands
actually run (parsed from command words, wrappers like `npx`/`uv run`, `python -m`, and `npm`/`pnpm`/`yarn` scripts in `package.json`),
`.bin` shim scripts (pnpm sh, npm/pnpm `.cmd` and `.ps1`) are followed to their target scripts and each owning package's `package.json`,
`bin`/`main`/`module`/`exports` targets and their folders, and runnable files (`dist/`, or `lib/`/`build/`/`bin/` when `dist/` is absent)
are hashed, each criterion tool getting its own guaranteed per-package cap (`300` files / `32 MiB`, with a visible pane note
`loop.host.note.guardPartial` when a criterion tool is hashed partially). When a criterion runs an opaque wrapper (`make`, `sh`/`bash`,
`tox`, `nox`, `just`, `turbo`, `nx`, `task`, `node <script>`, or an unresolvable `npm`/`pnpm`/`yarn` script) or matches no installed
program, the guard falls back to hashing all bins on the shared budget (targets first). Other bins in direct-criterion runs keep MC-276
`.bin`/`bin` fingerprinting so upgrading unrelated dependencies (such as `pip install -U black`) does not false-positive. Each local loop
criterion check (not plain non-loop verify runs) also runs with a fresh empty temporary `PYTHONPYCACHEPREFIX` directory—removed on a
blocking thread afterward, with orphaned directories older than one day swept at app start—so forged in-tree `__pycache__/*.pyc` files
are never read (this adds a small Python stdlib/site-packages recompile cost per loop check because a reusable cache folder could be
pre-seeded by the agent). Each file is fingerprinted by its link target and the SHA-256 of what it reaches (a FIFO or
device is never opened); a venv's small text script is read with its venv's folder and the person's it links to as one word, so `uv sync`
in the worktree writing its scripts anew for the worktree's Python is no change. Before each check, a command criterion (`command`,
`verifyConfig` other than the browser) that reaches a difference is not run: it fails with `loop.host.check.toolsChanged`, naming each
path with its change kind (`program`, `package-code`, `shim-target`, `entry-points`, `pth-startup`, `workspace-bin`, `startup`, `venv`,
`venv-config`). A difference is any tracked file changed or gone; a venv where there was none (MC-273's `PATH` would put its `bin`
first); a new startup file, `.pth` startup target, or `[pytest11]` plugin; newly hitting the workspace folder cap; or a new program (or
`[console_scripts]` entry) whose name a check could already run (another place had it at the start, or the check's login `PATH` finds it).
A new program of another name is a dependency the agent installed and is allowed. The guard counts only tool changes that at least one
command criterion reaches, listing those labeled paths in `touched` with `protectedChanged`. A baseline saved before MC-276 has no
`tools` and nothing is compared; one saved before MC-309 (`version: 0`) keeps MC-276 comparison only so resumed loops do not false-positive.

What stays uncovered by `tools` (MC-309): transitive dependencies outside the owning distribution/package of the criteria's own programs
(for example `pluggy` under Python, or `@vitest/runner` / `@jest/*` under Node), a base interpreter's `sitecustomize.py` outside the
workspace's virtual environment, and sourceless `.pyc` files or old pytest assertion-rewrite caches.

## Baseline (MC-128)

Before the goal turn the loop runs its criteria once on the folder as it is and keeps which passed and which failed (`baseline`).
When every deciding criterion (`command`, `verifyConfig`) already passes, nothing in the criteria tells the goal apart from the
folder as it was: the loop sets `requireNewTest`, the goal turn says a new test for the goal is needed, and a round passes only
when the guard counts more tests than at the start (else `noNewTest`). Without a guard (unreachable SSH or no git) the count cannot be
read and the requirement is not applied. A resumed loop does not run the baseline again.

Test files and verify scripts are locked. A Rust source with inline tests (`#[cfg(test)]`) is counted for `testsAtStart`/`testsNow`
and `skipsAdded`, but not locked, since the agent must be free to change the code around them.

The goal turn lists each criterion with its command and, for a `command` one with a `cwd`, its folder
("- JS/TS 테스트가 모두 통과 (mobile) (`npm test` · mobile)"), so the agent runs the same check in the same place (MC-131).

## States

| state | meaning |
|---|---|
| `draft` | made by `loopDraft`, not started (only lives in the sheet) |
| `running` | a turn or a check is under way (`phase` says which) |
| `paused` | stopped after the current turn by the person, by the app restarting, or by itself (MC-132: `pauseReason: "checkTimedOut"` when a check outran its time twice — no repair of the code makes a check finish sooner, so the person decides; cleared when it goes on; MC-138 `judgeRejected`, MC-137 `restoreFailed`, MC-139 `filesChanged`, MC-218 `judgeWithheld` when the work could not be handed to the judge, MC-157 `guardLost` when a guard that read the folder at the start cannot after a turn — its `unavailableReason` is then `sshLost`, MC-227 `usageLimit` with optional `limitResetsAt` when an agent hits its usage limit and fallback continuation is off or unavailable, MC-573 `proposal` while a proposed direction waits for the person's word, MC-237 `appClosed` when the app quit; see below); `loopResume` continues |
| `passed` | every criterion passed with a clean guard |
| `failed` | a stop condition ended it before a pass |
| `stopped` | the person stopped it |

Quitting the app never stops a loop (MC-237): it pauses as `appClosed`. Where the turn's run went on without the app (the background
background bot), the app takes it back as it starts and the loop goes on with it: the turn is one iteration with every run it had
(`earlierRuns`), its last answer is the report's, and the criteria are checked when it ends. Otherwise the person resumes it. A loop
that an earlier version ended as `person` at the quit is given its lost turn when its rounds are read.

## Stop reasons

`prepareFailed` (MC-136), `passed`, `maxIterations` (MC-456: `loopResume` runs it again, 다시 돌리기, like `person` and
`repairEnded` under MC-208: checked first, then repaired, on the same bot and worktree; `limits.maxIterations` becomes the rounds used
plus `roundBudget`, the limit it started with, which is written the first time and kept; MC-465: when the judge's last no had no turn
after it, the repair of that no goes first, except after `person` — MC-472: the person's own fix in the pane answered it, so
`personAnswered` is set and the folder is checked and judged first), `maxMinutes` (MC-150: no longer used: a loop has no time limit), `maxCost` (MC-132: no longer used: a loop has no cost limit for now; `limits.maxCostUsd`
is still read and written, the sheet no longer asks for it, and the cost shows without a limit), `budget` (the daily budget; only old records since MC-455, when the budget became a warning), `sameFailure` (the same failure twice, or MC-527 one from an earlier turn that came back after others in between: A, B, A, compared to the letter but for durations and clock times, as fewer failing tests or another case is progress; the history starts again whenever every criterion passed), `person`
(the person sent something to the pane or stopped its run), `repairEnded` (a turn failed or waits for the person), `paneClosed`,
`criterionUnrunnable` (MC-129: the baseline found a deciding criterion's command cannot run here at all — exit 127, a process that
could not start, npm without a package.json or the script, cargo without a Cargo.toml, go without a go.mod; the loop ends before the
goal is sent, so no turn is spent and the agent is not led to make the missing file up).

MC-273: a check (a loop's or the turn verification's) whose folder, or a folder above it inside the run folder, has a virtual
environment (a folder with its own `pyvenv.cfg` file) runs with that environment's `bin` (Windows `Scripts`) first on `PATH` and
`VIRTUAL_ENV` set; on Windows every spelling of `PATH` is replaced by the one value, under the name it had. A Python project the
sheet proposes is checked with its environment's Python when it has one (`.venv/bin/python -m pytest`, `../.venv/bin/python -m pytest`
for one at the top), else with `pytest`.

## Stop detail

MC-274: `stopDetail` is set whenever a loop ends other than `passed` (cleared when it goes on, and absent on records from before it):

```jsonc
"stopDetail": {
  "reason": "criterionUnrunnable",   // the stopReason
  "phase": "baseline",               // prepare | baseline | iteration | improve | judge
  "iteration": 3,                    // phase iteration: the turn it ended in or after
  "criteria": [{                     // criterionUnrunnable: those that could not run; sameFailure: those that failed again;
                                     // maxIterations, budget (and the old maxCost, maxMinutes): those still failing. At most 8.
    "id": "c2", "title": "Python 테스트", "command": "pytest", "cwd": "server",
    "exitCode": 127, "timedOut": false,
    "cause": "commandNotFound",      // commandNotFound | couldNotStart | noPackageJson | missingScript | noCargoToml | noGoMod | timedOut | failed
    "said": "sh: pytest: command not found", // the line that says it (≤ 300 characters)
    "output": "…"                    // the last 40 lines, ≤ 4,000 characters
  }],
  "command": "npm ci",               // prepareFailed: the worktree's setup command, when it was the one that failed
  "message": "…",                    // prepareFailed: why; repairEnded: how the turn ended ("error: …"); a judge's last refusal
  "output": "…",                     // prepareFailed: the end of the setup command's output
  "returnedRound": 1                 // sameFailure (MC-527): the earlier turn whose failure came back; absent when the last two failed alike
}
```

Every text in it is masked as the failure summary is (the host's secret redactor and the workspace's `worktree.env` values).
`paneClosed` and `person` carry only `phase` (and `iteration`). The phone gets it without any `output`. The criteria that failed in the
baseline keep their status and `evidence` from it (MC-274; before, a loop that stopped there had none).

## Page methods (the page calls; JSON in, JSON out; errors are strings)

| method | args | answer |
|---|---|---|
| `loopList` | `{}` | `{ "enabled": bool, "loops": LoopRecord[] }` newest first, at most 50 |
| `loopDraft` | `{ "paneId", "goal" }` | a `LoopRecord` in `draft`: its `criteria` proposed from the workspace's approved `verify` (one `verifyConfig` criterion per command, plus the browser check), each titled in plain words (MC-130: a verify one by its name, its `command` and `cwd` copied for the detail line only — it still runs the approved config by name; the browser check 화면에 오류가 없음), or without one (MC-129) the checks the folder's projects suggest as `command` criteria with their `cwd`, titled like "Rust 테스트가 모두 통과" (tests, L2; up to six suites, so a deeper app folder is not crowded out by shallower ones, and two that would read alike get their folder after the title: MC-131) then "JS/TS 타입 검사가 통과", "… 린트 검사가 통과", "Rust 빌드가 통과" (`npm run typecheck`, `npm run lint`, `cargo check`: L1, which the sheet leaves unticked while there are tests) (`npm test` where a package.json has a real test script, `cargo test` at the top-most Cargo.toml, `go test ./...`, `pytest`; root first, then up to three levels down), and its default `limits` |
| `loopStart` | `{ "workspaceId", "agent", "model"?, "goal", "criteria": Criterion[], "limits", "improve"?: {"lenses", "rounds"}, "judge"?: "auto"\|"off"\|agent, "propose"?: "ask"\|"auto"\|"off", "freshContext"?: boolean, "usePoints"?: false, "usageLimitFallback"?: "off"\|"auto"\|agent }` or, in a pane, `{ "paneId", "goal", "criteria", "limits", "freshContext"?: boolean }` | the started `LoopRecord`. Starting is the person's approval of the criteria; they are locked (hash) from here |
| `loopSetUsageLimitFallback` | `{ "id", "fallback": null \| "off" \| "auto" \| "claude" \| "codex" \| "gemini" }` | MC-227: updates a running or paused local loop's usage-limit continuation target live (requires Settings › Labs switch ON when enabling) |
| `loopAddNote` | `{ "id", "text", "from"?, "fromPaneId"? }` | v0.7.0: records a non-interrupting status note on a running or paused loop (`agentNotes`), posts a system note in the bot pane without stopping the loop, and returns `{ "loop": LoopRecord, "status": LoopStatusSummary }` |
| `loopPoints` | `{ "workspaceId" }` | MC-526: `{ "points": [{ "id", "text", "on", "given", "updatedAt" }], "most": 3, "comparison": { "with", "without" } }`; each side of the comparison is `{ "loops", "repairs", "rejections" }` in total |
| `loopPointSave` | `{ "id", "situation", "action" }` | the record: the point it found is saved as the person left it. Only while it is `proposed` |
| `loopPointDrop` | `{ "id" }` | the record, its point `dropped` (its text is not kept) |
| `loopPointSet` / `loopPointDelete` | `{ "workspaceId", "pointId", "on" }` / `{ "workspaceId", "pointId" }` | a saved point switched on or off, or deleted; answers as `loopPoints` |
| `loopProposalAnswer` | `{ "id", "proposalId"?, "accept"?: bool, "auto"?: bool }` | MC-573: the record after the person's word on a proposed direction (see Proposed directions). At least one of `accept` and `auto`; refused with `loop.host.error.proposalGone` when nothing waits for it |
| `loopPause` | `{ "id" }` | the record |
| `loopResume` | `{ "id" }` | the record |
| `loopStop` | `{ "id" }` | the record |
| `loopComplete` (alias `loopForget`) | `{ "id" }` | `{ "completed", "forgotten" }` (both the same bool). MC-249: 루프 완료 no longer drops the loop: it sets `completedAt` and the loop moves to the page's 완료 group with its report. A loop with its own bot whose pane is open asks first (a dialog), then closes that pane as the person would, so the bot, the agent pane and the worktree go; while its worktree holds unmerged work (or git cannot tell) the dialog offers only to discard it, and keeping it keeps the loop, the bot and the pane. `completed` is false when the person kept it. Refused for a loop that has not finished (`loop.host.error.notFinished`), while another loop runs or is paused in that pane, children branch from it, or (with nothing to discard) its agent works. A loop without `bot` (the CLI's) leaves the person's pane alone |
| `loopMerge` | `{ "id" }` | MC-248: merges the work of a passed loop's own bot. `{ "merged": true }` once merged; `{ "resolving": true, "said"? }` when the merge met a conflict and the bot was asked to resolve it (the merge step began); `{ "merged": false, "said"? }` when nothing was merged (the person cancelled the merge check, or git said why). Refused unless the loop passed with its own bot and is not merged or completed (`loop.host.error.notMergeable`), while a merge step runs or the loop itself runs (`loop.host.error.merging`), or while its agent works (`loop.host.error.busy`) |
| `loopDelete` | `{ "ids": string[] }` | `{ "deleted": n }`; MC-249: takes completed loops away for good (record, guard baseline, rounds) after one confirm dialog. Every id must be a completed loop (`completedAt`), else nothing is deleted (`loop.host.error.notCompleted`); `deleted` is 0 when the person cancels |
| `loopSetEnabled` | `{ "on": bool }` | `{ "enabled": bool }`; the same switch Settings › 일반 › 에이전트 창 › 루프 sets (off until switched on; out of 실험실 since 0.7.0, MC-244) |

Errors the page shows as they come: no such pane, the pane already has a running or paused loop, the pane is busy, no command
criterion, loops are off, a limit out of range (`loop.host.error.limits`; a mistyped limit is refused, never replaced by the default).

`loopPause` takes effect after the current turn and its checks; `loopStop` stops at once (the agent's turn that is running goes on as
an ordinary request; a check's command that is running is ended, MC-149).  `loopResume` on a paused loop checks the folder as it is first, then repairs; pressed while the record is still
`pausing`, it cancels the pause. A paused loop does not hold the pane: an ordinary request in it gets the usual verify.

## Proposed directions (MC-573)

개선 방향 제안: whether the request could serve its user better is looked at from the user's side, by another agent than the one that
works, and the person decides. A loop asks for it with `loopStart`'s `propose`: `ask` (a card each time), `auto` (each accepted as it
comes) or `off`; without the key it asks for none, so older callers, the CLI and a loop started on a connected computer get
none. `loops/loop_proposals.rs` in both crates.

- **When**: once before the goal's turn (`stage: "direction"`, `round: 0`; the criteria's baseline has run), and once at the start of each
  round of improvement whose lenses include `ux` (`stage: "improve"`), after the criteria passed. In the improve stage it takes the
  place of the working agent's own UX turn: each accepted proposal gets a turn of its own, before the other lenses.
- **Who**: the loop's `judge`, in the judge's order (`auto`: the first ready agent other than the one that works, else that one as
  `sameAgent`; `off` counts as `auto` here). It runs read-only in a copy of the work and is sent the goal, the criteria, the diff
  (secrets masked) and what the search found.
- **The web search** is a run of its own, once per loop (`research`): Claude or Codex, held to a web search in an empty folder, told the
  goal's text and nothing of the folder. When the person named an agent, only that one or the loop's own searches. A goal that changes
  nothing a person uses ends the look there (`outcome: "nothing"`). An address the search did not bring back is dropped from a proposal.
- **What it may change**: nothing by itself. The goal, the criteria, the limits and the guard stay. Accepted directions go into the goal
  request as reference and into what the judge looks at; an accepted improvement is kept or `reverted` as any other.

```jsonc
"proposals": {
  "autoAccept": false,           // 이 루프는 계속 자동 허용
  "items": [{ "id": "p1", "stage": "direction", "round": 0, "at": "…", "title": "…", "why": "…", "change": "…",
    "others": ["…"], "sources": [{ "name": "…", "url": "https://…", "lesson": "…" }],   // at most 3 of each look, 3 others, 4 sources
    "status": "waiting", "auto": true, "decidedAt": "…" }],                                // waiting | accepted | declined; auto: by the setting
  "asks": [{ "stage": "direction", "round": 0, "at": "…", "outcome": "found",               // found | nothing | unavailable (reason: why)
    "agent": "codex", "model": "…", "sameAgent": true, "costUsd": 0.05 }],                 // its cost counts in costUsd
  "research": "…", "judgedTree": "…"                                                        // the host's own
}
```

An improvement that carries out a proposal has its id as `proposal` (lens `ux`; one round can have several).

A proposal that waits pauses the loop (`pauseReason: "proposal"`). `loopProposalAnswer` with `proposalId` and `accept` answers one;
without `proposalId`, all that wait; `auto: true` accepts all that wait and every later one, `auto: false` turns that off and can be
said at any time while the loop has not finished. The loop goes on by itself once none waits. `loopResume` without an answer declines
what waits. A loop that goes on does not look again in a stage and round it looked in, and files the judge accepted before the pause
are not judged twice. With nobody able to look (`unavailable`), the loop goes on, and the UX lens is the working agent's own turn.

## A point for the next loop (MC-526)

다음 루프 개선: what one loop taught goes to the next loop of its project, once the person says so. It is not the improvement after a pass
(통과 후 개선), which changes the work of the same loop.

- **When**: after a loop ended `passed`, or `failed` by `maxIterations` or `sameFailure`, and only when something went wrong in it: a
  criterion failed after a turn, the judge said no, or an improvement was taken back. It is asked once per end (`askedRounds`: an end
  with no turn since the last one is not asked about again), and never again once the person saved or dropped the point. The loop's end waits for nothing.
- **Who**: the agent that judged last, else the loop's own agent. Nobody the loop did not use gets the record. It runs read-only in an
  empty folder for at most five minutes; what it is sent is the goal, the criteria, the failures and the saved points, secrets masked.
- **What counts**: the answer is `NONE` or one situation, one action and the facts it rests on. The host looks every cited fact up in the
  record; one that is not there drops the whole answer (`state: "nothing"`).
- **Saving**: nothing is stored outside the record before `loopPointSave`. A saved point is a project entry of the shared memory with the
  tag `loop-point` and `autoInject: false`, so no pane is given it; switched off it also has `loop-point-off`.
- **Use**: `loopStart` puts at most three into the goal request, the pinned ones first, then the newest, as reference below the goal and
  the criteria (`usedPoints`). `usePoints: false` leaves them out. The judge is never shown them, and they change no criterion, limit or guard.
- **Elsewhere**: phones and web clients read and answer the point of a finished loop (MC-578, see Mobile): both fields are sent, the point
  without `entryId`, `askedRounds` and `costUsd`. The list of saved points (`loopPoints`, `loopPointSet`, `loopPointDelete`) stays on the
  computer. A connected computer gets neither field and no such verb. A round's `asked` is the request as it was sent, so the goal
  turn's has the points the loop was given in it, there as here.

## Merge step (MC-248)

A conflict at the merge is a step of the loop, not the person's chore. `loopMerge` asks the merge check first (as the pane's merge does); on a conflict the host records `mergeStep` and goes on by itself:

```jsonc
"mergeStep": { "stage": "resolving", "attempt": 1, "startedAt": "…", "at": "…", "note": null, "failed": [] }
```

1. `resolving`: the bot is asked to bring the base into its branch, resolve the conflicts keeping both sides, and commit (the pane's own resolve prompt).
2. `checking`: when the bot's turn ends, the criteria are checked again in the bot's worktree (checklist criteria skipped; the guard is not run again, since bringing the base in changes locked config on purpose). The page's progress card shows it like a loop's check.
3. `repairing`: criteria that failed (`failed`, their ids) go back to the bot with the repair prompt; its turn ends in `checking` again.
4. `merging`: all passed: merged without asking again (the person already said yes). A new conflict starts `resolving` again.

`attempt` counts the bot's turns; after `MERGE_ATTEMPTS` (3) the step stops as `stuck` with `note` saying why (`loop.host.merge.gaveUp` and the failed criteria, `botEnded`, `notSent`, `notMerged`, or git's words). Merged: `mergeStep` is cleared with `mergedCommit` set. An app restart while a step runs leaves it `stuck` with `note: "appClosed"`; 다시 병합 (or 봇에게 충돌 해결 맡기기) starts it again. The bot's turns in a merge step skip the pane's own turn-end verification. The row chip says 충돌 해결 중 while the step runs.

## Rounds (MC-151)

`loopRounds { id }` answers `{ rounds: { <run id>: Round }, live: Round | null }`: what each turn (iteration or improvement, by its
`runId`) was asked (`asked`), planned (`plan`: the agent's own steps with their times and the files their snapshots saw changed), said on
the way (`said`), used (`uses` by kind, `helpers`), answered (`answer`), and changed (`files` between the snapshots `base` and `tree`, read
with `mightyCheckpointDiff`; `more` not listed), and the last result of each of the app's checks after it (`checks`). Texts are redacted
and cut. They are kept in `<data>/loop-rounds/<loop id>.json`, apart from `loops.json` (pushed whole on every change), and go with
`loopDelete`. A turn not kept (from before MC-151) is read from its pane while that is there. `live` is the turn under way.

The page draws the loop's turns as one line of time, the newest first and open: each judgement with the turn it came after, and why the
turn was asked for (the goal, the checks that had failed, the judge, the guard).

## Push

The host pushes `loops` whenever a record changes: `{ "kind": "loops", "loops": LoopRecord[] }` (the same list `loopList` answers).
The page keeps it in its store and draws the loop tab, the detail and the pane's band from it.

The pane's band comes from this list: the record whose `paneId` is the pane and whose `state` is `running` or `paused` (at most one).
The pane model is not changed.

## CLI

`mighty loop start <pane> --goal "…" [--check "name=command"]… [--max-iterations N] [--warn-minutes M] [--fresh-context]` (`--max-cost` and `--max-minutes` are refused, MC-149, MC-150: no loop is held to a cost or a time),
`mighty loop status [<id>]`, `mighty loop stop <id>`, `mighty loop note <id|@bot> <message> [--from <name>]` (JSON out, like the other `mighty` commands).

## v0.7.0: Usage-Limit Runs (MC-230), Peer Agent Messaging & Release Events

- **Usage-limit runs (MC-230)**: when a turn hits an agent usage limit (whether switching to a fallback agent in place or pausing the loop), the partial run is kept with its turn: in `earlierRuns` of the iteration or improvement that goes on from it, or, while the loop is paused, in `cutOff` until the turn that goes on takes it over. Their changes and cost count with that turn, and `LoopRecord::run_ids()` includes them, so usage-limit runs are never dropped from `loopRounds`, merge checks, or cost reconciliation. (`limitRuns` is an older record field that is still read but no longer written.)
- **Peer agent status messaging (`agentNotes`)**: other agents calling MCP `ask_bot` against a bot with an active loop (`running`/`paused`) are routed non-destructively to `post_agent_note()` (after releasing `host.view()` and enforcing `must_ask`/`may_ask`) instead of interrupting or killing the loop. `bot_answer` and `list_bots` surface structured `loopStatus` (`id`, `state`, `phase`, `iteration`, `criteriaPassed`/`criteriaTotal`, `waitsForMerge`, `unreadNotes`). Notes are redacted (including workspace `worktree.env` custom secrets), sanitized, and injected into subsequent repair/improvement prompts as non-authoritative `<agent-note>` context (capped at 20).
- **Lifecycle events & main-project release handoff**: finishing a loop emits structured automation events (`loop.passed`, `loop.failed`, `loop.stopped`, `loop.paused`), and merging a loop's worktree emits `loop.merged` (the fields of every loop event, with `branch`, `baseBranch` and `mergedCommit`), while intermediate turns of an active loop are suppressed from premature `bot.run.done`/`failed` chains (documented in [`docs/automation.md`](automation.md)). After merge, the desktop finish bar guides directly into main-project Git Workbench (push/tag/release), Project Tasks, and Work Map.
- **Security & reliability hardening**: `.cargo/config.toml` / `.cargo/config` are locked by the guard; `.rs` files count only Rust `#[ignore` skips (`count_skips_for`) so `Iterator::skip` never false-positives; `tests_ran` uses saturating arithmetic; local guard file scans reject symlinks/root escapes and bound RAM reads; `strip_steering()` removes all symlinks and additional agent instruction files; judge prompts redact `worktree.env` secrets; `guard_path()` validates `loop_id`; `StoreCell` persists `loops.json` outside the state lock with monotonic revision checks so concurrent saves never overwrite newer state with stale snapshots; evicted loop rounds are cleaned from disk; web/mobile sanitize display text against control/Bidi characters and prevent CommonMark fenced code block breakout on Markdown export.
- **Audit, MightyWork tasks, wiki & follow-up backlog**: recorded in [`docs/loops-v070.md`](loops-v070.md).

## v0.7.1: L5 Evidence Ladder, Rust Inline-Test Guard & Remote Resume Hardening (MC-246)

- **L5 evidence rung (`Level::L5`)**: `Level` now includes `L5` across the Rust engine (`mighty-delegation`), host validation (`src-tauri`), and web UI (`LoopReportSummary`). Criteria requiring `L5` reject starts without an independent judge (`loop.host.error.l5RequiresJudge`), refuse to silently pass when the judge is unavailable (`judgeWithheld`), promote passed L5 criterion evidence to `L5` on `Verdict::Met`, and surface `reachedLevel` / `l5Verified` (`L5`) in the report summary and Markdown export.
- **Per-test-name tracking for Rust inline tests (MC-246)**: `FileMark` records sorted Rust test function names (`test_names`, omitted from JSON when empty for baseline compatibility). Deleting a baseline inline Rust `#[test]` while adding an unrelated dummy test in another file now raises `testsRemoved`, while legitimately moving a test function into another `.rs` file preserves its name and stays clean.
- **Disabled Rust `#[cfg(...)]` test detection (MC-246)**: `count_skips_for` detects unconditionally false `#[cfg(...)]` expressions (`#[cfg(any())]`, `#[cfg(false)]`, `#[cfg(FALSE)]`, `#[cfg(not(all()))]`, `#[cfg(all(test, any()))]`) without false-positiving on legitimate predicates (`#[cfg(not(test))]`, `#[cfg(any(unix, windows))]`, `#[cfg(feature = "false")]`). Both local and SSH scans re-read baseline inline-test `.rs` files unconditionally so replacing `#[cfg(test)]` with `#[cfg(any())]` is always caught as `skipAdded`.
- **Remote `resume` switch enforcement (MC-246)**: both `loops::resume` and phone `POST /m1/loops/{id}/resume` (`phone_loops::check_with_enabled`) refuse `resume` with `loop.host.error.off` when the host's Loops switch is off, while `pause` and `stop` remain allowed.

## Persistence

`<data>/loops.json` (`{ enabled, loops }`, the newest 50; past that the oldest completed go, then the oldest finished), each loop's guard baseline in
`<data>/loop-guards/<id>.json`. On start the app reads it; a loop that was `running` comes back `paused` (`stopReason` unset), so the
person resumes it.

## Mobile (MC-158)

The host advertises the `loops` capability in `/m1/info`, advances `/m1/state`'s `loopsRevision` whenever any visible loop moves,
and serves three routes over the existing end-to-end encrypted `/m1/*` tunnel (no relay protocol changes or relay deployment needed):

| route | answer |
|---|---|
| `GET /m1/loops` | `{ "protocol": 1, "enabled": bool, "loops": LoopRecord[] }` filtered to the phone's allowed workspaces, enriched with `progress`, `workspace`, `branch`, `paneOpen` |
| `GET /m1/loops/{id}/rounds` | `{ "protocol": 1, "rounds": { <run id>: Round }, "live"?: Round }` (404 outside allowed workspaces) |
| `POST /m1/loops/{id}/{pause\|resume\|stop}` | the updated loop record (`resume` requires a non-legacy paired device, else 403 `legacyClient`) |

`POST /m1/loops/{id}/proposal` (MC-573, capability `loopProposals`) takes `loopProposalAnswer`'s `{ proposalId?, accept?, auto? }` and
answers with the updated record; `POST /m1/loops/start` takes `propose` with the same capability. Like `resume`, it is refused to a
legacy paired device.

`POST /m1/loops/{id}/point` (MC-578, capability `loopImprove`) takes `{ "save": true, "situation", "action" }` (each 1–400 characters) or
`{ "save": false }` and answers with the updated record; 409 `loop.host.error.pointGone` when no point waits. With the same capability a
draft names the saved points the loop would be given (`usedPoints: [{ id, text }]`), and `POST /m1/loops/start` takes `usePoints: false`;
a web client may then also send the start's `improve`, `judge`, `rubric` and `propose`.

`POST /m1/loops/{id}/merge` (MC-293) takes an empty body and answers `{ "id", "merge" }` with `loopMerge`'s answer; it is held to
the same allowed workspaces as the other verbs and, like `resume`, refused to a legacy paired device (403 `legacyClient`).

## Loops on a connected computer (MC-293)

A loop on a computer this one is connected to (remote mirror) runs there: its bot, checks, judge, worktree and merge. This computer
only watches and steers it through the mirror's loop routes (`docs/remote-workspaces.md`, "루프와 봇"), which the other computer
serves only while it allows full access or over its SSH tunnel. The host drives them through the phone's handlers above, as the
device `remote-mirror`.

| page method | args | answer |
|---|---|---|
| `remoteLoopList` | `{}` | `{ "groups": RemoteLoopGroup[] }` |
| `remoteLoopAction` | `{ "connectionId", "id", "verb": "pause"\|"resume"\|"stop"\|"note"\|"merge"\|"forget"\|"proposal", "body"? }` | the other computer's answer (`note`'s body is `{ "text" }`, `proposal`'s `loopProposalAnswer`'s without `id`) |
| `remoteLoopRounds` | `{ "connectionId", "id" }` | the other computer's `rounds` answer |
| `remoteLoopDraft` / `remoteLoopStart` | `loopDraft` / `loopStart`'s args (without `propose`), `workspaceId` the mirror workspace's | the record that computer drafted or started |

`RemoteLoopGroup` is `{ connectionId, hostName, live, enabled, loops: LoopRecord[], cut?, error? }`; each record carries
`remote: { connectionId, hostName }` and `remotePaneId` (the mirror pane of its bot, when shown here). The host pushes
`{ "kind": "remoteLoops", "groups" }` whenever a group moves. `live` is false while the connection is down: the page keeps the last
list, view only, and the next poll after it reconnects brings it up to date. `error` is the other computer's refusal (full access off).
The page keys a remote loop `remote:{connectionId}:{id}` so it never takes a local loop's place.

The phone sees these loops too, in `GET /m1/loops`, only while this computer's loops switch is on and the phone may see every
workspace: each with `id: "remote:{connectionId}:{id}"`, `computer`, `readOnly: true` and `paneOpen: false`. The phone names the
computer and shows no controls and no rounds for them.

## Locale keys

Host notes and errors use `loop.host.*`; the page's words use `loop.ui.*`; mobile-only words use `phone.loops.*`. Each side adds only its own prefix, in all four
`locales/*.json` (and the mirrors), so the two branches do not edit the same lines.
