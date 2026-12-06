# Subagent brief template

Copy this, fill in every `<...>`, and delete lines that do not apply. The brief is all the subagent knows. Paste the task text and the
project rules in full; do not just name them.

---

You are implementing **<TASK-123>: <title>** in the <project> repository. You work in your own git worktree, on your own branch. Other
agents are working on other tasks in their own worktrees at the same time.

## Goal

<What the user should be able to do when this is done, in one or two sentences.>

## Requirements (from <TASK-123>, in full)

<Paste the task description.>

Checklist:
- [ ] <item 1>
- [ ] <item 2>

## Already decided

- Design: <the approach, the data shape, where it lives>
- Start from: <files or functions to read first>
- Out of scope: <what not to build>

## Stay out of

Other agents own these right now. Do not edit them:
- <TASK-124>: <files or directories>
- <TASK-125>: <files or directories>

Files every feature touches (<from .claude/rules/checks.md, e.g. locale files, module lists>): add only your own entries. Do not reorder
or reformat the other entries.

## Project rules

<Paste the rules that apply from .claude/rules/*.md, CLAUDE.md or AGENTS.md: UI, text and i18n, docs, coding style.>

Git: commit in small steps with clear messages. Never `git stash`, `git add -A`, rebase, force or push. Add files by name.

## Before you report

1. `git merge main` (not rebase). Resolve any conflict by keeping both sides.
2. Every check below passes:

```bash
<paste the checks from .claude/rules/checks.md, or from CI and the package scripts>
```

3. Everything is committed (`git status` is clean).

## Report

Write no report file. Your final message is the report:
- what you built, by checklist item (done / not done and why);
- your commits (`git log --oneline main..HEAD`);
- each check with its result (for example, test counts);
- limits, shortcuts and anything left out;
- what a person should check by hand.
