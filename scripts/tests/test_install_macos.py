#!/usr/bin/env python3
"""Exercise installer serialization without touching installed apps or LaunchServices."""
import os
from pathlib import Path
import subprocess
import signal
import tempfile
import time
import unittest


class InstallerTests(unittest.TestCase):
    def test_installers_serialize_and_can_install_after_server_quits_with_codex_still_running(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(prefix="mighty-install-test-") as folder:
            folder = Path(folder)
            bins = folder / "bin"
            bins.mkdir()
            gate = folder / "app-running"
            gate.touch()
            destination = folder / "Applications/Mighty Code [dev].app"
            binary = destination / "Contents/MacOS/MightyCode"
            binary.parent.mkdir(parents=True)
            binary.write_text("old")
            source = folder / "release/MightyCode.app"
            source_binary = source / "Contents/MacOS/MightyCode"
            source_binary.parent.mkdir(parents=True)
            source_binary.write_text("new")
            for name, body in {
                # The daemon keeps Codex and its MCP servers alive after the app quits.
                # Codex names the executable in its configuration, not as argv[0].
                "ps": r'''if [ "$FIXTURE_PS_FAIL" = 1 ]; then exit 1; fi
binary="$MIGHTY_INSTALL_PATH/Contents/MacOS/MightyCode"
printf '%s\n' "/usr/local/bin/codex -c mcp_servers.mighty-terminal.command=\"$binary\"" \
    "/usr/bin/other --child $binary" "$binary-helper" "$binary --daemon" \
    "$binary --agent-io-mcp" "$binary --agent-workspace-mcp" "$binary --agent-delegation-mcp" \
    "$binary --verify-resources"
if [ -f "$FIXTURE_GATE" ]; then printf '%s\n' "$binary --server"; fi''',
                "codesign": "exit 0",
                "open": "exit 0",
                "lsregister": "exit 0",
            }.items():
                script = bins / name
                script.write_text("#!/bin/bash\n" + body + "\n")
                script.chmod(0o700)
            # Only replace OS integration targets, the backup destination and
            # the bundle's --verify-resources run (the fixture binaries are not
            # programs). The actual lock/wait/backup/copy code is read from the
            # shipping script.
            source_script = (root / "scripts/install-macos.sh").read_text()
            fixture_script = source_script.replace(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                str(bins / "lsregister"),
            ).replace("/tmp/MightyCode-app-backup-", str(folder / "backup-")).replace(
                '"$SOURCE/Contents/MacOS/MightyCode" --verify-resources', "echo resources-verified")
            installer = folder / "install.sh"
            installer.write_text(fixture_script)
            environment = os.environ.copy()
            environment.pop("MIGHTY_INSTALL_UNDER_LOCK", None)
            environment.update(PATH=str(bins) + ":/usr/bin:/bin:/usr/sbin:/sbin", TMPDIR=str(folder),
                               MIGHTY_INSTALL_PATH=str(destination), FIXTURE_GATE=str(gate),
                               MIGHTY_DATA_DIR=str(folder / "data"))
            # An unreadable process table is not evidence that the app has quit.
            unreadable = subprocess.run(["/bin/bash", str(installer), str(source)],
                                        env=dict(environment, FIXTURE_PS_FAIL="1"),
                                        capture_output=True, text=True, timeout=10)
            self.assertNotEqual(unreadable.returncode, 0)
            self.assertEqual(binary.read_text(), "old")
            self.assertEqual(list(folder.glob("backup-*")), [])
            first_log = folder / "first.log"
            with first_log.open("w") as log:
                first = subprocess.Popen(["/bin/bash", str(installer), str(source)], env=environment,
                                         stdout=log, stderr=subprocess.STDOUT)
                try:
                    deadline = time.monotonic() + 10
                    while "⌘Q" not in first_log.read_text() and first.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertIn("⌘Q", first_log.read_text())
                    second = subprocess.run(["/bin/bash", str(installer), str(source)], env=environment,
                                            capture_output=True, text=True, timeout=10)
                    self.assertEqual(second.returncode, 75, second.stderr)
                    self.assertEqual(binary.read_text(), "old")
                    gate.unlink()
                    self.assertEqual(first.wait(timeout=15), 0, first_log.read_text())
                finally:
                    if first.poll() is None:
                        gate.unlink(missing_ok=True)
                        first.terminate()
                        first.wait(timeout=10)
            self.assertEqual(binary.read_text(), "new")
            backups = list(folder.glob("backup-*/MightyCode.app.bak/Contents/MacOS/MightyCode"))
            self.assertEqual([p.read_text() for p in backups], ["old"])
            # Lock release allows the next update; backup names never collide.
            source_binary.write_text("newer")
            third = subprocess.run(["/bin/bash", str(installer), str(source)], env=environment,
                                   capture_output=True, text=True, timeout=15)
            self.assertEqual(third.returncode, 0, third.stderr)
            self.assertEqual(binary.read_text(), "newer")
            backups = list(folder.glob("backup-*/MightyCode.app.bak/Contents/MacOS/MightyCode"))
            self.assertEqual(sorted(p.read_text() for p in backups), ["new", "old"])

    def test_cancelled_waiter_cannot_install_and_lock_ignores_tmpdir(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(prefix="mighty-install-cancel-test-") as temporary:
            folder = Path(temporary)
            bins = folder / "bin"
            bins.mkdir()
            gate = folder / "app-running"
            gate.touch()
            launched = folder / "launched"
            destination = folder / "Applications/MightyCode.app"
            binary = destination / "Contents/MacOS/MightyCode"
            binary.parent.mkdir(parents=True)
            binary.write_text("installed-original")
            obsolete = folder / "obsolete/MightyCode.app"
            obsolete_binary = obsolete / "Contents/MacOS/MightyCode"
            obsolete_binary.parent.mkdir(parents=True)
            obsolete_binary.write_text("cancelled-update")
            current = folder / "current/MightyCode.app"
            current_binary = current / "Contents/MacOS/MightyCode"
            current_binary.parent.mkdir(parents=True)
            current_binary.write_text("requested-update")
            for name, body in {
                "ps": 'if [ -f "$FIXTURE_GATE" ]; then printf "%s\\n" "$MIGHTY_INSTALL_PATH/Contents/MacOS/MightyCode"; fi',
                "codesign": "exit 0",
                "open": 'printf "opened\\n" >> "$FIXTURE_LAUNCHED"',
                "lsregister": "exit 0",
            }.items():
                script = bins / name
                script.write_text("#!/bin/bash\n" + body + "\n")
                script.chmod(0o700)
            fixture_script = (root / "scripts/install-macos.sh").read_text().replace(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                str(bins / "lsregister"),
            ).replace("/tmp/MightyCode-app-backup-", str(folder / "backup-")).replace(
                '"$SOURCE/Contents/MacOS/MightyCode" --verify-resources', "echo resources-verified")
            installer = folder / "install.sh"
            installer.write_text(fixture_script)
            first_tmp = folder / "first-tmp"
            second_tmp = folder / "second-tmp"
            first_tmp.mkdir()
            second_tmp.mkdir()
            environment = os.environ.copy()
            environment.pop("MIGHTY_INSTALL_UNDER_LOCK", None)
            environment.update(PATH=str(bins) + ":/usr/bin:/bin:/usr/sbin:/sbin", TMPDIR=str(first_tmp),
                               MIGHTY_INSTALL_PATH=str(destination), FIXTURE_GATE=str(gate),
                               FIXTURE_LAUNCHED=str(launched), MIGHTY_DATA_DIR=str(folder / "data"))
            other_environment = dict(environment, TMPDIR=str(second_tmp))
            log_path = folder / "cancelled.log"
            with log_path.open("w") as log:
                waiter = subprocess.Popen(["/bin/bash", str(installer), str(obsolete)], env=environment,
                                          stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
                try:
                    deadline = time.monotonic() + 10
                    while "⌘Q" not in log_path.read_text() and waiter.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertIn("⌘Q", log_path.read_text())
                    # The destination, not the caller's temporary directory,
                    # determines the lock shared by independent launchers.
                    competing = subprocess.run(["/bin/bash", str(installer), str(current)], env=other_environment,
                                               capture_output=True, text=True, timeout=5)
                    self.assertEqual(competing.returncode, 75, competing.stderr)
                    # Cancel exactly the PID callers record, not its process
                    # group: a wrapper regression leaves a live copying child.
                    waiter.terminate()
                    waiter.wait(timeout=5)
                    gate.unlink()
                    deadline = time.monotonic() + 4
                    while time.monotonic() < deadline:
                        self.assertEqual(binary.read_text(), "installed-original")
                        self.assertFalse(launched.exists())
                        time.sleep(0.05)
                    self.assertEqual(list(folder.glob("backup-*")), [])
                    retry = subprocess.run(["/bin/bash", str(installer), str(current)], env=other_environment,
                                           capture_output=True, text=True, timeout=10)
                    self.assertEqual(retry.returncode, 0, retry.stderr)
                    self.assertEqual(binary.read_text(), "requested-update")
                    self.assertEqual(launched.read_text().splitlines(), ["opened"])
                    backups = list(folder.glob("backup-*/MightyCode.app.bak/Contents/MacOS/MightyCode"))
                    self.assertEqual([path.read_text() for path in backups], ["installed-original"])
                finally:
                    # Clean up only this isolated fixture's process group,
                    # including children if running against a broken baseline.
                    try:
                        os.killpg(waiter.pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
                    waiter.wait(timeout=5)

    def test_a_build_that_fails_its_signature_or_resource_check_never_replaces_the_app(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(prefix="mighty-install-refuse-test-") as temporary:
            folder = Path(temporary)
            bins = folder / "bin"
            bins.mkdir()
            launched = folder / "launched"
            destination = folder / "Applications/MightyCode.app"
            binary = destination / "Contents/MacOS/MightyCode"
            binary.parent.mkdir(parents=True)
            binary.write_text("old")
            source = folder / "release/MightyCode.app"
            source_binary = source / "Contents/MacOS/MightyCode"
            source_binary.parent.mkdir(parents=True)
            # The build's own binary answers --verify-resources here.
            source_binary.write_text('#!/bin/bash\n[ "$1" = --verify-resources ] && echo "what is missing" && exit "$FIXTURE_RESOURCES"\n')
            source_binary.chmod(0o700)
            for name, body in {
                "ps": "exit 0",
                "codesign": 'case "$*" in *"/release/"*) exit "$FIXTURE_SIGNATURE";; esac',
                "open": 'printf "opened\\n" >> "$FIXTURE_LAUNCHED"',
                "lsregister": "exit 0",
            }.items():
                script = bins / name
                script.write_text("#!/bin/bash\n" + body + "\n")
                script.chmod(0o700)
            fixture_script = (root / "scripts/install-macos.sh").read_text().replace(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                str(bins / "lsregister"),
            ).replace("/tmp/MightyCode-app-backup-", str(folder / "backup-"))
            installer = folder / "install.sh"
            installer.write_text(fixture_script)
            environment = os.environ.copy()
            environment.pop("MIGHTY_INSTALL_UNDER_LOCK", None)
            environment.update(PATH=str(bins) + ":/usr/bin:/bin:/usr/sbin:/sbin", TMPDIR=str(folder),
                               MIGHTY_INSTALL_PATH=str(destination), MIGHTY_DATA_DIR=str(folder / "data"),
                               FIXTURE_LAUNCHED=str(launched))

            def install(signature, resources):
                return subprocess.run(["/bin/bash", str(installer), str(source)],
                                      env=dict(environment, FIXTURE_SIGNATURE=signature, FIXTURE_RESOURCES=resources),
                                      capture_output=True, text=True, timeout=15)

            for signature, resources in (("1", "0"), ("0", "3")):
                with self.subTest(signature=signature, resources=resources):
                    refused = install(signature, resources)
                    self.assertNotEqual(refused.returncode, 0)
                    if resources != "0":
                        self.assertIn("what is missing", refused.stdout)
                        self.assertIn("설치 거부", refused.stderr)
                    self.assertEqual(binary.read_text(), "old")
                    self.assertEqual(list(folder.glob("backup-*")), [])
                    self.assertFalse(launched.exists())
            passed = install("0", "0")
            self.assertEqual(passed.returncode, 0, passed.stderr)
            self.assertEqual(binary.read_text(), source_binary.read_text())
            self.assertEqual(launched.read_text().splitlines(), ["opened"])

    def test_waits_for_the_apps_update_helper_and_drops_staged_updates(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(prefix="mighty-install-helper-test-") as temporary:
            folder = Path(temporary)
            bins = folder / "bin"
            bins.mkdir()
            helper_gate = folder / "helper-running"
            helper_gate.touch()
            data = folder / "data"
            staged = data / "updates/9.9.9/MightyCode.app/Contents/MacOS/MightyCode"
            staged.parent.mkdir(parents=True)
            staged.write_text("staged-release")
            destination = folder / "Applications/MightyCode.app"
            binary = destination / "Contents/MacOS/MightyCode"
            binary.parent.mkdir(parents=True)
            binary.write_text("old")
            source = folder / "release/MightyCode.app"
            source_binary = source / "Contents/MacOS/MightyCode"
            source_binary.parent.mkdir(parents=True)
            source_binary.write_text("dev-build")
            for name, body in {
                # The app has quit; its update helper is still running.
                "ps": 'if [ -f "$FIXTURE_HELPER_GATE" ]; then printf "/bin/sh %s\n" "$MIGHTY_DATA_DIR/updates/9.9.9/install.sh"; fi',
                "codesign": "exit 0",
                "open": "exit 0",
                "lsregister": "exit 0",
            }.items():
                script = bins / name
                script.write_text("#!/bin/bash\n" + body + "\n")
                script.chmod(0o700)
            fixture_script = (root / "scripts/install-macos.sh").read_text().replace(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                str(bins / "lsregister"),
            ).replace("/tmp/MightyCode-app-backup-", str(folder / "backup-")).replace(
                '"$SOURCE/Contents/MacOS/MightyCode" --verify-resources', "echo resources-verified")
            installer = folder / "install.sh"
            installer.write_text(fixture_script)
            environment = os.environ.copy()
            environment.pop("MIGHTY_INSTALL_UNDER_LOCK", None)
            environment.update(PATH=str(bins) + ":/usr/bin:/bin:/usr/sbin:/sbin", TMPDIR=str(folder),
                               MIGHTY_INSTALL_PATH=str(destination), MIGHTY_DATA_DIR=str(data),
                               FIXTURE_HELPER_GATE=str(helper_gate))
            log_path = folder / "helper.log"
            with log_path.open("w") as log:
                waiter = subprocess.Popen(["/bin/bash", str(installer), str(source)], env=environment,
                                          stdout=log, stderr=subprocess.STDOUT)
                try:
                    deadline = time.monotonic() + 10
                    while "업데이트 도우미" not in log_path.read_text() and waiter.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertIn("업데이트 도우미", log_path.read_text())
                    time.sleep(0.5)
                    # Nothing is copied or removed while the helper runs.
                    self.assertEqual(binary.read_text(), "old")
                    self.assertTrue(staged.exists())
                    helper_gate.unlink()
                    self.assertEqual(waiter.wait(timeout=15), 0, log_path.read_text())
                finally:
                    if waiter.poll() is None:
                        helper_gate.unlink(missing_ok=True)
                        waiter.terminate()
                        waiter.wait(timeout=10)
            self.assertEqual(binary.read_text(), "dev-build")
            self.assertEqual(list((data / "updates").iterdir()), [])


    def test_an_app_reopened_by_its_update_helper_is_waited_for_again(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory(prefix="mighty-install-reopen-test-") as temporary:
            folder = Path(temporary)
            bins = folder / "bin"
            bins.mkdir()
            helper_gate = folder / "helper-running"
            helper_gate.touch()
            app_gate = folder / "app-running"
            data = folder / "data"
            (data / "updates").mkdir(parents=True)
            destination = folder / "Applications/MightyCode.app"
            binary = destination / "Contents/MacOS/MightyCode"
            binary.parent.mkdir(parents=True)
            binary.write_text("old")
            source = folder / "release/MightyCode.app"
            source_binary = source / "Contents/MacOS/MightyCode"
            source_binary.parent.mkdir(parents=True)
            source_binary.write_text("dev-build")
            for name, body in {
                # The helper runs first; then (a restart for an update) the app runs again.
                "ps": 'if [ -f "$FIXTURE_HELPER_GATE" ]; then printf "/bin/sh %s\n" "$MIGHTY_DATA_DIR/updates/9.9.9/install.sh"; fi; '
                      'if [ -f "$FIXTURE_APP_GATE" ]; then printf "%s\n" "$MIGHTY_INSTALL_PATH/Contents/MacOS/MightyCode"; fi',
                "codesign": "exit 0",
                "open": "exit 0",
                "lsregister": "exit 0",
            }.items():
                script = bins / name
                script.write_text("#!/bin/bash\n" + body + "\n")
                script.chmod(0o700)
            fixture_script = (root / "scripts/install-macos.sh").read_text().replace(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
                str(bins / "lsregister"),
            ).replace("/tmp/MightyCode-app-backup-", str(folder / "backup-")).replace(
                '"$SOURCE/Contents/MacOS/MightyCode" --verify-resources', "echo resources-verified")
            installer = folder / "install.sh"
            installer.write_text(fixture_script)
            environment = os.environ.copy()
            environment.pop("MIGHTY_INSTALL_UNDER_LOCK", None)
            environment.update(PATH=str(bins) + ":/usr/bin:/bin:/usr/sbin:/sbin", TMPDIR=str(folder),
                               MIGHTY_INSTALL_PATH=str(destination), MIGHTY_DATA_DIR=str(data),
                               FIXTURE_HELPER_GATE=str(helper_gate), FIXTURE_APP_GATE=str(app_gate))
            log_path = folder / "reopen.log"
            with log_path.open("w") as log:
                waiter = subprocess.Popen(["/bin/bash", str(installer), str(source)], env=environment,
                                          stdout=log, stderr=subprocess.STDOUT)
                try:
                    deadline = time.monotonic() + 10
                    while "업데이트 도우미" not in log_path.read_text() and waiter.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertIn("업데이트 도우미", log_path.read_text())
                    # The helper reopens the app as it ends.
                    app_gate.touch()
                    helper_gate.unlink()
                    deadline = time.monotonic() + 10
                    while "⌘Q" not in log_path.read_text() and waiter.poll() is None and time.monotonic() < deadline:
                        time.sleep(0.02)
                    self.assertIn("⌘Q", log_path.read_text())
                    time.sleep(3)
                    # Nothing is replaced under the reopened app.
                    self.assertIsNone(waiter.poll())
                    self.assertEqual(binary.read_text(), "old")
                    app_gate.unlink()
                    self.assertEqual(waiter.wait(timeout=15), 0, log_path.read_text())
                finally:
                    if waiter.poll() is None:
                        helper_gate.unlink(missing_ok=True)
                        app_gate.unlink(missing_ok=True)
                        waiter.terminate()
                        waiter.wait(timeout=10)
            self.assertEqual(binary.read_text(), "dev-build")


if __name__ == "__main__":
    unittest.main(verbosity=2)
