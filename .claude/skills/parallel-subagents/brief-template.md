# Subagent brief template

Copy this, fill in every `<...>`, and delete lines that do not apply. The brief is all the subagent knows. Paste the task text in full;
do not just name the task.

---

You are implementing **<MC-123>: <title>** in the Mighty Code repository. You work in your own git worktree, on your own branch. Other
agents are working on other tasks in their own worktrees at the same time.

## Goal

<What the user should be able to do when this is done, in one or two sentences.>

## Requirements (from MC-123, in full)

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
- <MC-124>: <files or directories>
- <MC-125>: <files or directories>

Shared files (`locales/*.json`, `docs/i18n.md`, help pages, `lib.rs` `mod` lines, the Tauri command list): add only your own entries. Do not
reorder or reformat other entries.

## Repository rules

- UI: no colored left-border stripes on cards (`.claude/rules/ui-cards.md`). Use a uniform 1px border and a status dot.
- Text the user sees goes into `locales/{en,ja,ko,zh}.json` (the source). Copy each file byte for byte to `mobile/src/locales/`. Then run
  `node scripts/check-locales.js`.
- Help pages: ko is the master. Update ko first, then the other languages. Then run `node scripts/help/build.mjs`.
- Git: commit in small steps with clear messages. Never `git stash`, `git add -A`, rebase, force or push. Add files by name.

## Before you report

1. `git merge main` (not rebase). Resolve any conflict by keeping both sides.
2. Every check below passes:

```bash
cd native/tauri && cargo fmt --all --check \
  && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo test --workspace --no-fail-fast -- \
       --skip install_on_quit_waits_for_the_app_but_not_for_its_headless_children \
       --skip a_wake_calls_back_until_the_subscription_ends \
       --skip a_windows_host_refuses_codex_and_antigravity_until_the_switch_is_on
cd native/windows/web && npx tsc --noEmit && npx vitest run
cd mobile && npx tsc --noEmit        # if you changed mobile/
node scripts/check-locales.js --check
node scripts/help/build.mjs --check
```

3. Everything is committed (`git status` is clean).

## Report

Write no report file. Your final message is the report:
- what you built, by checklist item (done / not done and why);
- your commits (`git log --oneline main..HEAD`);
- each check with its result (for example, test counts);
- limits, shortcuts and anything left out;
- what a person should check by hand in the app.
