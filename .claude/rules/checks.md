# Checks

The checks a change must pass before it merges into `main`. The `parallel-subagents` skill (plugin `mighty-workflow@mightycode`) and its
briefs use this file. Run each check from the repository root, or from the worktree root for a subagent's branch.

```bash
(cd native/tauri && cargo fmt --all --check \
  && cargo clippy --workspace --all-targets -- -D warnings \
  && cargo nextest run --workspace --no-fail-fast \
  && cargo test --workspace --doc)
(cd native/windows/web && npx tsc --noEmit && npx vitest run)
(cd mobile && npx tsc --noEmit && npx jest)          # only when mobile/ changed
# only when mobile/package-lock.json changed: CI installs it with npm 10, which refuses locks npm 11 takes (MC-608; preflight runs it too)
(D=$(mktemp -d) && cp mobile/package.json mobile/package-lock.json "$D" && cd "$D" && npx -y npm@10.9.9 ci --dry-run --ignore-scripts)
for d in relay relay/cloudflare phone-updates; do (cd $d && npx tsc --noEmit && npm test); done   # only when that folder changed
(cd mods/mighty-bridge/tests && npm run check)       # only when mods/ changed
python3 -B -m unittest discover -s scripts/tests     # only when scripts/ changed; test_visual_review needs Pillow
# web: only when web/ or its inputs changed (see below); auth: when auth/, scripts/deploy-web.sh or its checks changed. Install first in a new worktree.
node scripts/install-web.mjs web && node scripts/install-web.mjs auth   # web also needs native/windows/web's npm ci
(cd web && node_modules/.bin/tsc --noEmit && node_modules/.bin/vite build && node_modules/.bin/vitest run) && node web/qa/bundle.mjs
(cd auth && cargo fmt --all --check && cargo clippy --locked --all-targets -- -D warnings \
  && cargo build --locked --bins && cargo test --locked \
  && node_modules/.bin/tsc --noEmit && node --test test/*.test.ts) \
  && node auth/deploy/oracle/runtime-check.mjs \
  && python3 -B -m unittest discover -s auth/deploy/oracle/tests
node scripts/check-locales.js --check
node scripts/check-design-tokens.js --check
node scripts/help/build.mjs --check
```

- CI skips three tests that failed under a hosted runner's load (`--skip` in the `native-*.yml` workflows). They run here (MC-539).
- `cargo nextest` runs the test binaries side by side, as CI does (MC-317; about a minute on the Mac where `cargo test` took 20).
  Install it once with `brew install cargo-nextest` or `cargo install cargo-nextest --locked`. It runs no doctests, so
  `cargo test --workspace --doc` follows it. `cargo test --workspace` still runs every test, one binary at a time.
- A Rust test that cannot run here (no git, `sandbox-exec`, `uv`, IPv6, link right) passes with a line `SKIPPED <test>: <reason>`
  (`mighty_test_skip::skipped!`). After a nextest run, `grep -o 'SKIPPED .*' native/tauri/target/nextest/default/junit.xml` lists them;
  with `MIGHTY_TEST_REQUIRE_TOOLS=1` they fail instead, as in the release preflight on the Mac. CI does not set it (MC-544).
- CI runs `cargo fmt --check`. A format failure blocks the release.
- The web client (`web/`) builds from `locales/`, `native/windows/web/src/` (its packages too: the flow view, MC-503), `native/contracts/fixtures/`
  and `mobile/src/api/`, so run the web line when any of them changed too (MC-498; CI: `web.yml`). Both need Node 24.15+ (24.x) or 26+;
  the Rust account service (`auth/`) uses Node for client interoperability tests. Build both executables before running them.
  Rust tests use OpenSSL development headers through pkg-config. See `auth/README.md` for the local checks.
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

Build the app with `scripts/build-tauri-macos.sh`, signed like the releases: set `MIGHTY_CODESIGN_IDENTITY` to the
"Developer ID Application: ..." name that `security find-identity -v -p codesigning` lists. With another identity macOS refuses the
permissions the person already gave to the release (screen recording, accessibility, folders; MC-547). Stage it with `scripts/install-macos.sh`, which installs it when the running app quits.
Never start a second copy of the app, and do not run GUI smoke tests.
