---
name: release
description: Releases Mighty Code with scripts/release.py, the notes written by the release-notes agent and a failed CI run read by the ci-failure agent. Use when the user asks for a release, e.g. "릴리즈 해", "0.4.56 릴리즈해 줘", "release".
argument-hint: "[version]"
---

# Release

`docs/release.md` is the procedure: what every step checks and every option. This is the order this repository runs it in.

## Before anything

- On `main`, clean tree, up to date with `origin/main` (`git status`, `git fetch`).
- Windows and phone parity is done for what ships: ask the user when you cannot tell.
- The version: the one the user named, else the next patch after `VERSION`. Say which before step 1.
- The user asked for this release: that is what allows the `--yes` steps. Without it, run none of them.

## The checklist

Before step 0, make the task list with one task per step below (TaskCreate, or TodoWrite where the task tools are off), in this order and
in these words: 릴리스 PR, 점검, 노트 작성, 버전 커밋, 푸시, CI와 APK, 노트 검토, CI 실패 수정, 배포, 맥 업데이트. Mark a task in progress when you start
its step and completed when it is done (one that does not apply, such as 7 when CI passed, is completed when you pass it). Mighty Code's
role view draws each task as a card on the request's spine, with the agents and background commands started during it beside it.

## Step 0: the release PR (before the release commit)

The unreleased commits go through a PR first, so CI and review see the same tree before `release.py` writes the release commit. Skip
this step only when there is nothing on `main` past `origin/main` and no unreleased commit since the last `(release) x.y.z:` commit.

1. `git switch -c release/<version>`. Do not push it yet.
2. Review first, locally, before the PR exists: a review fix pushed while the PR's CI runs restarts that CI. Review
   `git diff origin/main...release/<version>` with the best toolkit installed, checked in this order (the user's choice):
   - **pstack** (`~/.claude/plugins/cache/*/pstack` exists): pstack's `interrogate` skill on the branch diff (adversaries on different
     models; only findings proven by a run survive; it reports, it does not fix).
   - **else omc** (`~/.claude/plugins/cache/*/oh-my-claudecode` exists): `oh-my-claudecode:interrogate` on the diff.
   - **else**: a read-only review agent (`oh-my-claudecode:code-reviewer` or general-purpose) on the diff.

   Fix real findings on the branch and commit them.
3. Then run every local check in one go: `python scripts/release.py preflight` as a background command. Each fix commit on an
   open PR restarts its CI (~90 minutes; 0.7.6 restarted four times for the style freeze, cargo fmt, the Mac build and Tauri).
   It runs the style freeze, locales, design tokens, help build, the scripts' tests, the page's typecheck and tests, the Claude
   mod, the source guards, cargo fmt, clippy and cargo test, the phone, relay, web and account server checks when
   their folders changed, and the web-to-computer connection checks (e2e, MC-532), which no CI job runs. It runs
   them all and prints what failed, with the CI job each mirrors and its log in `release/preflight/`. Fix, commit and run it
   again until it passes. Run it in full before the PR: `--skip-tests` (no cargo test) is only for a quick rerun after a fix
   that cannot touch Rust tests. While it fails, do not push and do not open the PR.
4. Then `git push -u origin release/<version>` and `gh pr create --base main` by hand. Do not use gstack's `/ship`: it bumps VERSION and
   writes CHANGELOG, which `release.py` and the `release-notes` agent own. Body: why, what changed, scope, blast radius, the review
   and local checks already run (preflight's result). Never touch VERSION, CHANGELOG or TODOS.md here.
5. Watch the PR's CI with `python scripts/release.py pr-watch <n>` as a background command (not `gh pr checks --watch`, which returns
   only when every check is done, so an early failure waits for the slowest job). It stops at the first failed check with its name and
   link: hand that run to the `ci-failure` agent right away. Drive the PR with the same toolkit: pstack's `poteto-mode` Babysit
   playbook in `drive` mode (conflicts → threads → CI; one fresh build for a flake; never rebase, force-push or merge; read the
   playbook from the plugin and follow it; Cursor-only steps such as Bugbot, Cursor cloud verifiers and `/deslop` are skipped with a
   note), else `oh-my-claudecode:babysit`, else the `ci-failure` agent for each failed run.
6. Fix the PR's own CI failures on the branch, run `preflight` again, push, and run `pr-watch` again. Read the `Perf budget` comment
   the PR gets (MC-304; it only warns): a metric worse on the same runner image as the baseline is recorded as an MC task before the
   merge. A Mac-only warning counts only if it comes back when `perf.yml` runs again on the branch (Mac jobs vary between VMs). A
   failure that also fails on runs without the PR's commits is not the PR's: record it as an MC task and say so.
7. Merge by fast-forwarding, and do not push main: `git switch main && git merge --ff-only release/<version>`. `release.py check`
   accepts the unpushed merge when main's tip is the passing PR's tip, and `release.py push --yes` sends the merge and the release
   commit in one push, so main's CI runs once, on the release commit (GitHub runs a push's workflows only for the pushed head; a
   separate main push would run the PR's tree again, and the self-hosted Mac runner takes one job at a time, so the release
   commit's macOS jobs would wait behind it). The PR reads merged after that push. The user's release request is the merge
   decision; with no release request, stop at merge-ready and ask.

## Steps

1. `python scripts/release.py check --version <version>` makes the two note templates.
2. Start the `release-notes` agent in the background with the version, and go on.
3. `python scripts/release.py version --summary "<one line>"` makes the release commit (not pushed).
4. `python scripts/release.py push --yes` (the one main push: the release PR's merge and the release commit together).
5. Start these as background commands, side by side:
   - `python scripts/release.py ci`
   - only when the phone app changed since the last release (`git diff --stat <last "(release) x.y.z:" commit> -- mobile`):
     first `python scripts/release.py phone` (with `GOOGLE_SERVICES_JSON` set). It compares mobile/'s runtime fingerprint with
     the published APK's; when they match it has CI (`phone-update.yml`) build and sign the bundle and shows the upload plan
     without uploading. When it stops with "네이티브 부분이 바뀌었습니다" or finds no published fingerprint, build the EAS preview APK in
     `mobile/`: `npx eas-cli build -p android --profile preview --non-interactive` (with `--local --output release/<version>/app.apk`
     to build it on this machine). When the fingerprints match, build no APK; the bundle goes out in step 8.
6. When the notes agent reports, read both note files and correct what needs it.
7. CI failed: hand the run to the `ci-failure` agent, fix the cause, commit and push the fix, then `python scripts/release.py ci --commit <fix sha>` in the background again.
   `ci` itself reruns jobs GitHub cancelled for want of a hosted runner, once; when it stops with "GitHub 러너 부족", nothing needs fixing: run `ci` again later.
8. When the notifications say CI (and the APK) are done, in order: `download` → `manifest` (with `--apk <path>` for a new APK) → `page` (show its diff) → `upload --dry-run` → `upload --yes` → `github --yes` → `verify` → `phone --yes` when step 5 found a JavaScript-only phone change (CI builds and signs again, then it uploads to R2 and checks the Worker).
   For every release, download `MightyCode-macos-help-shots` from the same macOS run into an empty folder. If a CI fix's push run skipped capture, use an existing successful full `native-macos.yml` run (`full=true`) whose `headSha` matches `state.json`'s `data.buildCommit` exactly. Stop help publication if no matching capture exists (see `docs/release.md`).
   Run `node scripts/help/build.mjs --shots <dir>`, then `scripts/help/upload.sh --dry-run` and `scripts/help/upload.sh`. Check the app version and screenshots on all four public help pages.
9. Offer to update this Mac's app to the new version (its own update, which restarts the app); only on the user's yes.
