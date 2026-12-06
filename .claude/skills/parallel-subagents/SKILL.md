---
name: parallel-subagents
description: Splits implementation work across background subagents, each in its own git worktree, then re-checks each branch, fast-forwards it into main, deletes the worktree and branch, and updates the tasks. The default way to build two or more tasks, or one task large enough to split. Use when the user asks to implement several tasks or a version's tasks, e.g. "0.7 일감 모두 구현해줘", "이 세 개 병렬로 진행해", "서브 에이전트로 해줘".
argument-hint: "[MC-123 MC-124 ...]"
---

# Parallel subagents

Each unit of work goes to one background subagent in its own worktree. The parent agent writes the briefs, re-runs every check on each
branch, merges, and cleans up. A subagent's report is a claim, not a result: nothing merges until the parent has checked it again.

A subagent's branch is not finished when it reports. It is finished when its commits are on `main`, its worktree and branch are deleted,
and its task (if it has one) has a comment and is in `qa`. Do all of this in the turn the report arrives. Do not wait for the user to ask: each
worktree holds 35–50 GB of build output.

## The checklist

Before step 1, make the task list (TaskCreate, or TodoWrite where the task tools are off) with these tasks, in this order and in these
words: 일감 정리, 브리프 작성, 에이전트 실행, 검사, 병합, 정리, 일감 갱신, 최종 확인. Mark a task in progress when you start it and
completed when it is done. Steps 4–7 repeat for each subagent. Keep the task in progress until the last subagent is through it.

## 1. 일감 정리 (the tasks)

- With the `mightywork` MCP server connected (project `MC`), every unit has a task. Look it up with `get_task`, or create it with
  `create_task`. Put the release it will ship in into both `version` and `tags`: the version in the `VERSION` file, or the next patch
  after it if `git tag` already has `v<VERSION>`. `update_task` `tags` replaces the whole list, so send the full list. Without MightyWork,
  write each unit's goal and checklist in the brief. In that case, skip the task updates in steps 1 and 7.
- Move each task to `in_progress` when its subagent starts, not before.
- Split by files. Two units that edit the same files can conflict, so run them one after the other, or give both to one subagent.
  Files every feature touches are fine to share: `locales/*.json`, `docs/i18n.md`, help pages, and registration lists such as
  `lib.rs` `mod` lines or the Tauri command list. They are resolved at merge (step 5).
- Three or four subagents at once is the practical limit. Start more only if the units are small.

## 2. 브리프 작성 (one brief per subagent)

The subagent knows only its brief. Write it from [brief-template.md](brief-template.md). Every brief has:

- the task key (if any), the goal, and the checklist items, copied in full. Do not just name the task.
- what is already decided: the design, the files to start from, and what is out of scope;
- what the other subagents running now own, so this one stays out of those files;
- the repository rules that apply: `.claude/rules/ui-cards.md`; locales (root `locales/*.json` is the source; copy it byte for byte to
  `mobile/src/locales/`); help pages (ko is the master); no `git stash`, `git add -A`, rebase or push;
- the exact checks from step 4, which must pass before it reports;
- `git merge main` (never rebase) right before reporting, so the branch fast-forwards;
- to report as its final text message: what it built, its commits, check results, limits, and what needs a manual check. It writes no
  report file.

## 3. 에이전트 실행 (launch)

- Agent tool: `subagent_type: "general-purpose"`, `isolation: "worktree"`, `run_in_background: true`. Send all the calls in one message
  so they run together. Each gets `.claude/worktrees/agent-<id>` on branch `worktree-agent-<id>`.
- Inside Mighty Code, `mcp__mighty-delegation__delegate` can be used instead when it has free slots. Merged children still count toward its
  cap of three, and only the user can close a child card. If `delegate` refuses with `width_cap`, use the Agent tool. Merge a delegation
  child with its `merge` tool, never by cherry-picking.
- Do not poll. A notification arrives when each subagent finishes. Meanwhile, do other work or review the other branches.
- When `main` moves (another branch merged), `SendMessage` each running subagent: "main moved; run `git merge main` before you report."

## 4. 검사 (re-check in the subagent's worktree)

When a subagent reports, run every check yourself in its worktree (`cd .claude/worktrees/agent-<id>`). Do not trust the report's
results:

```bash
git merge-base --is-ancestor main HEAD && git log --oneline main..HEAD
cd native/tauri && cargo fmt --all --check \
  && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo test --workspace --no-fail-fast -- \
       --skip install_on_quit_waits_for_the_app_but_not_for_its_headless_children \
       --skip a_wake_calls_back_until_the_subscription_ends \
       --skip a_windows_host_refuses_codex_and_antigravity_until_the_switch_is_on
cd native/windows/web && npx tsc --noEmit && npx vitest run
cd mobile && npx tsc --noEmit            # only when mobile/ changed
node scripts/check-locales.js --check
node scripts/help/build.mjs --check
```

- The skipped tests depend on this machine, not on the change. CI runs `cargo fmt --check`: a fmt failure blocks the release.
- A test that fails only under load (two `cargo test` runs at once) and passes three times alone, in a crate the branch did not touch,
  is a flake. Say so in the task comment.
- Read the diff (`git diff main...HEAD`). Read every line of code that handles secrets, paths, processes, network input or permissions.
  For a large or risky branch, also run a read-only reviewer (`oh-my-claudecode:code-reviewer` or `security-reviewer`) on the diff.
- A real problem: `SendMessage` the subagent with the failure and let it fix the problem in its worktree. Fix it yourself only if it is a
  line or two. Then check again.

## 5. 병합 (merge)

```bash
cd /path/to/repo && git switch main && git merge --ff-only worktree-agent-<id>
```

- If `--ff-only` refuses, the branch is behind `main`. Have the subagent run `git merge main` (or run it yourself in the worktree), check
  again, then merge. Never rebase, cherry-pick or force anything.
- Conflicts in shared files: keep both sides. For `docs/i18n.md` and other generated files, take `main`'s copy and run the generator again.
  Then copy the root locales to `mobile/src/locales/` again.
- Local commits only. Push only as part of a release.

## 6. 정리 (cleanup, in the same turn as the merge)

```bash
cd /path/to/repo
find .claude/worktrees/agent-<id> -maxdepth 3 -name node_modules -type l -delete   # untracked symlinks block removal
git worktree remove -f -f .claude/worktrees/agent-<id>                            # agent worktrees are locked
git branch -d worktree-agent-<id>                                                 # -d: refuses if not merged
git worktree prune
```

- If `git branch -d` refuses, the branch is not merged. Stop and find out why. Never use `-D` to get past it.
- Check: `git worktree list` and `git branch --list 'worktree-agent-*'` no longer show it.
- The Agent tool deletes only worktrees with no changes. Anything with a commit is yours to remove.
- Delegation children: after `merge`, tell the user which child cards to close in the app.

## 7. 일감 갱신 (update the task)

MightyWork only. Without it, put the same content in the report in step 8.

- `check_items` for the items actually done. Leave the rest unchecked, and give the reason in the comment.
- `add_comment`: what was built (main files), the merge commits, the check results with numbers, limits and what was left out, and what
  the user should check by hand.
- `update_task` `stage: "qa"`. Finished work waiting for the user goes to `qa`, not `review` or `done`.

## 8. 최종 확인 (after the last merge)

- Run the step 4 checks once more on `main`. Each branch passed alone, but together they can still break something.
- `git worktree list` shows no `agent-*` worktree left from this round.
- If the user is on the Mac app, build it with `scripts/build-tauri-macos.sh` and stage it with `scripts/install-macos.sh`, which installs
  when the app quits. Never start a second copy of the app.
- Report to the user in their language: each task with its result, what was left out, which manual checks to run, which delegation child
  cards to close, and that the worktrees are deleted.
