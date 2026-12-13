# Checks

The checks a change must pass before it merges into `main`. The `parallel-subagents` skill (plugin `mighty-workflow@mightycode`) and its
briefs use this file. Run each check from the repository root, or from the worktree root for a subagent's branch.

```bash
(cd native/tauri && cargo fmt --all --check \
  && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo nextest run --workspace --no-fail-fast -- \
       --skip install_on_quit_waits_for_the_app_but_not_for_its_headless_children \
       --skip a_wake_calls_back_until_the_subscription_ends \
       --skip a_windows_host_refuses_codex_and_antigravity_until_the_switch_is_on \
  && cargo test --workspace --doc)
(cd native/windows/web && npx tsc --noEmit && npx vitest run)
(cd mobile && npx tsc --noEmit)          # only when mobile/ changed
node scripts/check-locales.js --check
node scripts/help/build.mjs --check
```

- The three skipped tests depend on the machine, not on the change.
- `cargo nextest` runs the test binaries side by side, as CI does (MC-317; about a minute on the Mac where `cargo test` took 20).
  Install it once with `brew install cargo-nextest` or `cargo install cargo-nextest --locked`. It runs no doctests, so
  `cargo test --workspace --doc` follows it. `cargo test --workspace` with the same skips still runs every test, one binary at a time.
- CI runs `cargo fmt --check`. A format failure blocks the release.
- In `mobile`, errors from a stale `.expo/types` about `/loops` routes are not real. Delete `.expo/types` and run the check again.

## Headless checks on macOS

Use Chrome for Testing via `"$MIGHTY_CHROME_FOR_TESTING"` with a fresh temporary `--user-data-dir` for each run. Do not launch
regular Google Chrome for screenshots or automated checks. macOS can attribute Chrome's app changes to Mighty Code.
If the executable is missing, avoid `agent-browser` auto-discovery, which can launch regular Chrome. Use the built-in
browser check or suggest `agent-browser install`.

## Files every feature touches

Add only your own entries. Do not reorder or reformat the others.

- `locales/{en,ja,ko,zh}.json` is the source for user-facing text. Copy each file byte for byte to `mobile/src/locales/`, then run
  `node scripts/check-locales.js`. For `docs/i18n.md`, take `main`'s copy at merge and run the script again.
- Help pages: `ko` is the master. Update `ko` first, then the other languages, then run `node scripts/help/build.mjs`.
- Rust `mod` lines in `lib.rs` and the Tauri command list.

## After the last merge (macOS)

Build the app with `scripts/build-tauri-macos.sh`. Stage it with `scripts/install-macos.sh`, which installs it when the running app quits.
Never start a second copy of the app, and do not run GUI smoke tests.
