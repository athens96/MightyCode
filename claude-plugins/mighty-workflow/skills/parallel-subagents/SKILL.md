---
name: parallel-subagents
description: Splits implementation work across background subagents, each in its own git worktree, then re-checks each branch, fast-forwards it into the main branch, deletes the worktree and branch, and updates the tasks. The default way to build two or more tasks, or one task large enough to split. Use when the user asks to implement several tasks or a version's tasks, e.g. "0.7 일감 모두 구현해줘", "이 세 개 병렬로 진행해", "서브 에이전트로 해줘", "implement these issues in parallel".
argument-hint: "[task keys ...]"
---

# Parallel subagents

Each unit of work goes to one background subagent in its own worktree. The parent agent writes the briefs, re-runs every check on each
branch, merges, and cleans up. A subagent's report is a claim, not a result: nothing merges until the parent has checked it again.

A subagent's branch is not finished when it reports. It is finished when its commits are on the main branch, its worktree and branch are
deleted, and its task (if it has one) has a comment and is moved on. Do all of this in the turn the report arrives. Do not wait for the
user to ask: each worktree holds a full copy of the build output, often tens of gigabytes.

## The project's own rules

Read these before step 1. They decide the checks and the rules each brief repeats:

- `.claude/rules/checks.md`, when the repository has one: the exact checks, the tests to skip, files every feature touches, and steps
  after the last merge. It wins over the defaults below.
- `.claude/rules/*.md`, `CLAUDE.md`, `AGENTS.md`, `CONTRIBUTING.md`: coding, UI, i18n and git rules.
- Without a checks file: what CI runs (`.github/workflows/*`, `.gitlab-ci.yml`) and the package scripts (`package.json`, `Cargo.toml`,
  `Makefile`, `pyproject.toml`). Use format, lint, type checks and tests. If you still cannot tell, ask the user once and suggest saving
  the answer to `.claude/rules/checks.md`.

## The checklist

Before step 1, make the task list (TaskCreate, or TodoWrite where the task tools are off) with these tasks, in this order and in these
words: 일감 정리, 브리프 작성, 에이전트 실행, 검사, 병합, 정리, 일감 갱신, 최종 확인. (Use English words if the user writes in English:
tasks, briefs, launch, check, merge, clean up, update tasks, final check.) Mark a task in progress when you start it and completed when it
is done. Steps 4–7 repeat for each subagent. Keep the task in progress until the last subagent is through it.

## 1. 일감 정리 (the tasks)

- When the project tracks work with a tool you can reach, every unit has a task in it. Examples are an MCP server such as MightyWork
  (`get_task`, `create_task`) and GitHub Issues through `gh`. Look up or create the task. Record the release it will ship in if the
  project does that. Move the task to in progress when its subagent starts, not before. Without a tracker, write each unit's goal and
  checklist in its brief, and put the results in the final report.
- Split by files. Two units that edit the same files can conflict, so run them one after the other, or give both to one subagent. Files
  that every feature touches are fine to share. Examples are locale files, generated docs and registration lists such as module lists
  and route or command tables. They are resolved at merge (step 5).
- Three or four subagents at once is the practical limit. Start more only if the units are small.

## 2. 브리프 작성 (one brief per subagent)

The subagent knows only its brief. A worktree holds only tracked files, so a `CLAUDE.md` kept out of git is not there. Write each brief
from [brief-template.md](brief-template.md). Every brief has:

- the task key (if any), the goal, and the checklist items, copied in full. Do not just name the task.
- what is already decided: the design, the files to start from, and what is out of scope;
- what the other subagents running now own, so this one stays out of those files;
- the project rules that apply, pasted, not just named;
- the exact checks from step 4, which must pass before it reports;
- `git merge <main branch>` (never rebase) right before reporting, so the branch fast-forwards;
- no `git stash`, `git add -A`, rebase, force or push;
- to report as its final text message: what it built, its commits, check results, limits, and what needs a manual check. It writes no
  report file.

## 3. 에이전트 실행 (launch)

- Agent tool: `subagent_type: "general-purpose"`, `isolation: "worktree"`, `run_in_background: true`. Send all the calls in one message
  so they run together. Each gets `.claude/worktrees/agent-<id>` on branch `worktree-agent-<id>`.
- Inside the Mighty Code app, `mcp__mighty-delegation__delegate` can be used instead. It has no limit on open children. If
  `delegate` refuses (for example low disk), use the Agent tool. Merge a delegation child with its
  `merge` tool, never by cherry-picking.
- Do not poll. A notification arrives when each subagent finishes. Meanwhile, do other work or review the other branches.
- When the main branch moves (another branch merged), `SendMessage` each running subagent: "main moved; run `git merge main` before you
  report."

## 4. 검사 (re-check in the subagent's worktree)

When a subagent reports, run every check yourself in its worktree (`cd .claude/worktrees/agent-<id>`). Do not trust the report's
results.

```bash
git merge-base --is-ancestor main HEAD && git log --oneline main..HEAD   # up to date with main, and what it adds
# then every check from .claude/rules/checks.md, or from CI and the package scripts
```

- Run the format check as well as the tests. CI usually runs it, and a format failure blocks the release.
- A test that fails only under load (two test runs at once) and passes three times alone, in code the branch did not touch, is a flake.
  Say so in the task comment.
- Read the diff (`git diff main...HEAD`). Read every line of code that handles secrets, paths, processes, network input or permissions.
  For a large or risky branch, also have a read-only reviewer agent review the diff.
- A real problem: `SendMessage` the subagent with the failure and let it fix the problem in its worktree. Fix it yourself only if it is a
  line or two. Then check again.

## 5. 병합 (merge)

```bash
cd <repo root> && git switch main && git merge --ff-only worktree-agent-<id>
```

- If `--ff-only` refuses, the branch is behind main. Have the subagent run `git merge main` (or run it yourself in the worktree), check
  again, then merge. Never rebase, cherry-pick or force anything.
- Conflicts in shared files: keep both sides. For generated files, take main's copy and run the generator again.
- Commit locally. Push only when the user or the project's release process says so.

## 6. 정리 (cleanup, in the same turn as the merge)

```bash
cd <repo root>
find .claude/worktrees/agent-<id> -maxdepth 3 -name node_modules -type l -delete   # untracked symlinks block removal
git worktree remove -f -f .claude/worktrees/agent-<id>                            # agent worktrees are locked
git branch -d worktree-agent-<id>                                                 # -d: refuses if not merged
git worktree prune
```

- If `git branch -d` refuses, the branch is not merged. Stop and find out why. Never use `-D` to get past it.
- Check: `git worktree list` and `git branch --list 'worktree-agent-*'` no longer show it.
- The Agent tool deletes only worktrees with no changes. Anything with a commit is yours to remove.
- Delegation children: the app discards a child by itself after `merge` (pane, worktree and branch). Discard a child that only reported
  and committed nothing with the `discard` tool. It refuses a child with anything unmerged; leave that one, and tell the user why.

## 7. 일감 갱신 (update the task)

With a tracker only. Without one, put the same content in the report in step 8.

- Check off the items actually done. Leave the rest unchecked, and give the reason in the comment.
- Comment: what was built (main files), the merge commits, the check results with numbers, limits and what was left out, and what the
  user should check by hand.
- Move the task to the stage for "done, waiting for the user's check" (for example `qa`), not straight to done.

## 8. 최종 확인 (after the last merge)

- Run the checks once more on main. Each branch passed alone, but together they can still break something.
- `git worktree list` shows no `agent-*` worktree left from this round.
- Run the after-merge steps from `.claude/rules/checks.md`, if it lists any (for example staging a local build of the app).
- Report to the user in their language: each task with its result, what was left out, which manual checks to run, which delegation
  children are left and why, and that the worktrees are deleted.
