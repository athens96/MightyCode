"""Exercise the real staging and switching code in an isolated, unprivileged VM fixture."""
import os
from pathlib import Path
import re
import shutil
import sqlite3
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
# Use the deployment logger's interface. macOS also ships an unrelated speech command named say.
say() { printf '== %s\n' "$*"; }
die() { echo "$*" >&2; exit 2; }
sudo() {
  case "$1" in
    -u) shift 2; "$@" ;;
    install|cat|test|ls|find) "$@" ;;
    systemctl) echo "$*" >> "$APP_DIR/events"; [ "$2" != is-active ] ;;
    nginx) [ "$(cat release)" != badnginx ] ;;
    *) echo "unexpected sudo $*" >&2; exit 2 ;;
  esac
}
sqlite3() { python3 -I "$HOME/sqlite.py" "$@"; }
remote_create_key() { printf "key fixture" > "$APP_DIR/data/signing.pem"; }
remote_wait() {
  [ "$(cat release)" != unhealthy ]
}
"""


# The two ways Node builds wrote a pending link: before MC-510 (8e570c494) and since (bfb86d0fa54b).
UNNAMED = "'INSERT INTO linking VALUES(?,?,?,?,?,?,?,?,NULL)'"
NAMED = """`INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account,client,ticket)
        VALUES(?,?,?,?,?,?,?,?,NULL,?,?)`"""
LINKING = "codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account"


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
        # Stands in for the sqlite3 command, which a test machine may not have.
        (self.root / "sqlite.py").write_text(
            "import sqlite3, sys\n"
            "flag, path, query = sys.argv[1:]\n"
            "assert flag == '-readonly'\n"
            "db = sqlite3.connect('file:' + path + '?mode=ro', uri=True)\n"
            "for row in db.execute(query): print(*row, sep='|')\n")
        for name in ["mighty-code-auth", "mighty-code-backup"]:
            binary = self.root / "bins" / name
            binary.write_text(
                f'''#!/bin/bash
case "$1" in
  --version) echo "{name} 1.0" ;;
  backup) cp "$2" "$3" ;;
  restore) echo "$3" > "$HOME/restored"; cp "$2" "$3" ;;
  *) exit 1 ;;
esac
'''
            )
            binary.chmod(0o755)

    def legacy(self, insert=NAMED):
        self.key.write_text("key fixture")
        self.db.write_text("database fixture")
        (self.root / "node/bin").mkdir(parents=True)
        node = self.root / "node/bin/node"
        node.write_text("node fixture")
        node.chmod(0o755)
        (self.auth / "node_modules").mkdir(parents=True)
        (self.auth / "src").mkdir()
        (self.auth / "src/main.ts").write_text("server")
        (self.auth / "src/devices.ts").write_text(insert)
        (self.root / "web/dist").mkdir(parents=True)
        (self.root / "web/dist/index.html").write_text("legacy")
        (self.root / "release").write_text("legacy")
        self.service.write_text("legacy node service")
        self.backup.write_text("legacy node backup")
        self.service.with_name("mighty-code-backup.timer").write_text("legacy timer")
        self.headers.write_text("legacy headers")

    def database(self, path, linking=LINKING, *, accounts=0, hosts=0, sessions=(), devices=()):
        path.unlink(missing_ok=True)
        db = sqlite3.connect(path)
        db.executescript(f"""CREATE TABLE linking({linking}); CREATE TABLE accounts(id); CREATE TABLE hosts(name);
                         CREATE TABLE sessions(revoked); CREATE TABLE devices(revoked);""")
        for table, rows in [("accounts", ["private-id"] * accounts), ("hosts", ["private-name"] * hosts),
                            ("sessions", sessions), ("devices", devices)]:
            db.executemany(f"INSERT INTO {table} VALUES(?)", [(row,) for row in rows])
        db.commit()
        db.close()

    def events(self):
        log = self.root / "events"
        return log.read_text() if log.exists() else ""

    def run_vm(self, commands, success=True):
        script = "\n".join([
            'KIT=auth/deploy/vm',
            '. "$KIT/app.conf"',
            'APP_DIR="$HOME"',
            RUNTIME.replace("/etc/", "$APP_DIR/etc/"),
            function("render"), function("package_auth"), function("remote_backup"),
            function("acquire_deploy_lock"), function("release_deploy_lock"),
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

    def test_status_and_backup_drain_long_listings_under_pipefail(self):
        self.legacy()
        status = function("cmd_status").replace("/etc/nginx/", "$APP_DIR/etc/nginx/")
        mocks = r"""
        remote() { source /dev/stdin; }
        curl() { printf 200; }
        listing() { awk -v name="$1" 'BEGIN { for (i=1; i<=50000; i++) print name i }'; }
        systemctl() { listing unit; }
        sudo() {
          case "$1" in
            test|systemctl) return 0 ;;
            ls) listing snapshot ;;
            journalctl) echo "google sign-in on" ;;
            *) return 2 ;;
          esac
        }
        URL=https://web.example.test
        """
        result = self.run_vm(status + mocks + "cmd_status\nremote_backup")
        self.assertEqual(result.stdout.count("unit1\n"), 2)
        self.assertNotIn("unit6", result.stdout)
        self.assertIn("healthz -> 200", result.stdout)
        self.assertEqual([line for line in result.stdout.splitlines() if line.startswith("backup: ")],
                         ["backup: snapshot1", "backup: snapshot2", "backup: snapshot3", "backup: snapshot1"])
        self.run_vm(status + mocks + "systemctl() { return 3; }\ncmd_status", success=False)

    def test_rollback_checks_restored_build_and_only_uses_legacy_contract_for_node(self):
        self.legacy()
        self.update("rust")
        commands = "\n".join([function("verify"), function("cmd_verify"), function("cmd_rollback"), r"""
        URL=https://web.example.test
        acquire_deploy_lock() { :; }
        remote() ( source /dev/stdin; )
        node() { echo "checking $*"; }
        curl() { echo "X-Mighty-Build: stale"; }
        cmd_rollback
        """])
        restored = self.run_vm(commands)
        self.check_release("legacy")
        self.assertIn("checking auth/deploy/oracle/verify.mjs https://web.example.test legacy --legacy-node\n",
                      restored.stdout)
        current = self.run_vm(commands)
        self.check_release("rust")
        self.assertIn("checking auth/deploy/oracle/verify.mjs https://web.example.test rust\n", current.stdout)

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

    def test_rollback_refuses_a_node_build_that_cannot_write_the_wider_linking_table(self):
        self.legacy(UNNAMED)
        self.update("rust")
        self.database(self.db, LINKING + ",client,ticket")
        before = self.events()
        backups = sorted((self.root / "backups").iterdir())
        rollback = "\n".join([function("verify"), function("cmd_rollback"), """
        acquire_deploy_lock() { :; }
        remote() ( source /dev/stdin; )
        node() { echo checking; }
        cmd_rollback
        """])
        # The second database cannot be read: do not take the older build's word for it.
        for unreadable in [False, True]:
            if unreadable:
                self.db.write_text("not a database")
            result = self.run_vm(rollback, success=False)
            self.assertIn("되돌리지 않았습니다. 지금 서비스는 그대로", result.stderr)
            self.assertIn("직전 빌드(legacy)는 MC-510 이전 Node 서버", result.stderr)
            self.assertNotIn("checking", result.stdout)
            self.check_release("rust")
            self.assertEqual((self.root / "release.prev").read_text(), "legacy")
            self.assertEqual(self.events(), before)
            self.assertEqual(sorted((self.root / "backups").iterdir()), backups)
        # Before any newer server widened the table, the same build is a sound target.
        self.database(self.db)
        self.run_vm("remote_switch .prev")
        self.check_release("legacy")

    def test_failed_update_still_returns_to_an_older_node_build_and_warns(self):
        self.legacy(UNNAMED)
        self.database(self.db, LINKING + ",client,ticket")
        result = self.run_vm("""
        RELEASE=unhealthy
        render "$APP_DIR/stage/kit"
        AUTH_BIN_DIR="$APP_DIR/bins" package_auth "$APP_DIR/stage/auth"
        echo "$RELEASE" > "$APP_DIR/stage/web/index.html"
        remote_update
        """, success=False)
        self.check_release("legacy")
        self.assertIn("새 컴퓨터 연결을 받지 못합니다", result.stderr)

    def test_two_node_builds_of_the_earlier_script_can_be_exchanged(self):
        self.legacy()
        self.headers.write_text('add_header X-Mighty-Build "legacy" always;')
        shutil.copytree(self.auth, self.root / "auth.prev")
        shutil.copytree(self.root / "web/dist", self.root / "web/dist.prev")
        (self.root / "web/dist.prev/index.html").write_text("older")
        (self.root / "release.prev").write_text("older")
        for release in ["older", "legacy", "older"]:
            self.run_vm("remote_switch .prev")
            self.assertEqual((self.root / "release").read_text(), release)
            self.assertEqual((self.root / "web/dist/index.html").read_text(), release)
            self.assertEqual(self.service.read_text(), "legacy node service")
            self.assertEqual(self.headers.read_text(), f'add_header X-Mighty-Build "{release}" always;')
        # Units of a Rust release start other programs: they are never lent to a Node build.
        self.update("rust")
        shutil.rmtree(self.root / "auth.prev/units")
        self.assertIn("units", self.run_vm("remote_switch .prev", success=False).stderr)
        self.check_release("rust")

    def test_first_install_can_be_retried_until_a_server_has_started(self):
        marker = self.root / ".first-install"
        for _ in range(2):
            self.update("unhealthy", success=False)
            self.assertFalse(self.db.exists())
            self.assertTrue(marker.exists())
        self.key.write_text("the first key")
        # Traces of a database are still a reason to stop.
        for trace in ["backups/saved.sqlite", "data/account.sqlite-wal"]:
            (self.root / trace).write_text("preserve")
            self.update("unsafe", success=False)
            self.assertEqual((self.root / trace).read_text(), "preserve")
            self.assertEqual((self.root / "release").read_text().strip(), "unhealthy")
            (self.root / trace).unlink()
        self.update("first")
        self.assertEqual((self.root / "release").read_text().strip(), "first")
        self.assertEqual(self.key.read_text(), "the first key")
        self.assertFalse((self.root / "auth.prev").exists())
        self.assertFalse(marker.exists())
        # From here on a missing database is a lost one.
        self.update("unsafe", success=False)
        self.assertEqual((self.root / "release").read_text().strip(), "first")

    def test_first_install_that_made_a_database_is_an_existing_one(self):
        self.update("badnginx", success=False)
        self.db.write_text("created on first start")
        self.update("badnginx", success=False)
        self.assertFalse((self.root / ".first-install").exists())
        self.db.unlink()
        self.update("unsafe", success=False)
        self.assertEqual((self.root / "release").read_text().strip(), "badnginx")

    def drill(self, success=True):
        """Run it, and check that the copy is gone and nothing else moved."""
        copy = self.root / "restored"
        copy.unlink(missing_ok=True)
        before = self.events()
        live = self.db.read_bytes()
        result = self.run_vm(function("cmd_drill") + "\nremote() ( source /dev/stdin; )\ncmd_drill", success)
        if copy.exists():
            folder = Path(copy.read_text().strip()).parent
            self.assertTrue(folder.name.startswith("mighty-drill."))
            self.assertFalse(folder.exists())
        self.assertEqual(self.events(), before)
        self.assertEqual(self.db.read_bytes(), live)
        self.assertNotIn("private", result.stdout + result.stderr)
        return result

    def test_drill_restores_the_newest_backup_and_leaves_nothing_behind(self):
        self.update("rust")
        self.db.write_text("live database")
        self.assertIn("백업이 없습니다", self.drill(success=False).stderr)
        old, new = [self.root / "backups" / name for name in ["b-old.sqlite", "a-new.sqlite"]]
        self.database(old, accounts=1)
        self.database(new, accounts=3, hosts=2, sessions=[5], devices=[5])
        os.utime(old, (1000, 1000))
        (self.root / "backups/.mighty-snapshot-partial").write_text("partial")
        (self.root / "backups/notes.txt").write_text("other")
        result = self.drill()
        self.assertIn("a-new.sqlite\n", result.stdout)
        self.assertIn("계정 3, 컴퓨터 2, 살아 있는 세션 0", result.stdout)

        self.database(new, accounts=3, sessions=[None, 5], devices=[None])
        self.assertIn("2 개 남았습니다", self.drill(success=False).stderr)
        new.write_text("private damage")
        self.assertIn("읽지 못했습니다", self.drill(success=False).stderr)
        tool = self.auth / "mighty-code-backup"
        tool.write_text('#!/bin/bash\necho "$3" > "$HOME/restored"; echo partial > "$3"; exit 1\n')
        self.assertIn("복원하지 못했습니다", self.drill(success=False).stderr)
        tool.unlink()
        self.assertIn("mighty-code-backup 이 없습니다", self.drill(success=False).stderr)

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
        for mode in ["exit 1", 'echo "mighty-code-backup 1"; exit 1', 'echo "mighty-code-backup 1.0"; test "$1" = --version']:
            binary.write_text("#!/bin/bash\n" + mode + "\n")
            self.update("invalid", success=False)
            self.check_release("legacy")
            self.assertNotIn("restart", (self.root / "events").read_text() if (self.root / "events").exists() else "")
            self.assertEqual(self.db.read_text(), "database fixture")

    def test_mismatched_binary_pair_stops_before_backup(self):
        self.legacy()
        binary = self.root / "bins/mighty-code-backup"
        binary.write_text(binary.read_text().replace("mighty-code-backup 1.0", "mighty-code-backup 2.0"))
        self.update("mixed", success=False)
        self.check_release("legacy")
        self.assertFalse(list((self.root / "backups").iterdir()))
        self.assertFalse((self.root / "events").exists())

    def test_missing_key_or_lost_live_database_stops_before_activation(self):
        self.legacy()
        for path in [self.key, self.db]:
            original = path.read_bytes()
            path.unlink()
            self.update("unsafe", success=False)
            self.assertFalse(path.exists())
            path.write_bytes(original)
            self.check_release("legacy")

    def test_stopped_service_and_rollback_refuse_empty_or_lost_database(self):
        self.legacy()
        self.update("rust")
        for missing in [True, False]:
            if missing:
                self.db.unlink()
            else:
                self.db.touch()
            self.update("unsafe", success=False)
            self.run_vm("remote_switch .prev", success=False)
            self.check_release("rust")
            self.assertEqual(self.db.exists(), not missing)
            self.assertEqual((self.root / "release.prev").read_text(), "legacy")

    def test_key_or_backup_alone_is_not_a_fresh_install(self):
        for path in [self.key, self.root / "backups/saved.sqlite", self.root / "data/account.sqlite-wal"]:
            path.write_text("preserve")
            self.update("unsafe", success=False)
            self.assertFalse(self.auth.exists())
            self.assertEqual(path.read_text(), "preserve")
            path.unlink()

    def test_second_deploy_cannot_overwrite_or_release_another_lock(self):
        routine = 'SSH=(bash -c)\nDEPLOY_LOCK_TOKEN=""\nacquire_deploy_lock\nacquire_deploy_lock'
        lock = self.root / ".deploy-web.lock"
        self.run_vm(routine)
        self.assertFalse(lock.exists())
        (lock / "another").mkdir(parents=True)
        self.run_vm(routine, success=False)
        self.assertTrue((lock / "another").is_dir())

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
