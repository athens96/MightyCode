"""Run the container release commands with a local command recorder instead of Docker or a network."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


KIT = Path(__file__).resolve().parents[1]
SETUP = (KIT / "setup.sh").read_text()
RUN_RELEASE = SETUP[SETUP.index("files=(-f compose.yaml)"):]
MOCKS = r"""
set -euo pipefail
root="$HOME/state"
prepare_host() { mkdir -p "$root"; }
WEB_HOST=test.example
fail() { echo "$1" >&2; exit 1; }
docker() {
  echo "$*" >> "$HOME/actions"
  case "$*" in
    'image ls --quiet mighty-auth:'*) if [[ $missing != auth && $missing != both ]]; then echo auth; fi ;;
    'image ls --quiet mighty-web:'*) if [[ $missing != web && $missing != both ]]; then echo web; fi ;;
    'compose -f compose.yaml ps --all --quiet') if [[ $stopped == yes ]]; then echo stopped; fi ;;
    'image inspect -f {{json .Config.Cmd}} mighty-auth:legacy') echo '["node","src/main.ts"]' ;;
    'image inspect -f {{json .Config.Cmd}} mighty-auth:current') echo '["/app/mighty-code-auth"]' ;;
    'image inspect -f {{.Id}} mighty-auth:current') printf 'sha256:%064d\n' 1 ;;
    'run '*' mighty-auth:legacy grep '*) [ "$old_node" = no ] ;;
    'run '*) [ "$fail_backup" = no ] ;;
  esac
}
curl() {
  case "$*" in
    */healthz) echo '{"ok":true}' ;;
    *) echo "X-Mighty-Build: $RELEASE$suffix" ;;
  esac
}
"""


class Container(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "state"
        self.root.mkdir()
        (self.root / "domain").write_text("test.example")
        (self.root / "signing.pem").write_text("synthetic key")
        (self.root / "db").mkdir()
        (self.root / "db/account.sqlite").write_text("synthetic DB")

    def run_kit(self, action, release="current", fail_backup=False, *, missing="", stopped=False,
                suffix="", old_node=False, expect_failure=False):
        log = self.root.parent / "actions"
        log.write_text("")
        result = subprocess.run(
            ["bash", "-s"], input=MOCKS + RUN_RELEASE, text=True, capture_output=True, cwd=self.root.parent,
            env={"PATH": os.environ["PATH"], "HOME": str(self.root.parent), "action": action,
                 "missing": missing, "stopped": "yes" if stopped else "no", "suffix": suffix,
                 "old_node": "yes" if old_node else "no",
                 "RELEASE": release, "fail_backup": "yes" if fail_backup else "no"},
        )
        self.assertEqual(result.returncode == 0, not (fail_backup or expect_failure), result.stdout + result.stderr)
        return log.read_text()

    def test_deploy_and_legacy_rollback_both_back_up_using_pinned_rust_image(self):
        deploy = self.run_kit("deploy")
        self.assertNotIn("compose.legacy.yaml", deploy)
        rollback = self.run_kit("rollback", "legacy")
        self.assertIn("-f compose.legacy.yaml up", rollback)
        for log in [deploy, rollback]:
            self.assertLess(log.index("mighty-code-backup backup"), log.index("up -d --no-build --pull never"))
            self.assertIn("--network none --read-only --user 1000:1000", log)
            self.assertIn("sha256:" + "0" * 63 + "1 /app/mighty-code-backup", log)
            self.assertNotIn("signing.pem", log)
            self.assertNotIn("snapshot.ts", log)

    def test_rollback_to_a_node_image_that_cannot_link_computers_changes_nothing(self):
        self.run_kit("deploy")
        log = self.run_kit("rollback", "legacy", old_node=True, expect_failure=True)
        self.assertIn("--network none --read-only --user 1000:1000", log)
        self.assertNotIn("mighty-code-backup", log)
        self.assertNotIn(" up ", log)
        # A backup under the old release ID switches nothing, so it stays possible.
        self.assertIn("mighty-code-backup backup", self.run_kit("backup", "legacy", old_node=True))

    def test_backup_has_no_build_and_failed_snapshot_blocks_switch(self):
        backup = self.run_kit("backup")
        self.assertIn("/app/mighty-code-backup backup /data/account.sqlite /backups/", backup)
        self.assertFalse(any(line.startswith("compose ") and line.endswith(" build") for line in backup.splitlines()))
        self.assertNotIn(" up ", backup)
        self.assertNotIn(" up ", self.run_kit("deploy", fail_backup=True))

    def test_either_half_of_an_image_pair_blocks_build_and_switch(self):
        for missing in ["auth", "web"]:
            log = self.run_kit("deploy", missing=missing, expect_failure=True)
            self.assertNotIn(" build", log)
            self.assertNotIn(" up ", log)
        self.assertIn("compose -f compose.yaml build", self.run_kit("deploy", missing="both"))

    def test_stopped_service_rejects_missing_and_empty_databases_even_during_rollback(self):
        db = self.root / "db/account.sqlite"
        db.unlink()
        for action in ["deploy", "rollback"]:
            self.assertNotIn(" up ", self.run_kit(action, stopped=True, expect_failure=True))
        db.touch()
        self.assertNotIn(" up ", self.run_kit("deploy", expect_failure=True))
        db.unlink()
        db.parent.rmdir()
        for name in ["domain", "signing.pem"]:
            (self.root / name).unlink()
        (self.root / "rust-image").write_text("old image id")
        self.assertNotIn(" up ", self.run_kit("deploy", expect_failure=True))
        (self.root / "rust-image").unlink()
        self.assertNotIn(" up ", self.run_kit("deploy", stopped=True, expect_failure=True))
        fresh = self.run_kit("deploy")
        self.assertNotIn("mighty-code-backup backup", fresh)
        self.assertIn(" up ", fresh)

    def test_existing_accounts_without_their_signing_key_or_under_another_domain_are_never_switched(self):
        for name, broken in [("signing.pem", None), ("signing.pem", ""), ("domain", None), ("domain", "other.example")]:
            path = self.root / name
            whole = path.read_text()
            if broken is None:
                path.unlink()
            else:
                path.write_text(broken)
            for action in ["deploy", "rollback"]:
                with self.subTest(name=name, broken=broken, action=action):
                    log = self.run_kit(action, expect_failure=True)
                    self.assertNotIn(" build", log)
                    self.assertNotIn(" up ", log)
            path.write_text(whole)
        self.assertIn(" up ", self.run_kit("deploy"))

    def test_partial_release_header_is_rejected(self):
        self.run_kit("check", suffix="-other-release", expect_failure=True)

    def test_runtime_image_and_default_health_check_do_not_require_node(self):
        dockerfile = (KIT / "Dockerfile").read_text()
        server = dockerfile.split(" AS server\n")[1]
        runtime = server.split(" AS auth\n")[1]
        self.assertIn("cargo build --locked --release --bins", server)
        self.assertIn("USER 1000:1000", runtime)
        self.assertIn('CMD ["/app/mighty-code-auth"]', runtime)
        compose = (KIT / "compose.yaml").read_text().split("  site:\n")[0]
        self.assertNotIn("node", server + compose)
        self.assertNotIn("ports:", compose)
        self.assertIn("stop_grace_period: 35s", compose)
        self.assertIn("http://127.0.0.1:8080/healthz", compose)
        self.assertIn("signing.pem:/run/signing.pem:ro", compose)
