"""Exercise the real staging and switching code in an isolated, unprivileged VM fixture."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[4]
KIT = ROOT / "auth/deploy/vm"
SCRIPT = (ROOT / "scripts/deploy-web.sh").read_text()
RUNTIME = (KIT / "runtime.sh").read_text()


def function(name):
    return re.search(r"^" + name + r"\(\) \{.*?^\}$", SCRIPT, re.M | re.S).group()


# No ssh, network, root, host /etc, installed services or real databases.
MOCKS = r"""
die() { echo "$*" >&2; exit 2; }
sudo() {
  case "$1" in
    -u) shift 2; "$@" ;;
    install|cat|test|ls) "$@" ;;
    systemctl) echo "$*" >> "$APP_DIR/events" ;;
    nginx) [ "$(cat release)" != badnginx ] ;;
    *) echo "unexpected sudo $*" >&2; exit 2 ;;
  esac
}
remote_wait() {
  [ "$(cat release)" != unhealthy ]
}
"""


class Deploy(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.auth = self.root / "auth"
        self.service = self.root / "etc/systemd/system/mighty-code-auth.service"
        self.backup = self.service.with_name("mighty-code-backup.service")
        self.headers = self.root / "etc/nginx/snippets/mighty-code-web.conf"
        self.key = self.root / "data/signing.pem"
        self.db = self.root / "data/account.sqlite"
        for directory in [self.service.parent, self.headers.parent, self.key.parent,
                          self.root / "backups", self.root / "stage/web", self.root / "bins"]:
            directory.mkdir(parents=True)
        self.key.write_text("key fixture")
        for name in ["mighty-code-auth", "mighty-code-backup"]:
            binary = self.root / "bins" / name
            binary.write_text(
                f'''#!/bin/bash
case "$1" in
  --version) echo "{name} 1.0" ;;
  backup) cp "$2" "$3" ;;
  *) exit 1 ;;
esac
'''
            )
            binary.chmod(0o755)

    def legacy(self):
        self.db.write_text("database fixture")
        (self.root / "node/bin").mkdir(parents=True)
        node = self.root / "node/bin/node"
        node.write_text("node fixture")
        node.chmod(0o755)
        (self.auth / "node_modules").mkdir(parents=True)
        (self.auth / "src").mkdir()
        (self.auth / "src/main.ts").write_text("server")
        (self.root / "web/dist").mkdir(parents=True)
        (self.root / "web/dist/index.html").write_text("legacy")
        (self.root / "release").write_text("legacy")
        self.service.write_text("legacy node service")
        self.backup.write_text("legacy node backup")
        self.service.with_name("mighty-code-backup.timer").write_text("legacy timer")
        self.headers.write_text("legacy headers")

    def run_vm(self, commands, success=True):
        script = "\n".join([
            'KIT=auth/deploy/vm',
            '. "$KIT/app.conf"',
            'APP_DIR="$HOME"',
            RUNTIME.replace("/etc/", "$APP_DIR/etc/"),
            function("render"), function("package_auth"), function("remote_backup"),
            MOCKS, commands
        ])
        result = subprocess.run(
            ["bash", "-euo", "pipefail", "-s"], input=script, cwd=ROOT, capture_output=True, text=True,
            env={"PATH": os.environ["PATH"], "HOME": str(self.root)},
        )
        self.assertEqual(result.returncode == 0, success, result.stdout + result.stderr)
        return result

    def update(self, release, success=True):
        self.run_vm(f'''
        RELEASE={release}
        render "$APP_DIR/stage/kit"
        AUTH_BIN_DIR="$APP_DIR/bins" package_auth "$APP_DIR/stage/auth"
        echo "$RELEASE" > "$APP_DIR/stage/web/index.html"
        remote_update
        ''', success)

    def check_release(self, release):
        self.assertEqual((self.root / "release").read_text().strip(), release)
        self.assertEqual((self.root / "web/dist/index.html").read_text().strip(), release)
        self.assertEqual(self.key.read_text(), "key fixture")
        if release == "legacy":
            self.assertEqual(self.service.read_text(), "legacy node service")
            self.assertEqual(self.backup.read_text(), "legacy node backup")
            self.assertEqual(self.headers.read_text(), "legacy headers")
            self.assertTrue((self.auth / "src/main.ts").is_file())
            self.assertEqual((self.root / "node/bin/node").read_text(), "node fixture")
        else:
            self.assertIn(f"ExecStart={self.auth}/mighty-code-auth", self.service.read_text())
            self.assertIn(f"{self.auth}/mighty-code-backup backup", self.backup.read_text())
            self.assertIn(f'X-Mighty-Build "{release}"', self.headers.read_text())
            self.assertEqual({p.name for p in self.auth.iterdir()},
                             {"mighty-code-auth", "mighty-code-backup", "units"})

    def test_first_transition_rollback_and_return_restore_service_and_timer(self):
        self.legacy()
        self.update("rust")
        self.check_release("rust")
        self.assertEqual(next((self.root / "backups").glob("*.sqlite")).read_text(), "database fixture")
        self.run_vm("remote_switch .prev")
        self.check_release("legacy")
        self.assertEqual(self.service.with_name("mighty-code-backup.timer").read_text(), "legacy timer")
        self.run_vm("remote_switch .prev")
        self.check_release("rust")
        self.assertEqual(self.db.read_text(), "database fixture")

    def test_fresh_install_and_two_rust_releases(self):
        self.update("first")
        self.check_release("first")
        self.assertFalse(self.db.exists())
        self.db.write_text("created on first start")
        self.update("second")
        self.check_release("second")
        self.run_vm("remote_switch .prev")
        self.check_release("first")

    def test_unhealthy_and_invalid_proxy_config_recover_previous_release(self):
        self.legacy()
        for release in ["unhealthy", "badnginx"]:
            with self.subTest(release=release):
                self.update(release, success=False)
                self.check_release("legacy")

    def test_invalid_binary_or_failed_backup_keeps_current_release(self):
        self.legacy()
        binary = self.root / "bins/mighty-code-backup"
        for mode in ["exit 1", 'echo "mighty-code-backup 1"; exit 1', 'echo "mighty-code-backup 1"; test "$1" = --version']:
            binary.write_text("#!/bin/bash\n" + mode + "\n")
            self.update("invalid", success=False)
            self.check_release("legacy")
            self.assertNotIn("restart", (self.root / "events").read_text() if (self.root / "events").exists() else "")
            self.assertEqual(self.db.read_text(), "database fixture")

    def test_missing_key_or_lost_live_database_stops_before_activation(self):
        self.legacy()
        for path in [self.key, self.db]:
            original = path.read_bytes()
            path.unlink()
            self.update("unsafe", success=False)
            self.assertFalse(path.exists())
            path.write_bytes(original)
            self.check_release("legacy")

    def test_upload_only_tracked_rust_inputs(self):
        self.run_vm('package_auth "$APP_DIR/package"')
        uploaded = {p.relative_to(self.root / "package").as_posix()
                    for p in (self.root / "package").rglob("*") if p.is_file()}
        self.assertTrue({"Cargo.lock", "Cargo.toml", "src/schema.sql", "src/bin/mighty-code-backup.rs"} <= uploaded)
        self.assertFalse({f for f in uploaded if not f.endswith((".rs", ".sql", "Cargo.lock", "Cargo.toml"))})

    def test_source_build_uses_locked_inputs_and_installs_only_two_binaries(self):
        self.run_vm(r"""
        remote_packages() { :; }
        remote_rust() {
          mkdir -p "$1/bin"
          cat > "$1/bin/cargo" <<'BUILD'
#!/bin/bash
set -eu
echo "$*" >> "$HOME/cargo-log"
[ -s Cargo.toml ] && [ -s Cargo.lock ] && [ -s src/schema.sql ] || exit 1
if [ "$1" = build ]; then
  mkdir -p "$CARGO_TARGET_DIR/release"
  cp "$HOME"/bins/* "$CARGO_TARGET_DIR/release/"
  touch "$CARGO_TARGET_DIR/release/not-for-deployment"
fi
BUILD
          chmod +x "$1/bin/cargo"
        }
        RELEASE=source
        render "$APP_DIR/stage/kit"
        package_auth "$APP_DIR/stage/auth"
        echo source > "$APP_DIR/stage/web/index.html"
        remote_update
        """)
        self.check_release("source")
        self.assertIn("build --locked --release --bins", (self.root / "cargo-log").read_text())
