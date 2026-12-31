"""scripts/release.py without network, git pushes or real keys: python -m unittest scripts/tests/test_release.py"""
import argparse
import base64
import importlib.util
import json
import os
import re
import shutil
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

spec = importlib.util.spec_from_file_location("release", Path(__file__).resolve().parents[1] / "release.py")
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
release.say = lambda message: None

LIVE_PAGE = """<body>
  <p>버전 0.4.47</p>
  <a class="button" href="0.4.47/MightyCode-macos.zip">Mac</a>
  <a class="button" href="0.4.47/MightyCode-windows-x64-setup.exe">Windows</a>
  <a class="button" href="android/MightyCode-android.apk" download="MightyCode-0.4.47.apk">Android</a>
  <p>0.4.35 이후 설치한 앱 위에 그대로 업데이트됩니다.</p>
</body>"""



def make_mac_zip(path, version, marker="", key=None, url=None, engine="", app_engine=""):
    """A Mac release zip as far as check_mac_package reads it: Info.plist and, for a stale build, a browser engine file under it."""
    import plistlib, zipfile
    info = {"CFBundleShortVersionString": version, "MarkerForTests": marker,
            "MightyUpdatePublicKey": release.PUBLIC_KEY if key is None else key,
            "MightyUpdateManifestURL": f"{release.PUBLIC_BASE}/latest.json" if url is None else url, "MightyEngine": app_engine}
    info = {k: v for k, v in info.items() if v != ""} | {"MarkerForTests": marker or "-"}
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("MightyCode.app/Contents/Info.plist", plistlib.dumps(info))
        if engine:
            z.writestr(engine, b"engine")


@unittest.skipIf(os.name == "nt", "the scripts are the Mac's")
class ReleaseDoneTests(unittest.TestCase):
    """MC-587: the event is said to be sent only when the app answered, and an old `mighty` script is never run."""

    ANSWER = '{\n  "event": "release.done",\n  "fired": 2\n}'
    WRITTEN = Path(__file__).resolve().parents[2] / "native/tauri/src-tauri/src/shell_command/written.rs"

    def emit(self, script):
        """What release.py says with `script` as the installed command, and whether the script ran."""
        with tempfile.TemporaryDirectory() as folder:
            mighty, ran = os.path.join(folder, "mighty"), os.path.join(folder, "ran")
            with open(mighty, "w", encoding="utf-8") as f:
                f.write(script.replace("@RAN@", ran))
            os.chmod(mighty, 0o755)
            said = []
            with patch.object(release.shutil, "which", return_value=mighty), patch.object(release, "say", side_effect=said.append):
                release.emit_release_done("0.9.1")
            return "\n".join(said), os.path.exists(ran)

    def current(self, body):
        return f'#!/bin/sh\n# Mighty Code: test\ncase "$1" in status|bot|event|loop)\n  echo "$@" > "@RAN@"\n{body} ;;\nesac\n'

    def test_it_is_sent_when_the_app_answers(self):
        said, ran = self.emit(self.current(f"printf '%s' '{self.ANSWER}'"))
        self.assertTrue(ran)
        self.assertIn("앱이 받았습니다 (실행한 트리거 2개)", said)

    def test_an_exit_code_alone_is_no_answer(self):
        for body in ["true", "echo opened", "echo '{}'", "echo '[]'", """echo '{"event": "other", "fired": 1}'""",
                     """echo '{"event": "release.done"}'""", f"printf '%s' '{self.ANSWER}'; exit 1"]:
            said, ran = self.emit(self.current(body))
            self.assertTrue(ran)
            self.assertIn("보내지 못했습니다", said, body)
            self.assertNotIn("받았습니다", said, body)

    def test_the_apps_reason_is_told(self):
        said, _ = self.emit(self.current("echo 'mighty: Mighty Code is not running for this profile' >&2; exit 1"))
        self.assertIn("보내지 못했습니다: mighty: Mighty Code is not running", said)

    def test_a_script_that_does_not_know_events_is_never_run(self):
        """Every script the app has written, each made to leave a mark if it runs."""
        scripts = re.findall(r'r#"(.*?)"#', self.WRITTEN.read_text(encoding="utf-8"), re.S)
        self.assertGreaterEqual(len(scripts), 9)
        knows = ["|event|" in script for script in scripts]
        self.assertEqual(knows, [False] * 6 + [True] * (len(scripts) - 6))
        for script, known in zip(scripts, knows):
            if known:
                continue
            head, rest = script.split("\n", 1)
            said, ran = self.emit(f'{head}\necho ran > "@RAN@"; exit 0\n{rest}\n')
            self.assertFalse(ran, script)
            self.assertIn("보내지 않았습니다", said)
        with tempfile.TemporaryDirectory() as folder:
            for script, known in zip(scripts, knows):
                path = Path(folder, "mighty")
                path.write_text(script + "\n", encoding="utf-8")
                self.assertEqual(release.takes_events(str(path)), known)

    def test_another_programs_script_is_never_run(self):
        said, ran = self.emit('#!/bin/sh\necho x > "@RAN@"\n')
        self.assertFalse(ran)
        self.assertIn("보내지 않았습니다", said)

    def test_no_command_says_nothing(self):
        said = []
        with patch.object(release.shutil, "which", return_value=None), patch.object(release, "say", side_effect=said.append):
            release.emit_release_done("0.9.1")
        self.assertEqual(said, [])


class MacPackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.path = os.path.join(self.tmp, "MightyCode-macos.zip")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_a_release_grade_zip_passes(self):
        make_mac_zip(self.path, "0.4.48")
        with patch.object(release, "say"):
            release.check_mac_package(self.path, "0.4.48")

    def test_which_app_the_zip_holds_is_reported(self):
        for app_engine, words in [("", "(앱: Swift)"), ("tauri", "(앱: Rust (MightyEngine tauri))")]:
            make_mac_zip(self.path, "0.4.48", app_engine=app_engine)
            with patch.object(release, "say") as said:
                release.check_mac_package(self.path, "0.4.48")
            self.assertIn(words, said.call_args.args[0])

    def test_a_zip_with_the_browser_engine_or_without_key_or_address_is_refused(self):
        for kwargs, words in [({"engine": release.MAC_ENGINE[0] + "Chromium Embedded Framework"}, "브라우저 엔진"),
                              ({"engine": release.MAC_ENGINE[1]}, "브라우저 엔진"), ({"key": ""}, "공개 키"), ({"url": ""}, "업데이트 주소")]:
            make_mac_zip(self.path, "0.4.48", **kwargs)
            with self.assertRaises(release.ReleaseError) as caught:
                release.check_mac_package(self.path, "0.4.48")
            self.assertIn(words, str(caught.exception))

    def test_another_version_or_not_a_zip_is_refused(self):
        make_mac_zip(self.path, "0.4.47")
        with self.assertRaises(release.ReleaseError):
            release.check_mac_package(self.path, "0.4.48")
        with open(self.path, "wb") as f:
            f.write(b"x")
        with self.assertRaises(release.ReleaseError):
            release.check_mac_package(self.path, "0.4.48")

class PageTests(unittest.TestCase):
    """The download page is built from scripts/download-page, not edited from the live copy."""
    def test_fills_version_links_apk_and_icon(self):
        page = release.render_page("0.4.52", "0.4.50", has_dmg=False)
        self.assertEqual(release.page_version(page), "0.4.52")
        self.assertIn('href="0.4.52/MightyCode-macos.zip"', page)
        self.assertIn('href="0.4.52/MightyCode-windows-x64-setup.exe"', page)
        self.assertIn('href="0.4.52/MightyCode-windows-arm64.zip"', page)
        self.assertIn('download="MightyCode-0.4.50.apk"', page)
        self.assertEqual(release.page_apk_version(page), "0.4.50")
        self.assertIn('src="data:image/png;base64,', page)
        self.assertNotIn("{{", page)

    def test_the_dmg_blocks_ship_only_with_a_dmg(self):
        without = release.render_page("0.4.52", "0.4.50", has_dmg=False)
        self.assertNotIn("MightyCode-macos.dmg", without)
        self.assertNotIn("dmg-begin", without)
        self.assertNotIn("Apple 공증", without)
        with_dmg = release.render_page("0.4.52", "0.4.50", has_dmg=True)
        self.assertIn('href="0.4.52/MightyCode-macos.dmg"', with_dmg)
        self.assertLess(with_dmg.index("MightyCode-macos.dmg"), with_dmg.index("MightyCode-macos.zip"))
        self.assertIn("Apple 공증", with_dmg)
        self.assertNotIn("dmg-begin", with_dmg)

    def test_every_page_link_is_a_shipped_package_or_a_fixed_path(self):
        page = release.render_page("0.4.52", "0.4.50", has_dmg=True)
        hrefs = re.findall(r'href="([^"]+)"', page)
        shipped = {f"0.4.52/{n}" for n in release.PACKAGES + release.OPTIONAL_PACKAGES}
        self.assertTrue(set(hrefs) <= shipped | {"android/MightyCode-android.apk", "help/"}, hrefs)

    def test_reads_the_version_of_the_old_and_the_new_page(self):
        self.assertEqual(release.page_version(LIVE_PAGE), "0.4.47")
        self.assertEqual(release.page_version('<p class="version">버전 1.2.3</p>'), "1.2.3")
        self.assertIsNone(release.page_version("<p>Mighty</p>"))

    def test_a_field_left_unfilled_stops_the_page(self):
        with self.assertRaises(release.ReleaseError):
            release.render_page("0.4.52", "0.4.50", has_dmg=False, template="<p>{{NOPE}}</p>")


class ManifestTests(unittest.TestCase):
    """A throwaway key signs through make-update-manifest.py's own path; the real key is never touched."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.folder = self.temp.name
        for index, name in enumerate(release.MANIFEST_ROLES.values()):
            with open(os.path.join(self.folder, name), "wb") as f:
                f.write(bytes([index]) * (1000 + index))
        private = Ed25519PrivateKey.generate()
        seed = private.private_bytes(serialization.Encoding.Raw, serialization.PrivateFormat.Raw, serialization.NoEncryption())
        self.key = os.path.join(self.folder, "throwaway.key")
        with open(self.key, "w", encoding="utf-8") as f:
            f.write(base64.b64encode(seed).decode())
        self.public = base64.b64encode(private.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)).decode()
        self.notes = os.path.join(self.folder, "update-notes.md")
        with open(self.notes, "w", encoding="utf-8") as f:
            f.write("- 바뀐 점\n")
        self.out = os.path.join(self.folder, "latest.json")
        release.make_manifest("0.4.48", 1360, self.folder, self.key, self.notes, self.out)
        with open(self.out, encoding="utf-8") as f:
            self.envelope = json.load(f)

    def tearDown(self):
        self.temp.cleanup()

    def verify(self, envelope=None, **overrides):
        args = dict(version="0.4.48", build=1360, folder=self.folder, public_key=self.public)
        args.update(overrides)
        return release.verify_envelope(envelope or self.envelope, **args)

    def test_signed_manifest_matches_files(self):
        payload = self.verify()
        self.assertEqual(payload["version"], "0.4.48")
        self.assertEqual(payload["build"], 1360)
        self.assertEqual(payload["notes"], "- 바뀐 점")
        self.assertEqual(payload["macos"]["url"], f"{release.PUBLIC_BASE}/0.4.48/MightyCode-macos.zip")
        self.assertEqual(payload["windows"]["arm64"]["size"], 1002)

    def test_wrong_public_key_fails(self):
        other = base64.b64encode(Ed25519PrivateKey.generate().public_key().public_bytes(
            serialization.Encoding.Raw, serialization.PublicFormat.Raw)).decode()
        with self.assertRaisesRegex(release.ReleaseError, "서명"):
            self.verify(public_key=other)
        with self.assertRaisesRegex(release.ReleaseError, "서명"):  # the real public key did not sign a throwaway manifest
            self.verify(public_key=release.PUBLIC_KEY)

    def test_tampered_payload_fails(self):
        payload = json.loads(base64.b64decode(self.envelope["payload"]))
        payload["macos"]["size"] += 1
        tampered = dict(self.envelope, payload=base64.b64encode(json.dumps(payload).encode()).decode())
        with self.assertRaisesRegex(release.ReleaseError, "서명"):
            self.verify(tampered)

    def test_changed_file_fails_size_and_sha(self):
        with open(os.path.join(self.folder, "MightyCode-windows-x64.zip"), "ab") as f:
            f.write(b"x")
        with self.assertRaisesRegex(release.ReleaseError, "x64 size.*x64 sha256"):
            self.verify()

    def test_same_size_different_bytes_fails_sha(self):
        path = os.path.join(self.folder, "MightyCode-macos.zip")
        with open(path, "r+b") as f:
            f.write(b"\xff")
        with self.assertRaisesRegex(release.ReleaseError, "macos sha256"):
            self.verify()

    def test_notes_with_a_bom_are_signed_without_it(self):
        with open(self.notes, "w", encoding="utf-8-sig") as f:
            f.write("- 바뀐 점\n")
        release.make_manifest("0.4.48", 1360, self.folder, self.key, self.notes, self.out)
        with open(self.out, encoding="utf-8") as f:
            self.assertEqual(self.verify(json.load(f))["notes"], "- 바뀐 점")

    def test_wrong_version_or_build_fails(self):
        with self.assertRaisesRegex(release.ReleaseError, "버전"):
            self.verify(version="0.4.49")
        with self.assertRaisesRegex(release.ReleaseError, "build"):
            self.verify(build=1)


class CiManifestTests(unittest.TestCase):
    """manifest without --sign-key: gh is a fake that dispatches, lists runs and 'downloads' a manifest signed with a throwaway key."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        patcher = patch.object(release, "RELEASE_ROOT", self.temp.name)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.addCleanup(self.temp.cleanup)
        self.folder = release.release_dir("0.4.48")
        os.makedirs(self.folder)
        files = {}
        for index, name in enumerate(release.MANIFEST_ROLES.values()):
            path = os.path.join(self.folder, name)
            with open(path, "wb") as f:
                f.write(bytes([index]) * (1000 + index))
            files[name] = {"sha256": release.digest(path), "size": os.path.getsize(path)}
        self.notes = "- 바뀐 점\n- 둘째 줄 \"따옴표\" $HOME `x`\n"
        with open(release.update_notes_path("0.4.48"), "w", encoding="utf-8-sig") as f:  # a BOM, as Notepad writes
            f.write(self.notes)
        with open(release.notes_path("0.4.48"), "w", encoding="utf-8") as f:
            f.write("{{DATE}} · Mac build {{MAC_BUILD}}\n")
        private = Ed25519PrivateKey.generate()
        seed = private.private_bytes(serialization.Encoding.Raw, serialization.PrivateFormat.Raw, serialization.NoEncryption())
        self.key = os.path.join(self.temp.name, "throwaway.key")
        with open(self.key, "w", encoding="utf-8") as f:
            f.write(base64.b64encode(seed).decode())
        self.public = base64.b64encode(private.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)).decode()
        self.state = {"version": "0.4.48", "done": {s: "x" for s in release.STEPS[:5]},
                      "data": {"build": 1360, "buildCommit": "fix", "runs": {"macos": 7, "windows": 8}, "files": files}}
        self.calls, self.dispatches = [], []
        fetch = patch.object(release, "fetch", return_value=LIVE_PAGE.encode("utf-8"))
        sleep = patch.object(release.time, "sleep")
        fetch.start(), sleep.start()
        self.addCleanup(fetch.stop)
        self.addCleanup(sleep.stop)

    def fake_gh(self, conclusion="success", signed_notes=None, ci_build=1360, extra=lambda token: []):
        """extra(token): more listed runs, e.g. a same-token run on another branch."""
        listed = []

        def sh(args, **_):
            self.calls.append(list(args))
            if args[:3] == ["gh", "workflow", "run"]:
                fields = dict(args[i + 1].split("=", 1) for i, x in enumerate(args) if x == "-f")
                self.dispatches.append(fields)
                return ""
            if args[:3] == ["gh", "run", "list"]:
                self.assertEqual(args[args.index("--workflow") + 1], "release-manifest.yml")
                # GitHub's filtered list can miss a new run for most of an hour: the runs are filtered here, not by gh.
                self.assertNotIn("--event", args)
                self.assertNotIn("--branch", args)
                token = self.dispatches[-1]["request"]
                other = {"databaseId": 98, "displayTitle": "Release manifest 0.4.48 [0.4.48-earlier]", "status": "completed",
                         "conclusion": "success", "url": "u98", "createdAt": "t", "headBranch": "main", "headSha": "s98"}
                listed.append(token)
                if len(listed) == 1:  # the dispatched run is not listed yet
                    return json.dumps([other])
                mine = {"databaseId": 99 + len(self.dispatches), "displayTitle": f"Release manifest 0.4.48 [{token}]",
                        "status": "in_progress" if len(listed) == 2 else "completed",
                        "conclusion": "" if len(listed) == 2 else conclusion, "url": "u", "createdAt": "t",
                        "headBranch": "main", "headSha": "a1b2"}
                return json.dumps([other] + extra(token) + [mine])
            if args[:3] == ["gh", "run", "download"]:
                self.assertEqual(args[args.index("-n") + 1], "MightyCode-release-manifest")
                target = args[args.index("-D") + 1]
                os.makedirs(target, exist_ok=True)
                notes_file = os.path.join(self.temp.name, "ci-notes.md")
                with open(notes_file, "w", encoding="utf-8", newline="\n") as f:
                    f.write(signed_notes or base64.b64decode(self.dispatches[-1]["notes_b64"]).decode("utf-8"))
                fields = self.dispatches[-1]
                release.make_manifest(fields["version"], ci_build, self.folder, self.key, notes_file,
                                      os.path.join(target, "latest.json"))
                return ""
            raise AssertionError(args)
        return patch.object(release, "sh", side_effect=sh)

    def manifest(self, *flags):
        release.step_manifest(self.state, release.parser().parse_args(["manifest"] + list(flags)))

    def test_dispatches_finds_its_run_downloads_and_checks_with_the_public_key(self):
        with self.fake_gh():
            with self.assertRaisesRegex(release.ReleaseError, "서명"):  # the real public key did not sign a throwaway manifest
                self.manifest()
        self.assertNotIn("manifest", self.state["done"])
        dispatch = next(c for c in self.calls if c[:3] == ["gh", "workflow", "run"])
        self.assertEqual(dispatch[3:6], ["release-manifest.yml", "--ref", "main"])
        fields = self.dispatches[0]
        self.assertEqual({k: fields[k] for k in ("version", "macos_run", "windows_run")},
                         {"version": "0.4.48", "macos_run": "7", "windows_run": "8"})
        self.assertNotIn("build", fields)  # the workflow counts it from the runs' commit
        self.assertEqual(base64.b64decode(fields["notes_b64"]).decode("utf-8"), self.notes)  # no BOM, quotes intact
        self.assertEqual(self.state["data"]["manifestRun"], 100)  # not the earlier completed run 98
        self.assertEqual(self.state["data"]["manifestRunSha"], "a1b2")
        self.calls, self.dispatches = [], []
        with self.fake_gh(), patch.object(release, "PUBLIC_KEY", self.public):
            self.manifest()
        self.assertIn("manifest", self.state["done"])
        with open(os.path.join(self.folder, "latest.json"), encoding="utf-8") as f:
            payload = release.envelope_payload(json.load(f))
        self.assertEqual(payload["notes"], self.notes.strip())
        self.assertEqual(payload["windows"]["arm64"]["url"], f"{release.PUBLIC_BASE}/0.4.48/MightyCode-windows-arm64.zip")
        self.assertEqual([c[3] for c in self.calls if c[:3] == ["gh", "run", "download"]], ["100"])
        self.assertFalse(os.path.exists(os.path.join(self.folder, "_download")))

    def test_a_failed_run_stops_without_downloading(self):
        with self.fake_gh(conclusion="failure"), patch.object(release, "PUBLIC_KEY", self.public):
            with self.assertRaisesRegex(release.ReleaseError, "failure.*gh run view 100 --log-failed"):
                self.manifest()
        self.assertFalse([c for c in self.calls if c[:3] == ["gh", "run", "download"]])
        self.assertNotIn("manifest", self.state["done"])
        self.assertEqual(self.state["data"]["manifestRun"], 100)

    def test_a_build_number_other_than_the_recorded_one_fails(self):
        with self.fake_gh(ci_build=1361), patch.object(release, "PUBLIC_KEY", self.public):
            with self.assertRaisesRegex(release.ReleaseError, "build 1361"):
                self.manifest()
        self.assertNotIn("manifest", self.state["done"])

    def test_runs_on_other_branches_are_ignored_and_duplicates_stop(self):
        def other_branch(token):
            return [{"databaseId": 50, "displayTitle": f"Release manifest 0.4.48 [{token}]", "status": "completed",
                     "conclusion": "success", "url": "u50", "createdAt": "t", "headBranch": "feature", "headSha": "f"}]
        with self.fake_gh(extra=other_branch), patch.object(release, "PUBLIC_KEY", self.public):
            self.manifest()
        self.assertEqual(self.state["data"]["manifestRun"], 100)
        self.assertEqual([c[3] for c in self.calls if c[:3] == ["gh", "run", "download"]], ["100"])

        def duplicate(token):
            return [dict(other_branch(token)[0], headBranch="main")]
        self.calls = []
        with self.fake_gh(extra=duplicate), patch.object(release, "PUBLIC_KEY", self.public):
            with self.assertRaisesRegex(release.ReleaseError, "실행이 2개"):
                self.manifest()
        self.assertFalse([c for c in self.calls if c[:3] == ["gh", "run", "download"]])

    def test_notes_that_differ_from_update_notes_fail(self):
        with self.fake_gh(signed_notes="- 다른 내용\n"), patch.object(release, "PUBLIC_KEY", self.public):
            with self.assertRaisesRegex(release.ReleaseError, "notes"):
                self.manifest()
        self.assertNotIn("manifest", self.state["done"])

    def test_new_ci_runs_dispatch_again_with_the_new_run_ids(self):
        with self.fake_gh(), patch.object(release, "PUBLIC_KEY", self.public):
            self.manifest()
            self.state["data"]["runs"] = {"macos": 3, "windows": 4}
            release.mark_done(self.state, "ci")
            self.assertNotIn("manifest", self.state["done"])
            self.manifest()
        self.assertEqual([(d["macos_run"], d["windows_run"]) for d in self.dispatches], [("7", "8"), ("3", "4")])
        self.assertNotEqual(self.dispatches[0]["request"], self.dispatches[1]["request"])
        self.assertEqual(self.state["data"]["manifestRun"], 101)
        self.assertIn("manifest", self.state["done"])

    def test_a_package_changed_after_download_or_an_apk_of_another_tree_is_never_signed(self):
        import zipfile
        apk = os.path.join(self.temp.name, "app.apk")
        with zipfile.ZipFile(apk, "w") as z:
            z.writestr("assets/fingerprint", "c" * 40)
        with self.fake_gh(), patch.object(release, "PUBLIC_KEY", self.public), patch.object(release, "phone_fingerprint", return_value="d" * 40):
            with self.assertRaisesRegex(release.ReleaseError, "런타임 지문"):
                self.manifest("--apk", apk)
            with open(os.path.join(self.folder, "MightyCode-macos.zip"), "ab") as f:
                f.write(b"!")
            with self.assertRaisesRegex(release.ReleaseError, "MightyCode-macos.zip.*download 뒤에 바뀌었습니다"):
                self.manifest()
        self.assertEqual(self.calls, [])
        self.assertNotIn("manifest", self.state["done"])

    def test_a_local_sign_key_signs_without_ci(self):
        with self.fake_gh(), patch.object(release, "PUBLIC_KEY", self.public):
            self.manifest("--sign-key", self.key)
        self.assertEqual(self.calls, [])
        self.assertIn("manifest", self.state["done"])
        with self.assertRaisesRegex(release.ReleaseError, "서명 키 파일이 없습니다"):
            self.manifest("--sign-key", self.key + ".missing")


class StateTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        patcher = patch.object(release, "RELEASE_ROOT", self.temp.name)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.addCleanup(self.temp.cleanup)

    def test_steps_run_in_order(self):
        state = release.load_state("0.4.48")
        self.assertEqual(release.next_step(state), "check")
        with self.assertRaisesRegex(release.ReleaseError, "check, version, push, ci, download"):
            release.require_previous(state, "manifest")
        release.require_previous(state, "manifest", force=True)
        for step in release.STEPS[:5]:
            release.mark_done(state, step)
        release.require_previous(state, "manifest")
        self.assertEqual(release.next_step(release.load_state("0.4.48")), "manifest")

    def test_redoing_a_producer_reopens_later_steps(self):
        state = release.load_state("0.4.48")
        for step in release.STEPS[:8]:
            release.mark_done(state, step)
        release.mark_done(state, "manifest")
        self.assertEqual(release.next_step(state), "page")
        self.assertNotIn("upload", state["done"])
        release.mark_done(state, "check")  # re-checking keeps the work done since
        self.assertIn("manifest", state["done"])

    def test_publishing_steps_need_yes(self):
        state = release.load_state("0.4.48")
        state["data"]["commit"] = "abc"
        args = release.parser().parse_args(["push"])
        with patch.object(release, "sh", return_value="") as sh, patch.object(release, "sh_ok", return_value=False):
            with self.assertRaisesRegex(release.ReleaseError, "--yes"):
                release.step_push(state, args)
        self.assertFalse([c for c in sh.call_args_list if c.args[0][:2] == ["git", "push"]])
        self.assertNotIn("push", state["done"])

    def test_no_step_runs_before_the_ones_ahead_of_it(self):
        for step in release.STEPS[1:]:
            state = release.load_state("0.4.48")
            state["done"] = {s: "x" for s in release.STEPS if s != release.STEPS[release.STEPS.index(step) - 1] and s != step}
            ran = []
            with self.subTest(step), patch.dict(release.HANDLERS, {step: lambda *_: ran.append(1)}):
                with self.assertRaises(release.ReleaseError):
                    release.run_step(step, state, release.parser().parse_args([step, "--yes"]))
                self.assertEqual(ran, [])

    def fake_git_and_gh(self, conclusions, run_ids=(7, 8)):
        def sh(args, **_):
            if args[:2] == ["git", "rev-parse"]:
                return args[2]
            if args[:2] == ["git", "fetch"]:
                return ""
            if args[:2] == ["git", "rev-list"]:
                return "1360"
            if args[:2] == ["git", "show"]:
                return "0.4.48"
            if args[:3] == ["gh", "run", "list"]:
                workflow = args[args.index("--workflow") + 1]
                return json.dumps([{"databaseId": run_ids[0] if "macos" in workflow else run_ids[1], "status": "completed",
                                    "headBranch": "main", "conclusion": conclusions[workflow], "url": "u", "createdAt": "t"}])
            if args[:3] == ["gh", "run", "view"]:
                return json.dumps({"jobs": [{"name": "changes", "conclusion": "success"}, {"name": "build", "conclusion": "success"}]})
            raise AssertionError(args)
        return patch.object(release, "sh", side_effect=sh)

    def test_ci_records_runs_and_build_number_or_names_the_failure(self):
        args = release.parser().parse_args(["ci"])
        state = release.load_state("0.4.48")
        state["data"]["commit"] = "c0ffee"
        with patch.object(release, "sh_ok", return_value=True):
            with self.fake_git_and_gh({"native-macos.yml": "success", "native-windows.yml": "failure"}):
                with self.assertRaisesRegex(release.ReleaseError, "windows: failure.*gh run view 8 --log-failed"):
                    release.step_ci(state, args)
            self.assertNotIn("ci", state["done"])
            with self.fake_git_and_gh({"native-macos.yml": "success", "native-windows.yml": "success"}):
                release.step_ci(state, args)
        self.assertEqual(state["data"]["runs"], {"macos": 7, "windows": 8})
        self.assertEqual((state["data"]["build"], state["data"]["buildCommit"]), (1360, "c0ffee"))
        self.assertIn("ci", state["done"])

    def test_ci_commit_must_already_be_on_origin_main(self):
        state = release.load_state("0.4.48")
        state["data"]["commit"] = "c0ffee"
        args = release.parser().parse_args(["ci", "--commit", "feature"])

        def on_main(command):
            return not (command[:3] == ["git", "merge-base", "--is-ancestor"] and command[3] == "feature")
        with patch.object(release, "sh_ok", side_effect=on_main), \
                self.fake_git_and_gh({"native-macos.yml": "success", "native-windows.yml": "success"}) as sh:
            with self.assertRaisesRegex(release.ReleaseError, "먼저 main에 push"):
                release.step_ci(state, args)
        self.assertFalse([c for c in sh.call_args_list if c.args[0][:2] == ["gh", "run"]])  # no waiting at all

    def test_a_ci_fix_must_follow_the_release_commit_and_keep_its_version(self):
        state = release.load_state("0.4.48")
        state["data"]["commit"] = "c0ffee"
        args = release.parser().parse_args(["ci", "--commit", "fix"])
        green = {"native-macos.yml": "success", "native-windows.yml": "success"}

        def not_after_the_release(command):
            return command[3:] != ["c0ffee", "fix"]
        with patch.object(release, "sh_ok", side_effect=not_after_the_release), self.fake_git_and_gh(green):
            with self.assertRaisesRegex(release.ReleaseError, "릴리스 커밋 뒤의 커밋이 아닙니다"):
                release.step_ci(state, args)
        state["version"] = "0.4.49"  # the fake's commit holds VERSION 0.4.48
        with patch.object(release, "sh_ok", return_value=True), self.fake_git_and_gh(green):
            with self.assertRaisesRegex(release.ReleaseError, "VERSION이 0.4.49이 아닙니다"):
                release.step_ci(state, args)
        self.assertNotIn("ci", state["done"])

    def test_a_cancelled_run_is_not_the_commits_run(self):
        def run(number, conclusion, created):
            return {"databaseId": number, "status": "completed", "conclusion": conclusion, "headBranch": "main", "createdAt": created}
        listed = json.dumps([run(1, "success", "a"), run(2, "cancelled", "b")])
        with patch.object(release, "sh", side_effect=lambda args, **_: listed if "push" in args else "[]"):
            self.assertEqual(release.find_run("native-macos.yml", "c0ffee")["databaseId"], 1)

    def test_a_run_that_skipped_every_build_made_no_package(self):
        def skipped(*conclusions):
            jobs = [{"name": "changes", "conclusion": "success"}] + [{"name": f"b{i}", "conclusion": c} for i, c in enumerate(conclusions)]
            with patch.object(release, "sh", return_value=json.dumps({"jobs": jobs})):
                return release.build_skipped(7)
        self.assertTrue(skipped("skipped", "skipped"))
        self.assertFalse(skipped("skipped", "success"))
        self.assertFalse(skipped())

    def test_ci_on_another_commit_reopens_download_and_redownloads(self):
        state = release.load_state("0.4.48")
        state["data"]["commit"] = "c0ffee"
        folder = release.release_dir("0.4.48")
        os.makedirs(folder, exist_ok=True)
        downloads = []

        def fake_download(run_id):
            def sh(args, **_):
                self.assertEqual(args[:3], ["gh", "run", "download"])
                downloads.append(args[3])
                target = args[args.index("-D") + 1]
                os.makedirs(target, exist_ok=True)
                for name in release.ARTIFACTS[args[args.index("-n") + 1]][1]:
                    if name == "MightyCode-macos.zip":
                        make_mac_zip(os.path.join(target, name), "0.4.48", marker=run_id)
                    elif not name.endswith(".sha256"):
                        with open(os.path.join(target, name), "w", encoding="utf-8") as f:
                            f.write(f"{name} from run {run_id}")
                        if "windows" in name:
                            with open(os.path.join(target, name + ".sha256"), "w", encoding="ascii") as f:
                                f.write(release.digest(os.path.join(target, name)) + "  " + name + "\n")
                return ""
            return patch.object(release, "sh", side_effect=sh)

        ok = {"native-macos.yml": "success", "native-windows.yml": "success"}
        with patch.object(release, "sh_ok", return_value=True):
            with self.fake_git_and_gh(ok, run_ids=(1, 2)):
                release.step_ci(state, release.parser().parse_args(["ci"]))
            with fake_download("A"):
                release.step_download(state, release.parser().parse_args(["download"]))
            self.assertEqual(downloads, ["1", "2", "2"])
            release.mark_done(state, "manifest")
            old = state["data"]["files"]["MightyCode-macos.zip"]["sha256"]
            # The same runs again: nothing reopens and nothing is fetched again.
            with self.fake_git_and_gh(ok, run_ids=(1, 2)):
                release.step_ci(state, release.parser().parse_args(["ci"]))
            self.assertIn("manifest", state["done"])
            with fake_download("A"):
                release.step_download(state, release.parser().parse_args(["download"]))
            self.assertEqual(len(downloads), 3)
            release.mark_done(state, "manifest")
            # A CI-fix commit: new runs, so download and manifest are open again and the files are replaced.
            with self.fake_git_and_gh(ok, run_ids=(3, 4)):
                release.step_ci(state, release.parser().parse_args(["ci", "--commit", "fix"]))
            self.assertEqual(state["data"]["buildCommit"], "fix")
            self.assertNotIn("download", state["done"])
            self.assertNotIn("manifest", state["done"])
            with fake_download("B"):
                release.step_download(state, release.parser().parse_args(["download"]))
        self.assertEqual(downloads[3:], ["3", "4", "4"])
        self.assertNotEqual(state["data"]["files"]["MightyCode-macos.zip"]["sha256"], old)
        import plistlib, zipfile
        with zipfile.ZipFile(os.path.join(folder, "MightyCode-macos.zip")) as z:
            self.assertEqual(plistlib.loads(z.read("MightyCode.app/Contents/Info.plist"))["MarkerForTests"], "B")

    def test_publishing_steps_refuse_force(self):
        state = release.load_state("0.4.48")
        for step in ("push", "upload", "github"):
            with self.assertRaisesRegex(release.ReleaseError, "--force"):
                release.run_step(step, state, release.parser().parse_args([step, "--force", "--yes"]))

    def test_notes_template_fills_known_values_and_flags_the_rest(self):
        release.ensure_notes("0.4.48")
        with open(release.notes_path("0.4.48"), encoding="utf-8") as f:
            text = f.read()
        self.assertTrue(text.startswith("{{DATE}} · Mac build {{MAC_BUILD}} · Windows (beta) x64·ARM64 · Android {{ANDROID}}"))
        self.assertIn("<details open>\n<summary><b>한국어</b></summary>", text)
        filled = release.fill_notes(text, {"DATE": "2026-11-02", "MAC_BUILD": 1360, "SHA:MightyCode-macos.zip": "ab" * 32})
        self.assertTrue(filled.startswith("2026-11-02 · Mac build 1360 ·"))
        self.assertIn("`" + "ab" * 32 + "`", filled)
        left = release.unfinished_notes(filled)
        self.assertIn(release.PLACEHOLDER, left)
        self.assertIn("{{ANDROID}}", left)
        self.assertNotIn("{{DATE}}", left)

    def test_notes_are_rendered_again_from_the_template_each_time(self):
        with open(release.notes_path("0.4.48"), "w", encoding="utf-8-sig") as f:  # a BOM, as Notepad writes
            f.write("{{DATE}} · Mac build {{MAC_BUILD}} · Android {{ANDROID}}\n{{SHA:MightyCode-macos.zip}}\n{{ANDROID_ROW}}\n")
        state = release.load_state("0.4.48")
        state["data"].update(date="2026-11-02", build=1360, previousApk="0.4.47",
                             files={"MightyCode-macos.zip": {"sha256": "a" * 64, "size": 1}})
        first = release.render_notes(state)
        self.assertTrue(first.startswith("2026-11-02 · Mac build 1360 · Android 0.4.47\n" + "a" * 64))
        self.assertIn("Android: 0.4.47 APK — https://github.com/athens96/MightyCode/releases/tag/v0.4.47", first)
        state["data"].update(build=1362, files={"MightyCode-macos.zip": {"sha256": "b" * 64, "size": 2}},
                             apk={"version": "0.4.48", "path": "x.apk", "sha256": "c" * 64, "size": 3})
        second = release.render_notes(state)
        self.assertNotIn("a" * 64, second)
        self.assertIn("Mac build 1362 · Android 0.4.48\n" + "b" * 64, second)
        self.assertIn("| MightyCode-0.4.48.apk (Android) | `" + "c" * 64 + "` | 3 |", second)
        with open(release.rendered_notes_path("0.4.48"), encoding="utf-8") as f:
            self.assertEqual(f.read(), second)
        self.assertIn("{{SHA:MightyCode-macos.zip}}", release.read_text(release.notes_path("0.4.48")))  # template untouched
        with open(release.notes_path("0.4.48"), "w", encoding="utf-8") as f:
            f.write("\n")
        with self.assertRaisesRegex(release.ReleaseError, "비었습니다"):
            release.render_notes(state)


LIVE_OLDER = json.dumps({"format": release.FORMAT, "version": "0.4.47", "payload": "", "signature": ""}).encode()


class PublishTests(unittest.TestCase):
    """upload and github on a made-up release folder; wrangler and gh are fakes that only record."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        patcher = patch.object(release, "RELEASE_ROOT", self.temp.name)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.addCleanup(self.temp.cleanup)
        self.folder = release.release_dir("0.4.48")
        os.makedirs(self.folder)
        files = {}
        for name in release.PACKAGES + ["latest.json", "index.html", "MightyCode-0.4.48.apk"]:
            path = os.path.join(self.folder, name)
            with open(path, "w", encoding="utf-8") as f:
                f.write("{}" if name == "latest.json" else name)
            if name in release.PACKAGES:
                files[name] = {"sha256": release.digest(path), "size": os.path.getsize(path)}
        apk = os.path.join(self.folder, "MightyCode-0.4.48.apk")
        self.state = {"version": "0.4.48", "done": {s: "x" for s in release.STEPS[:7]},
                      "data": {"build": 1360, "buildCommit": "fix", "files": files, "date": "2026-11-02",
                               "apk": {"version": "0.4.48", "path": apk, "sha256": release.digest(apk), "size": os.path.getsize(apk)}}}
        with open(release.notes_path("0.4.48"), "w", encoding="utf-8") as f:
            f.write("{{DATE}} · Mac build {{MAC_BUILD}} · Android {{ANDROID}}\n본문\n")
        payload = {"macos": {"sha256": "m"}, "windows": {"x64": {"sha256": "x"}, "arm64": {"sha256": "a"}}}
        verify = patch.object(release, "verify_envelope", return_value=payload)
        verify.start()
        self.addCleanup(verify.stop)
        self.calls = []

    def recording_sh(self, fail=lambda args: False, outputs=None):
        def sh(args, **_):
            self.calls.append(list(args))
            if fail(args):
                raise release.ReleaseError("fake failure")
            for prefix, output in (outputs or {}).items():
                if " ".join(args).startswith(prefix):
                    if isinstance(output, Exception):
                        raise output
                    return output
            return ""
        return patch.object(release, "sh", side_effect=sh)

    def upload(self, *flags, live=LIVE_OLDER):
        fetch = patch.object(release, "fetch", side_effect=live if isinstance(live, Exception) else (lambda url: live))
        with fetch, patch.object(release.time, "sleep"):
            release.step_upload(self.state, release.parser().parse_args(["upload"] + list(flags)))

    def targets(self):
        return [c[4] for c in self.calls if c[:4] == ["wrangler", "r2", "object", "put"]]

    def test_upload_without_yes_or_with_dry_run_sends_nothing(self):
        with self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "--yes"):
                self.upload()
            self.upload("--dry-run", "--yes")
        self.assertEqual(self.calls, [])
        self.assertNotIn("upload", self.state["done"])

    def test_upload_order_with_apk(self):
        with self.recording_sh():
            self.upload("--yes")
        self.assertEqual(self.targets()[5:], ["mightycode/mightycode/latest.json", "mightycode/mightycode/android/MightyCode-android.apk",
                                              "mightycode/mightycode/index.html", "mightycode/mightycode/",
                                              # Then the address the apps from before the rename read: the same manifest and a page that points on.
                                              "mightyclaude/mightyclaude/latest.json", "mightyclaude/mightyclaude/index.html", "mightyclaude/mightyclaude/"])
        legacy = [c for c in self.calls if "mightyclaude/mightyclaude/latest.json" in c][0]
        self.assertEqual(legacy[legacy.index("--file") + 1], os.path.join(self.folder, "latest.json"))
        with open(os.path.join(self.folder, "legacy-index.html"), encoding="utf-8") as f:
            self.assertIn(f'url={release.PUBLIC_BASE}/"', f.read())
        self.assertIn("upload", self.state["done"])

    def test_upload_sends_nothing_when_the_manifest_or_the_apk_is_not_the_checked_one(self):
        with self.recording_sh():
            with patch.object(release, "verify_envelope", side_effect=release.ReleaseError("서명이 맞지 않습니다")):
                with self.assertRaisesRegex(release.ReleaseError, "서명"):
                    self.upload("--yes")
            with open(self.state["data"]["apk"]["path"], "a", encoding="utf-8") as f:
                f.write("!")
            with self.assertRaisesRegex(release.ReleaseError, "MightyCode-0.4.48.apk.*sha256"):
                self.upload("--yes")
        self.assertEqual(self.calls, [])
        self.assertNotIn("upload", self.state["done"])

    def test_github_publishes_nothing_with_unfinished_notes_or_a_changed_package(self):
        args = release.parser().parse_args(["github", "--yes"])
        with self.recording_sh():
            with open(os.path.join(self.folder, "MightyCode-macos.zip"), "a", encoding="utf-8") as f:
                f.write("!")
            with self.assertRaisesRegex(release.ReleaseError, "MightyCode-macos.zip.*sha256"):
                release.step_github(self.state, args)
            with open(release.notes_path("0.4.48"), "a", encoding="utf-8") as f:
                f.write(release.PLACEHOLDER + "\n")
            with self.assertRaisesRegex(release.ReleaseError, "채울 곳이 남았습니다"):
                release.step_github(self.state, args)
        self.assertEqual(self.calls, [])
        self.assertNotIn("github", self.state["done"])

    def test_the_page_never_links_a_package_that_does_not_go_up(self):
        page = '<p class="version">버전 0.4.48</p><a href="0.4.48/MightyCode-linux.zip">'
        with patch.object(release, "fetch", return_value=LIVE_PAGE.encode("utf-8")), patch.object(release, "render_page", return_value=page):
            with self.assertRaisesRegex(release.ReleaseError, "MightyCode-linux.zip"):
                release.step_page(self.state, release.parser().parse_args(["page"]))

    def verify_release(self, version="0.4.48", page_version="0.4.48", wrong_size=None, draft=False, without=None):
        """step_verify against a public release that is right except for what is named; None, or the error it stops with."""
        self.state["done"] = {s: "x" for s in release.STEPS[:9]}
        sizes = {f"{release.PUBLIC_BASE}/0.4.48/{n}": i["size"] for n, i in self.state["data"]["files"].items()}
        sizes[f"{release.PUBLIC_BASE}/android/MightyCode-android.apk"] = self.state["data"]["apk"]["size"]
        assets = [{"name": os.path.basename(p)} for p in release.release_assets(self.state) if os.path.basename(p) != without]
        page = f'<p class="version">버전 {page_version}</p><a href="{page_version}/MightyCode-macos.zip">'

        def verify(envelope, wanted, *_, **__):
            if envelope["version"] != wanted:
                raise release.ReleaseError("공개 latest.json이 다른 버전입니다")
        with patch.object(release, "fetch_json", return_value={"version": version}), patch.object(release, "verify_envelope", side_effect=verify), \
                patch.object(release, "head_size", side_effect=lambda url: sizes[url] + (url.endswith(wrong_size) if wrong_size else 0)), \
                patch.object(release, "fetch", return_value=page.encode("utf-8")), \
                patch.object(release, "sh", return_value=json.dumps({"assets": assets, "isDraft": draft})), \
                patch.object(release, "emit_release_done") as emitted:
            try:
                release.step_verify(self.state, release.parser().parse_args(["verify"]))
                error = None
            except release.ReleaseError as raised:
                error = str(raised)
        self.assertEqual(emitted.called, error is None)
        self.assertEqual("verify" in self.state["done"], error is None)
        return error

    def test_verify_ends_the_release_only_when_all_that_is_public_is_right(self):
        self.assertIsNone(self.verify_release())
        self.assertIn("다른 버전", self.verify_release(version="0.4.47"))
        self.assertIn("MightyCode-macos.zip 크기", self.verify_release(wrong_size="MightyCode-macos.zip"))
        self.assertIn("MightyCode-android.apk 크기", self.verify_release(wrong_size="MightyCode-android.apk"))
        self.assertIn("내려받기 페이지", self.verify_release(page_version="0.4.47"))
        self.assertIn("초안", self.verify_release(draft=True))
        self.assertIn("없는 첨부: MightyCode-macos.zip", self.verify_release(without="MightyCode-macos.zip"))

    def test_upload_stops_at_the_first_failure(self):
        with self.recording_sh(fail=lambda args: True):
            with self.assertRaisesRegex(release.ReleaseError, "세 번 실패"):
                self.upload("--yes")
        self.assertEqual(self.targets(), ["mightycode/mightycode/0.4.48/MightyCode-macos.zip"] * 3)
        self.assertNotIn("upload", self.state["done"])

    def test_upload_refuses_an_unreadable_live_manifest_unless_allowed(self):
        with self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "--allow-unreadable-live"):
                self.upload("--yes", live=release.FetchError("offline"))
            self.assertEqual(self.calls, [])
            self.upload("--yes", "--allow-unreadable-live", live=release.FetchError("offline"))
        self.assertIn("upload", self.state["done"])

    def test_upload_refuses_a_newer_or_different_live_release(self):
        newer = json.dumps({"version": "0.4.49"}).encode()
        same = json.dumps({"version": "0.4.48", "payload": base64.b64encode(json.dumps(
            {"macos": {"sha256": "other"}, "windows": {}}).encode()).decode()}).encode()
        with self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "더 새 버전"):
                self.upload("--yes", live=newer)
            with self.assertRaisesRegex(release.ReleaseError, "--force-overwrite-live"):
                self.upload("--yes", live=same)
            self.assertEqual(self.calls, [])
            self.upload("--yes", "--force-overwrite-live", live=same)
        self.assertIn("upload", self.state["done"])

    def test_upload_refuses_files_over_the_wrangler_limit_or_changed(self):
        with self.recording_sh(), patch.object(release, "MAX_UPLOAD_BYTES", 10):
            with self.assertRaisesRegex(release.ReleaseError, "300 MiB"):
                self.upload("--dry-run")
        with open(os.path.join(self.folder, "MightyCode-windows-x64-setup.exe"), "a", encoding="utf-8") as f:
            f.write("!")
        with self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "x64-setup.exe.*sha256"):
                self.upload("--dry-run")
        self.state["data"]["files"] = {}
        with self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "download"):
                self.upload("--dry-run")
        self.assertEqual(self.calls, [])

    def test_download_refuses_files_over_the_wrangler_limit(self):
        runs = {"macos": 1, "windows": 2}
        state = {"version": "0.4.48", "done": {},
                 "data": {"runs": runs, "sources": {a: runs[w] for a, (w, _) in release.ARTIFACTS.items()}}}
        for _, names in release.ARTIFACTS.values():
            for name in names:
                if name.endswith(".sha256"):
                    with open(os.path.join(self.folder, name), "w", encoding="ascii") as f:
                        f.write(release.digest(os.path.join(self.folder, name[:-len(".sha256")])) + "  x\n")
        with patch.object(release, "MAX_UPLOAD_BYTES", 10), self.recording_sh():
            with self.assertRaisesRegex(release.ReleaseError, "300 MiB"):
                release.step_download(state, release.parser().parse_args(["download"]))
        self.assertEqual(self.calls, [])  # the files were already there from the same runs
        self.assertNotIn("download", state["done"])

    def test_download_refuses_a_package_its_sha256_file_does_not_name(self):
        runs = {"macos": 1, "windows": 2}
        state = {"version": "0.4.48", "done": {},
                 "data": {"runs": runs, "sources": {a: runs[w] for a, (w, _) in release.ARTIFACTS.items()}}}
        sums = [name for _, names in release.ARTIFACTS.values() for name in names if name.endswith(".sha256")]
        for name in sums:
            with open(os.path.join(self.folder, name), "w", encoding="ascii") as f:
                f.write("0" * 64 + "  x\n")
        with self.recording_sh(), patch.object(release, "check_mac_package"):
            with self.assertRaisesRegex(release.ReleaseError, "sha256 파일과 다릅니다"):
                release.step_download(state, release.parser().parse_args(["download"]))
        self.assertNotIn("download", state["done"])

    def test_github_without_yes_only_shows_the_draft_then_publish(self):
        with self.recording_sh(outputs={"gh release view": release.ReleaseError("release not found")}):
            with self.assertRaisesRegex(release.ReleaseError, "--yes"):
                release.step_github(self.state, release.parser().parse_args(["github"]))
        self.assertEqual([c[:3] for c in self.calls], [["gh", "release", "view"]])
        self.assertNotIn("github", self.state["done"])
        with open(release.rendered_notes_path("0.4.48"), encoding="utf-8") as f:
            self.assertTrue(f.read().startswith("2026-11-02 · Mac build 1360 · Android 0.4.48"))

    def test_github_creates_a_draft_with_assets_then_publishes(self):
        with self.recording_sh(outputs={"gh release view": release.ReleaseError("release not found")}):
            release.step_github(self.state, release.parser().parse_args(["github", "--yes"]))
        create, publish = self.calls[1], self.calls[2]
        self.assertEqual(create[:5], ["gh", "release", "create", "v0.4.48", "--draft"])
        self.assertEqual(create[create.index("--target") + 1], "fix")
        self.assertEqual(create[create.index("--notes-file") + 1], release.rendered_notes_path("0.4.48"))
        self.assertEqual(sorted(os.path.basename(p) for p in create[create.index("--notes-file") + 2:]),
                         sorted(release.PACKAGES + ["MightyCode-0.4.48.apk"]))
        self.assertEqual(publish, ["gh", "release", "edit", "v0.4.48", "--draft=false", "--latest"])
        self.assertIn("github", self.state["done"])

    def test_github_completes_the_assets_of_an_existing_release(self):
        existing = json.dumps({"isDraft": False, "assets": [{"name": n} for n in release.PACKAGES[:3]]})
        with self.recording_sh(outputs={"gh release view": existing}):
            with self.assertRaisesRegex(release.ReleaseError, "--yes"):
                release.step_github(self.state, release.parser().parse_args(["github"]))
            release.step_github(self.state, release.parser().parse_args(["github", "--yes"]))
        uploads = [c for c in self.calls if c[:3] == ["gh", "release", "upload"]]
        self.assertEqual(len(uploads), 1)
        self.assertEqual(sorted(os.path.basename(p) for p in uploads[0][4:]),
                         sorted(release.PACKAGES[3:] + ["MightyCode-0.4.48.apk"]))
        self.assertFalse([c for c in self.calls if c[:3] in (["gh", "release", "create"], ["gh", "release", "edit"])])
        self.assertIn("github", self.state["done"])


class UploadPlanTests(unittest.TestCase):
    def test_dry_run_order_keys_types_and_cache(self):
        folder = os.path.join("release", "0.4.48")
        commands = [release.wrangler_command(*entry) for entry in release.upload_plan("0.4.48", folder, apk="app.apk")]
        self.assertEqual([c[4] for c in commands], [
            "mightycode/mightycode/0.4.48/MightyCode-macos.zip",
            "mightycode/mightycode/0.4.48/MightyCode-windows-x64.zip",
            "mightycode/mightycode/0.4.48/MightyCode-windows-arm64.zip",
            "mightycode/mightycode/0.4.48/MightyCode-windows-x64-setup.exe",
            "mightycode/mightycode/0.4.48/MightyCode-windows-arm64-setup.exe",
            "mightycode/mightycode/latest.json",
            "mightycode/mightycode/android/MightyCode-android.apk",
            "mightycode/mightycode/index.html",
            "mightycode/mightycode/",
        ])
        by_target = {c[4]: c for c in commands}
        for command in commands:
            self.assertEqual(command[:4], ["wrangler", "r2", "object", "put"])
            self.assertEqual(command[-1], "--remote")

        def option(target, flag):
            command = by_target["mightycode/mightycode/" + target]
            return command[command.index(flag) + 1] if flag in command else None
        self.assertEqual(option("0.4.48/MightyCode-macos.zip", "--content-type"), "application/zip")
        self.assertEqual(option("0.4.48/MightyCode-windows-x64-setup.exe", "--content-type"), "application/vnd.microsoft.portable-executable")
        self.assertIsNone(option("0.4.48/MightyCode-macos.zip", "--cache-control"))
        self.assertEqual(option("android/MightyCode-android.apk", "--content-type"), "application/vnd.android.package-archive")
        self.assertEqual(option("latest.json", "--content-type"), "application/json")
        self.assertEqual(option("latest.json", "--cache-control"), "no-cache")
        self.assertEqual(option("index.html", "--content-type"), "text/html; charset=utf-8")
        self.assertEqual(option("", "--file"), os.path.join(folder, "index.html"))
        self.assertEqual(option("", "--cache-control"), "no-cache")

    def test_without_apk_the_phone_key_is_left_alone(self):
        keys = [key for key, *_ in release.upload_plan("0.4.48", "f")]
        self.assertNotIn("mightycode/android/MightyCode-android.apk", keys)
        self.assertEqual(len(keys), 8)


class DmgTests(unittest.TestCase):
    """The notarized Mac dmg ships only when the run made it; without it a release is what it always was."""
    FIVE = {name: {"sha256": "0" * 64, "size": 1} for name in release.PACKAGES}
    WITH_DMG = dict(FIVE, **{"MightyCode-macos.dmg": {"sha256": "d" * 64, "size": 7}})

    def test_package_names_add_the_dmg_only_when_it_was_made(self):
        self.assertEqual(release.package_names(self.FIVE), release.PACKAGES)
        self.assertEqual(release.package_names(self.WITH_DMG), release.PACKAGES + ["MightyCode-macos.dmg"])
        self.assertTrue(release.has_packages(self.FIVE) and release.has_packages(self.WITH_DMG))
        self.assertFalse(release.has_packages({k: v for k, v in self.FIVE.items() if k != "MightyCode-macos.zip"}))
        self.assertFalse(release.has_packages(dict(self.FIVE, **{"other.bin": {}})))

    def test_the_dmg_goes_up_with_the_packages_before_the_manifest(self):
        plan = release.upload_plan("0.4.52", "f", names=release.package_names(self.WITH_DMG))
        keys = [key for key, *_ in plan]
        self.assertLess(keys.index("mightycode/0.4.52/MightyCode-macos.dmg"), keys.index("mightycode/latest.json"))
        self.assertEqual(dict((k, t) for k, _, t, _ in plan)["mightycode/0.4.52/MightyCode-macos.dmg"], "application/x-apple-diskimage")

    def test_notes_get_a_dmg_row_only_with_a_dmg(self):
        template = "| a | b | c |\n{{DMG_ROW}}{{ANDROID_ROW}}"
        old = {"previousApk": "0.4.50"}
        with_dmg = release.fill_notes(template, release.note_values({"version": "0.4.52", "data": dict(old, files=self.WITH_DMG)}))
        self.assertIn("| MightyCode-macos.dmg (Apple Silicon) | `" + "d" * 64 + "` | 7 |\n\nAndroid: 0.4.50", with_dmg)
        without = release.fill_notes(template, release.note_values({"version": "0.4.52", "data": dict(old, files=self.FIVE)}))
        self.assertNotIn("dmg", without)
        self.assertEqual(release.unfinished_notes(without), [])


class TauriVersionTests(unittest.TestCase):
    """step_version also bumps the Rust + Tauri app's Cargo.toml and Cargo.lock when they exist (W9 plan D12)."""
    CARGO = 'name = "mightycode"\r\n# The version\r\nversion = "0.4.59"\r\nedition.workspace = true\r\n[dependencies]\r\nserde = { version = "1" }\r\n'
    LOCK = '[[package]]\nname = "mighty-core"\nversion = "0.1.0"\n\n[[package]]\nname = "mightycode"\nversion = "0.4.59"\ndependencies = []\n'

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        for name, value in (("ROOT", self.temp.name), ("RELEASE_ROOT", os.path.join(self.temp.name, "release"))):
            patcher = patch.object(release, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        Path(self.temp.name, "VERSION").write_bytes(b"0.4.61\n")
        self.cargo = Path(self.temp.name, "native", "tauri", "src-tauri", "Cargo.toml")
        self.lock = Path(self.temp.name, "native", "tauri", "Cargo.lock")

    def git_add_of_step_version(self):
        calls = []

        def sh(args, **_):
            calls.append(args)
            return {"rev-parse": "main", "log": "(release) 0.4.61: before", "status": ""}.get(args[1], "")
        with patch.object(release, "sh", side_effect=sh):
            release.step_version(release.load_state("0.5.0"), argparse.Namespace(summary="the Rust app", co_author=None))
        return [c for c in calls if c[:2] == ["git", "add"]]

    def test_the_cargo_files_follow_version_with_their_line_endings(self):
        self.cargo.parent.mkdir(parents=True)
        self.cargo.write_bytes(self.CARGO.encode())
        self.lock.write_bytes(self.LOCK.encode())
        self.assertEqual(self.git_add_of_step_version(), [["git", "add", "VERSION", "native/tauri/src-tauri/Cargo.toml", "native/tauri/Cargo.lock"]])
        self.assertEqual(Path(self.temp.name, "VERSION").read_bytes(), b"0.5.0\n")
        self.assertEqual(self.cargo.read_bytes(), self.CARGO.replace('"0.4.59"', '"0.5.0"').encode())
        self.assertEqual(self.lock.read_bytes(), self.LOCK.replace('version = "0.4.59"', 'version = "0.5.0"').encode())

    def test_without_the_cargo_files_only_version_changes(self):
        self.assertEqual(self.git_add_of_step_version(), [["git", "add", "VERSION"]])

    def test_a_cargo_file_without_its_version_line_stops(self):
        self.cargo.parent.mkdir(parents=True)
        self.cargo.write_bytes(b'name = "mightycode"\n')
        with self.assertRaisesRegex(release.ReleaseError, "Cargo.toml"):
            release.write_tauri_version("0.5.0")


# The annotations GitHub left on 0.7.4's notarize-macos (run 47884331575, job 146865180018), which never got a runner.
NO_RUNNER_NOTES = [
    {"annotation_level": "failure", "message": "The job was not acquired by Runner of type hosted even after multiple attempts"},
    {"annotation_level": "notice", "message": "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times."},
]


def job(job_id, name, conclusion, steps=1):
    return {"databaseId": job_id, "name": name, "status": "completed", "conclusion": conclusion,
            "steps": [{"name": f"step {i}", "status": "completed", "conclusion": conclusion} for i in range(steps)]}


class RunnerNotAcquiredTests(unittest.TestCase):
    """MC-272: jobs no hosted runner took are told apart from real failures, rerun once, then reported as GitHub's."""

    def test_a_cancelled_job_without_steps_and_the_runner_annotation_is_no_runner(self):
        asked = []

        def notes(job_id):
            asked.append(job_id)
            return NO_RUNNER_NOTES if job_id == 3 else []
        jobs = [job(1, "changes", "success"), job(2, "macos-smoke", "success"), job(3, "notarize-macos", "cancelled", steps=0),
                job(4, "skipped one", "skipped", steps=0)]
        self.assertEqual(release.classify_jobs(jobs, notes), {"failed": [], "no_runner": ["notarize-macos"]})
        self.assertEqual(asked, [3])  # only the job that ran nothing is looked up

    def test_either_wording_in_any_case_counts(self):
        for message in ["THE JOB WAS NOT ACQUIRED BY RUNNER of type hosted", NO_RUNNER_NOTES[1]["message"]]:
            jobs = [job(3, "notarize-macos", "failure", steps=0)]
            self.assertEqual(release.classify_jobs(jobs, lambda _: [{"message": message}])["no_runner"], ["notarize-macos"])

    def test_a_job_that_ran_steps_or_has_other_annotations_is_a_real_failure(self):
        jobs = [job(5, "macos", "failure"), job(6, "windows", "cancelled", steps=0), job(7, "timed", "timed_out", steps=0)]
        notes = {5: NO_RUNNER_NOTES, 6: [{"message": "The operation was canceled."}], 7: NO_RUNNER_NOTES}
        self.assertEqual(release.classify_jobs(jobs, notes.get), {"failed": ["macos", "windows", "timed"], "no_runner": []})

    def test_a_job_a_newer_run_cancelled_is_not_a_runner_shortage(self):
        # Run 47862702727's macos-tests: cancelled for PR #78's newer run, with the capacity notice beside it.
        notes = [{"message": "Canceling since a higher priority waiting request for native-macos-pr-78 exists"}, NO_RUNNER_NOTES[1]]
        jobs = [job(8, "macos-tests", "cancelled", steps=0)]
        self.assertEqual(release.classify_jobs(jobs, lambda _: notes), {"failed": ["macos-tests"], "no_runner": []})

    def test_unreadable_annotations_count_as_a_real_failure(self):
        with patch.object(release, "sh", side_effect=release.ReleaseError("gh api failed")):
            self.assertEqual(release.job_annotations(3), [])

    def fake_ci(self, macos_attempts, windows="success"):
        """gh for step_ci: the macOS run's jobs per attempt (a list of job lists); a rerun starts the next attempt."""
        calls = {"rerun": [], "attempt": 1}

        def sh(args, **_):
            if args[:2] == ["git", "rev-parse"]:
                return args[2]
            if args[:2] == ["git", "fetch"]:
                return ""
            if args[:2] == ["git", "show"]:
                return "0.4.48"
            if args[:2] == ["git", "rev-list"]:
                return "1360"
            if args[:3] == ["gh", "run", "list"]:
                macos = "macos" in args[args.index("--workflow") + 1]
                jobs = macos_attempts[calls["attempt"] - 1]
                ok = all(j["conclusion"] in ("success", "skipped") for j in jobs)
                conclusion = ("success" if ok else "failure") if macos else windows
                return json.dumps([{"databaseId": 7 if macos else 8, "status": "completed", "headBranch": "main",
                                    "attempt": calls["attempt"] if macos else 1, "conclusion": conclusion, "url": "u", "createdAt": "t"}])
            if args[:3] == ["gh", "run", "view"]:
                if args[3] == "8":
                    return json.dumps({"jobs": [job(80, "build", windows, steps=3)]})
                return json.dumps({"jobs": [job(70, "changes", "success")] + macos_attempts[calls["attempt"] - 1]})
            if args[:2] == ["gh", "api"]:
                return json.dumps(NO_RUNNER_NOTES if args[2].endswith("/check-runs/71/annotations") else [])
            if args[:3] == ["gh", "run", "rerun"]:
                calls["rerun"].append(args[3:])
                calls["attempt"] += 1
                return ""
            raise AssertionError(args)
        return patch.object(release, "sh", side_effect=sh), calls

    def run_ci(self, fake):
        state = {"version": "0.4.48", "data": {"commit": "c0ffee"}, "done": {}}
        args = release.parser().parse_args(["ci", "--poll-sec", "0"])
        with patch.object(release, "sh_ok", return_value=True), patch.object(release, "save_state"), fake, \
                patch.object(release.time, "sleep"):
            release.step_ci(state, args)
        return state

    def test_no_runner_jobs_are_rerun_once_and_then_ci_passes(self):
        stalled = [job(71, "notarize-macos", "cancelled", steps=0)]
        fake, calls = self.fake_ci([stalled, [job(72, "notarize-macos", "success")]])
        state = self.run_ci(fake)
        self.assertEqual(calls["rerun"], [["7", "--failed"]])
        self.assertEqual(state["data"]["runs"], {"macos": 7, "windows": 8})
        self.assertIn("ci", state["done"])

    def test_the_old_attempt_still_listed_after_the_rerun_is_not_read_as_finished(self):
        stalled = [job(71, "notarize-macos", "cancelled", steps=0)]
        fake, calls = self.fake_ci([stalled, [job(72, "notarize-macos", "success")]])
        lag = {"left": 2}
        real_find = release.find_run

        def find_run(workflow, commit):
            run = real_find(workflow, commit)
            if calls["rerun"] and "macos" in workflow and lag["left"]:  # GitHub has not started attempt 2 yet
                lag["left"] -= 1
                return dict(run, attempt=1, conclusion="failure")
            return run
        with patch.object(release, "find_run", side_effect=find_run):
            state = self.run_ci(fake)
        self.assertEqual(calls["rerun"], [["7", "--failed"]])
        self.assertIn("ci", state["done"])

    def test_no_runner_again_after_the_rerun_stops_as_a_capacity_problem(self):
        stalled = [job(71, "notarize-macos", "cancelled", steps=0)]
        fake, calls = self.fake_ci([stalled, stalled])
        with self.assertRaisesRegex(release.ReleaseError, "(?s)GitHub 러너 부족.*notarize-macos.*코드 실패가 아닙니다.*나중에"):
            self.run_ci(fake)
        self.assertEqual(calls["rerun"], [["7", "--failed"]])

    def test_a_real_failure_stops_as_before_and_names_the_no_runner_jobs_apart(self):
        fake, calls = self.fake_ci([[job(71, "notarize-macos", "cancelled", steps=0)]], windows="failure")
        with self.assertRaisesRegex(release.ReleaseError, "(?s)CI 실패.*windows: failure.*러너가 받지 않아.*macos: notarize-macos"):
            self.run_ci(fake)
        self.assertEqual(calls["rerun"], [])


class ReleaseManifestWorkflowTests(unittest.TestCase):
    """release-manifest.yml accepts main push and workflow_dispatch runs, and installs cryptography with --no-deps."""

    WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "release-manifest.yml"

    def extract_run_check_script(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        marker = "Check where the packages come from"
        start = text.index(marker)
        py_start = text.index("python3 - <<'PY'\n", start) + len("python3 - <<'PY'\n")
        py_end = text.index("\n          PY", py_start)
        lines = text[py_start:py_end].splitlines()
        return "\n".join(line[10:] if line.startswith(" " * 10) else line for line in lines) + "\n"

    def run_check(self, macos_run, windows_run):
        import subprocess, sys
        script = self.extract_run_check_script()
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "run-macos.json").write_text(json.dumps(macos_run), encoding="utf-8")
            Path(tmp, "run-windows.json").write_text(json.dumps(windows_run), encoding="utf-8")
            env = dict(os.environ, RUNNER_TEMP=tmp, GITHUB_REPOSITORY=release.REPO)
            return subprocess.run([sys.executable, "-c", script], env=env, capture_output=True, text=True)

    def make_run(self, workflow_path, *, event="push", branch="main", sha="a" * 40, status="completed", conclusion="success"):
        return {
            "id": 123,
            "path": workflow_path,
            "event": event,
            "head_branch": branch,
            "head_repository": {"full_name": release.REPO},
            "status": status,
            "conclusion": conclusion,
            "head_sha": sha,
        }

    def test_accepts_push_and_workflow_dispatch_on_main(self):
        mac = self.make_run(".github/workflows/native-macos.yml", event="workflow_dispatch")
        win = self.make_run(".github/workflows/native-windows.yml", event="push")
        done = self.run_check(mac, win)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_rejects_pull_request_event_or_non_main_branch(self):
        mac = self.make_run(".github/workflows/native-macos.yml", event="pull_request")
        win = self.make_run(".github/workflows/native-windows.yml", event="push")
        done = self.run_check(mac, win)
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("event", done.stdout + done.stderr)

        mac_branch = self.make_run(".github/workflows/native-macos.yml", event="workflow_dispatch", branch="feat/x")
        done_branch = self.run_check(mac_branch, win)
        self.assertNotEqual(done_branch.returncode, 0)
        self.assertIn("head_branch", done_branch.stdout + done_branch.stderr)

    def test_pip_install_uses_no_deps_with_hashes(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("--require-hashes --only-binary=:all: --no-deps -r scripts/requirements-sign.txt", text)



class PhoneUpdateWorkflowTests(unittest.TestCase):
    """phone-update.yml: pinned actions, inputs only through env, and the key only in the sign job of the release environment."""

    WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "phone-update.yml"

    def test_actions_are_pinned_and_run_blocks_take_no_expressions(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        uses = re.findall(r"uses: (\S+)", text)
        self.assertTrue(uses)
        for action in uses:
            self.assertRegex(action, r"^actions/[a-z-]+@[0-9a-f]{40}$")
        lines = text.splitlines()
        for index, line in enumerate(lines):
            if re.match(r"\s*(- )?run: \|", line):
                indent = len(line) - len(line.lstrip(" -"))
                for body in lines[index + 1:]:
                    if body.strip() and len(body) - len(body.lstrip()) <= indent:
                        break
                    self.assertNotIn("${{", body)
            elif re.match(r"\s*(- )?run: ", line):
                self.assertNotIn("${{", line)

    def test_the_secret_is_only_in_the_sign_job(self):
        text = self.WORKFLOW.read_text(encoding="utf-8")
        build, sign = text.split("\n  sign:\n")
        self.assertNotIn("secrets.", build)
        self.assertNotIn("environment:", build)
        self.assertIn("environment: release", sign)
        self.assertEqual(text.count("secrets.MIGHTY_PHONE_UPDATE_SIGNING_KEY"), 1)
        self.assertNotIn("npm", sign)  # no dependency's install script runs next to the key
        self.assertIn("--require-hashes --only-binary=:all: --no-deps -r scripts/requirements-sign.txt", sign)
        self.assertIn("if: always()", sign)
        self.assertIn("name: MightyCode-phone-update", sign)


class PhoneTests(unittest.TestCase):
    """`phone`: CI builds and signs the bundle of a commit on main, release.py checks it with the app's certificate, puts it in
    R2 (assets first, update.json last) and reads it back from the Worker. gh, git, wrangler and the Worker are fakes; the
    signing key and certificate are throwaway ones made here."""
    LIVE = {"version": "0.7.4", "runtimeVersion": "a" * 40}
    HEAD = "1" * 40
    OLD = "2" * 40

    @staticmethod
    def make_key_and_cert(folder, name):
        """A throwaway RSA key (PKCS#8 PEM) and its self-signed certificate; their paths."""
        import datetime as dt
        from cryptography import x509
        from cryptography.hazmat.primitives import hashes
        from cryptography.hazmat.primitives.asymmetric import rsa
        from cryptography.x509.oid import NameOID
        key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, name)])
        now = dt.datetime.now(dt.timezone.utc)
        cert = (x509.CertificateBuilder().subject_name(subject).issuer_name(subject).public_key(key.public_key()).serial_number(1)
                .not_valid_before(now).not_valid_after(now + dt.timedelta(days=1)).sign(key, hashes.SHA256()))
        key_path, cert_path = os.path.join(folder, f"{name}.key"), os.path.join(folder, f"{name}.pem")
        with open(key_path, "wb") as f:
            f.write(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
        with open(cert_path, "wb") as f:
            f.write(cert.public_bytes(serialization.Encoding.PEM))
        return key_path, cert_path

    @classmethod
    def setUpClass(cls):
        cls.keys = tempfile.TemporaryDirectory()
        cls.key, cls.cert = cls.make_key_and_cert(cls.keys.name, "main")
        _, cls.other_cert = cls.make_key_and_cert(cls.keys.name, "other")
        cls.dist = os.path.join(cls.keys.name, "dist")
        os.makedirs(os.path.join(cls.dist, "assets"))
        with open(os.path.join(cls.dist, "index.hbc"), "wb") as f:
            f.write(b"bundle")
        with open(os.path.join(cls.dist, "assets", "x"), "wb") as f:
            f.write(b"png")
        with open(os.path.join(cls.dist, "metadata.json"), "w") as f:
            json.dump({"fileMetadata": {"android": {"bundle": "index.hbc", "assets": [{"path": "assets/x", "ext": "png"}]}}}, f)
        cls.config = os.path.join(cls.keys.name, "config.json")
        with open(cls.config, "w") as f:
            json.dump({"name": "Mighty Code", "android": {"googleServicesFile": "/tmp/g.json"}}, f)

    @classmethod
    def tearDownClass(cls):
        cls.keys.cleanup()

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        for name, value in (("RELEASE_ROOT", temp.name), ("PHONE_CERT", self.cert)):
            patcher = patch.object(release, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        sleep = patch.object(release.time, "sleep")
        sleep.start()
        self.addCleanup(sleep.stop)
        self.calls, self.dispatches, self.folder = [], [], None

    def run_phone(self, *flags, live=LIVE, local="a" * 40, dirty="", on_main=True, built_runtime="a" * 40,
                  built_commit=None, conclusion="success", worker=None):
        """worker(envelope): the Worker's (status, headers, body); default the uploaded envelope served as it should be."""
        tool = release.phone_update_module()

        def sh(args, **kwargs):
            args = list(args)
            self.calls.append(args)
            if args[:2] == ["git", "rev-parse"]:
                ref = args[-1].replace("^{commit}", "")
                return {"HEAD": self.HEAD, self.HEAD: self.HEAD, "older": self.OLD}[ref]
            if args[:2] == ["git", "status"]:
                return dirty
            if args[:2] == ["git", "fetch"]:
                return ""
            if args[:3] == ["gh", "workflow", "run"]:
                self.dispatches.append(dict(args[i + 1].split("=", 1) for i, x in enumerate(args) if x == "-f"))
                return ""
            if args[:3] == ["gh", "run", "list"]:
                self.assertEqual(args[args.index("--workflow") + 1], "phone-update.yml")
                token = self.dispatches[-1]["request"]
                return json.dumps([{"databaseId": 5, "displayTitle": f"Phone update x [{token}]", "status": "completed",
                                    "conclusion": conclusion, "url": "u", "headBranch": "main", "headSha": "m"}])
            if args[:3] == ["gh", "run", "download"]:
                self.assertEqual(args[args.index("-n") + 1], "MightyCode-phone-update")
                self.folder = args[args.index("-D") + 1]
                tool.build(self.dist, self.config, built_runtime, "0.7.5", built_commit or self.dispatches[-1]["commit"], self.key, self.cert,
                           self.folder)
                return ""
            if args[0] == "wrangler":
                return ""
            raise AssertionError(args)

        def fetch_response(url, headers):
            self.assertEqual(url, release.PHONE_MANIFEST_URL)
            self.assertEqual(headers["expo-runtime-version"], "a" * 40)
            self.assertEqual(headers["expo-protocol-version"], "1")
            self.assertEqual(headers["expo-platform"], "android")
            if self.folder is None:  # nothing uploaded in this run (withdraw)
                return (204, {}, b"") if worker is None else worker(None)
            with open(os.path.join(self.folder, "update.json"), encoding="ascii") as f:
                envelope = json.load(f)
            if worker:
                return worker(envelope)
            return 200, {"expo-signature": envelope["signature"]}, envelope["manifest"].encode("ascii")
        fetch = patch.object(release, "fetch_json", side_effect=live if isinstance(live, Exception) else (lambda url: live))
        with fetch, patch.object(release, "phone_fingerprint", return_value=local), patch.object(release, "sh", side_effect=sh), \
                patch.object(release, "sh_ok", return_value=on_main), patch.object(release, "fetch_response", side_effect=fetch_response):
            try:
                release.step_phone(release.parser().parse_args(["phone"] + list(flags)))
            except release.ReleaseError as raised:
                return str(raised)
        return None

    def puts(self):
        return [c[4] for c in self.calls if c[:4] == ["wrangler", "r2", "object", "put"]]

    def gh_runs(self):
        return [c for c in self.calls if c[:3] == ["gh", "workflow", "run"]]

    def test_no_published_fingerprint_means_a_new_apk_first(self):
        error = self.run_phone("--yes", live=release.FetchError("404"))
        self.assertIn("manifest --apk", error)
        self.assertEqual(self.gh_runs(), [])

    def test_a_published_value_that_is_not_a_fingerprint_stops(self):
        error = self.run_phone("--yes", live={"runtimeVersion": "../x"})
        self.assertIn("runtimeVersion", error)
        self.assertEqual(self.calls, [])

    def test_a_commit_not_on_origin_main_stops_before_ci(self):
        error = self.run_phone("--yes", on_main=False)
        self.assertIn("push", error)
        self.assertEqual(self.gh_runs(), [])

    def test_a_native_change_at_head_refuses_the_bundle(self):
        error = self.run_phone("--yes", local="b" * 40)
        self.assertIn("네이티브", error)
        self.assertEqual(self.gh_runs(), [])

    def test_uncommitted_phone_changes_refuse_the_bundle(self):
        error = self.run_phone("--yes", dirty=" M mobile/app.json")
        self.assertIn("커밋하지 않은", error)
        self.assertEqual(self.gh_runs(), [])

    def test_without_yes_ci_builds_and_it_shows_the_plan_but_uploads_nothing(self):
        error = self.run_phone()
        self.assertIn("--yes", error)
        [dispatch] = self.gh_runs()
        self.assertEqual(dispatch[3:6], ["phone-update.yml", "--ref", "main"])
        self.assertEqual(self.dispatches[0]["commit"], self.HEAD)
        self.assertRegex(self.dispatches[0]["request"], r"^phone-11111111-[0-9a-f]{8}$")
        self.assertTrue(self.folder.startswith(os.path.join(release.RELEASE_ROOT, "phone")))
        self.assertEqual(self.puts(), [])

    def test_with_yes_assets_go_up_before_update_json_and_the_worker_is_checked(self):
        self.assertIsNone(self.run_phone("--yes"))
        puts = [c for c in self.calls if c[:4] == ["wrangler", "r2", "object", "put"]]
        with open(os.path.join(self.folder, "update.json"), encoding="ascii") as f:
            update_id = json.loads(json.load(f)["manifest"])["id"]
        prefix = f"mightycode/mightycode/phone/android/{'a' * 40}/"
        self.assertEqual(len(puts), 3)
        self.assertEqual(puts[-1][4], prefix + "update.json")
        self.assertEqual(puts[-1][puts[-1].index("--cache-control") + 1], "no-cache")
        for put in puts[:-1]:
            self.assertTrue(put[4].startswith(prefix + update_id + "/"), put[4])
            self.assertEqual(put[put.index("--cache-control") + 1], "public, max-age=31536000, immutable")
            self.assertEqual(put[-1], "--remote")
        self.assertEqual(puts[0][puts[0].index("--content-type") + 1], "application/javascript")

    def test_an_older_commit_is_rebuilt_without_the_local_fingerprint_check(self):
        self.assertIsNone(self.run_phone("--commit", "older", "--yes", local="b" * 40))  # HEAD's fingerprint would stop it
        self.assertEqual(self.dispatches[0]["commit"], self.OLD)
        self.assertFalse([c for c in self.calls if c[:2] == ["git", "status"]])

    def test_a_failed_run_stops_without_downloading(self):
        error = self.run_phone("--yes", conclusion="failure")
        self.assertIn("failure", error)
        self.assertIsNone(self.folder)
        self.assertEqual(self.puts(), [])

    def test_a_build_for_another_runtime_is_refused(self):
        error = self.run_phone("--yes", built_runtime="b" * 40)
        self.assertIn("믿을 수 없습니다", error)
        self.assertEqual(self.puts(), [])

    def test_a_build_of_another_commit_is_refused(self):
        self.assertIn(self.OLD, self.run_phone("--yes", built_commit=self.OLD))
        self.assertEqual(self.puts(), [])

    def test_a_build_signed_with_another_key_is_refused(self):
        with patch.object(release, "PHONE_CERT", self.other_cert):
            error = self.run_phone("--yes")
        self.assertIn("does not verify", error)
        self.assertEqual(self.puts(), [])

    def test_a_worker_that_answers_something_else_fails(self):
        cases = [lambda e: (204, {}, b""),
                 lambda e: (200, {"expo-signature": e["signature"]}, b"{}"),
                 lambda e: (200, {"expo-signature": 'sig="AAAA", keyid="main"'}, e["manifest"].encode("ascii"))]
        for worker in cases:
            self.calls, self.dispatches, self.folder = [], [], None
            error = self.run_phone("--yes", worker=worker)
            self.assertIsNotNone(error)
            self.assertIn(release.PHONE_MANIFEST_URL, error)
            self.assertTrue(self.puts())  # it fails after the upload, saying so

    def test_withdraw_without_yes_only_shows_the_delete(self):
        error = self.run_phone("--withdraw")
        self.assertIn("--yes", error)
        self.assertFalse([c for c in self.calls if c[0] == "wrangler"])
        self.assertEqual(self.gh_runs(), [])

    def test_withdraw_with_yes_deletes_the_runtimes_update_json(self):
        self.assertIsNone(self.run_phone("--withdraw", "--yes"))
        self.assertEqual(self.calls, [["wrangler", "r2", "object", "delete",
                                       f"mightycode/mightycode/phone/android/{'a' * 40}/update.json", "--remote"]])
        error = self.run_phone("--withdraw", "--yes", worker=lambda e: (200, {}, b"{}"))
        self.assertIn("204", error)

    def test_the_apk_must_hold_the_runtime(self):
        import zipfile
        with tempfile.TemporaryDirectory() as temp:
            path = os.path.join(temp, "app.apk")
            with zipfile.ZipFile(path, "w") as apk:
                apk.writestr("assets/fingerprint", "c" * 40)
                apk.writestr("classes.dex", ("d" * 40).encode())
            self.assertTrue(release.apk_has_runtime(path, "c" * 40))
            self.assertFalse(release.apk_has_runtime(path, "d" * 40))
            old = os.path.join(temp, "old.apk")
            with zipfile.ZipFile(old, "w") as apk:
                apk.writestr("classes.dex", b"")
            with self.assertRaises(release.ReleaseError):  # built before expo-updates
                release.apk_has_runtime(old, "c" * 40)
            with open(os.path.join(temp, "bad.apk"), "w") as f:
                f.write("no zip")
            with self.assertRaises(release.ReleaseError):
                release.apk_has_runtime(os.path.join(temp, "bad.apk"), "c" * 40)

    def test_the_fingerprint_goes_up_right_after_its_apk(self):
        keys = [key for key, *_ in release.upload_plan("0.7.4", "f", apk="app.apk", fingerprint="f/fingerprint.json")]
        at = keys.index("mightycode/android/MightyCode-android.apk")
        self.assertEqual(keys[at + 1], "mightycode/android/fingerprint.json")
        self.assertNotIn("mightycode/android/fingerprint.json",
                         [key for key, *_ in release.upload_plan("0.7.4", "f", fingerprint="f/fingerprint.json")])


def check(name, bucket, run=1, workflow="Native clients — Windows", event="pull_request"):
    return {"name": name, "bucket": bucket, "workflow": workflow, "event": event,
            "link": f"https://github.com/{release.REPO}/actions/runs/{run}/job/{run}0"}


class PrChecksVerdictTests(unittest.TestCase):
    """MC-281: pr-watch's decision over `gh pr checks --json` (the first failure ends the watch)."""

    def test_one_failure_fails_at_once_while_others_still_run(self):
        verdict = release.pr_checks_verdict([check("Windows x64", "fail", run=9), check("macos", "pending"), check("changes", "pass")])
        self.assertTrue(verdict.startswith("fail: "))
        self.assertIn("Native clients — Windows / Windows x64", verdict)
        self.assertIn("/actions/runs/9/job/90", verdict)
        self.assertNotIn("macos", verdict)

    def test_running_or_no_checks_yet_is_pending(self):
        self.assertEqual(release.pr_checks_verdict([]), "pending")
        self.assertEqual(release.pr_checks_verdict([check("macos", "pending"), check("changes", "pass")]), "pending")
        self.assertEqual(release.pr_checks_verdict([check("macos", "queued-by-a-later-gh"), check("changes", "pass")]), "pending")

    def test_passed_and_skipped_checks_pass(self):
        self.assertEqual(release.pr_checks_verdict([check("macos", "pass"), check("notarize-macos", "skipping")]), "pass")

    def test_a_cancel_waits_while_checks_run_and_fails_once_nothing_is_left(self):
        self.assertEqual(release.pr_checks_verdict([check("macos", "cancel"), check("windows", "pending")]), "pending")
        verdict = release.pr_checks_verdict([check("macos", "cancel", run=5), check("windows", "pass")])
        self.assertTrue(verdict.startswith("fail: 취소됨 "))
        self.assertIn("/runs/5/", verdict)

    def test_a_commit_status_without_a_workflow_is_named_alone(self):
        self.assertEqual(release.check_label({"name": ".github/dependabot.yml", "workflow": ""}), ".github/dependabot.yml")


class PrWatchTests(unittest.TestCase):
    """MC-281: `release.py pr-watch` polls the PR's checks and stops at the first failure."""

    def watch(self, answers, argv=("pr-watch", "83"), branch="release/0.7.6", prs=None):
        """Run pr-watch with gh answering `gh pr checks` from `answers` (check lists, or an exception to raise) in turn."""
        calls = {"checks": 0, "lists": []}
        said = []
        temp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, temp, True)

        def sh(args, **_):
            if args[:3] == ["gh", "pr", "checks"]:
                answer = answers[min(calls["checks"], len(answers) - 1)]
                calls["checks"] += 1
                if isinstance(answer, Exception):
                    raise answer
                return json.dumps(answer)
            if args[:3] == ["gh", "pr", "list"]:
                head = args[args.index("--head") + 1]
                calls["lists"].append(head)
                number = (prs or {}).get(head)
                return json.dumps([{"number": number, "headRefOid": "f00d"}] if number else [])
            if args[:2] == ["git", "rev-parse"]:
                return branch
            raise AssertionError(args)
        with patch.object(release, "sh", side_effect=sh), patch.object(release.time, "sleep"), \
                patch.object(release, "say", side_effect=said.append), patch.object(release, "RELEASE_ROOT", temp):
            code = release.main(list(argv) + ["--interval", "0"])
        return code, calls, "\n".join(said)

    def test_stops_at_the_first_failure_with_its_name_and_link(self):
        running = [check("Windows x64", "pending"), check("macos", "pending")]
        failed = [check("Windows x64", "fail", run=48), check("macos", "pending")]
        code, calls, said = self.watch([running, running, failed, AssertionError("watched on after the failure")])
        self.assertEqual(code, 1)
        self.assertEqual(calls["checks"], 3)
        self.assertIn("Native clients — Windows / Windows x64", said)
        self.assertIn("/actions/runs/48/job/480", said)
        self.assertIn("gh run view 48 --log-failed", said)

    def test_all_passed_exits_zero(self):
        code, calls, said = self.watch([[check("macos", "pending")], [check("macos", "pass"), check("notarize-macos", "skipping")]])
        self.assertEqual((code, calls["checks"]), (0, 2))
        self.assertIn("pass: Native clients — Windows / macos", said)
        self.assertIn("모두 통과", said)

    def test_a_finished_check_is_said_once(self):
        done = [check("changes", "pass"), check("macos", "pending")]
        code, _, said = self.watch([done, done, done, [check("changes", "pass"), check("macos", "pass")]])
        self.assertEqual(code, 0)
        self.assertEqual(said.count("pass: Native clients — Windows / changes"), 1)

    def test_a_cancel_is_a_warning_until_nothing_else_runs(self):
        code, _, said = self.watch([[check("macos", "cancel", run=7), check("windows", "pending")],
                                    [check("macos", "cancel", run=7), check("windows", "pass")]])
        self.assertEqual(code, 1)
        self.assertIn("※ 취소됨", said)
        self.assertIn("취소된 채 끝났습니다", said)
        self.assertIn("gh run rerun 7 --failed", said)

    def test_gh_errors_are_retried_and_no_checks_yet_is_pending(self):
        flaky = release.ReleaseError("실패: gh pr checks\nHTTP 502")
        none_yet = release.ReleaseError("실패: gh pr checks\nno checks reported on the 'release/0.7.6' branch")
        code, calls, said = self.watch([flaky, none_yet, flaky, [check("macos", "pass")]])
        self.assertEqual((code, calls["checks"]), (0, 4))
        self.assertEqual(said.count("gh pr checks 실패"), 2)

    def test_gh_failing_again_and_again_stops(self):
        code, calls, said = self.watch([release.ReleaseError("실패: gh pr checks\nHTTP 502")])
        self.assertEqual((code, calls["checks"]), (1, release.PR_WATCH_RETRIES))
        self.assertIn("잇달아 실패", said)

    def test_without_a_number_it_watches_the_release_branch_or_the_current_branch_pr(self):
        code, calls, said = self.watch([[check("macos", "pass")]], argv=("pr-watch", "--version", "0.7.6"), branch="feature/x",
                                       prs={"feature/x": 90})
        self.assertEqual(code, 0)
        self.assertEqual(calls["lists"], ["release/0.7.6", "feature/x"])
        self.assertIn("PR #90", said)
        code, calls, said = self.watch([[check("macos", "pass")]], argv=("pr-watch",), branch="main")
        self.assertEqual((code, calls["checks"]), (1, 0))
        self.assertIn("열린 PR을 찾지 못했습니다", said)

    def test_it_is_listed_as_a_command_and_only_it_takes_a_pr_number(self):
        self.assertIn("pr-watch", release.parser().format_help())
        with patch("sys.stderr"), self.assertRaises(SystemExit):
            release.main(["check", "83"])


class UnpushedReleasePrTests(unittest.TestCase):
    """MC-281: `check` accepts main ahead of origin/main only when it is the passing release PR's tip, unpushed."""

    HEAD = "c0ffee"

    def fake(self, tip=HEAD, pr=None, checks=None, fetch_ok=True, ancestor=True, ahead="3"):
        pr = {"number": 84, "headRefOid": self.HEAD} if pr is None else pr
        checks = [check("macos", "pass"), check("notarize-macos", "skipping")] if checks is None else checks

        def sh(args, **_):
            if args == ["git", "rev-parse", "--abbrev-ref", "HEAD"]:
                return "main"
            if args == ["git", "status", "--porcelain"]:
                return ""
            if args[:2] == ["git", "fetch"]:
                if not fetch_ok and "release/" in args[3]:
                    raise release.ReleaseError("실패: git fetch\nfatal: couldn't find remote ref")
                return ""
            if args == ["git", "rev-parse", "HEAD"]:
                return self.HEAD
            if args == ["git", "rev-parse", "origin/release/0.7.6"]:
                return tip
            if args[:3] == ["git", "rev-list", "--count"]:
                return {"HEAD..origin/main": "0", "origin/main..HEAD": ahead}[args[3]]
            if args[:3] == ["gh", "pr", "list"]:
                self.assertEqual(args[args.index("--head") + 1], "release/0.7.6")
                return json.dumps([pr] if pr else [])
            if args[:3] == ["gh", "pr", "checks"]:
                return json.dumps(checks)
            raise AssertionError(args)

        def sh_ok(args):
            if args[:3] == ["git", "merge-base", "--is-ancestor"]:
                return ancestor
            return True
        return patch.object(release, "sh", side_effect=sh), patch.object(release, "sh_ok", side_effect=sh_ok)

    def judge(self, **kwargs):
        fake_sh, fake_ok = self.fake(**kwargs)
        with fake_sh, fake_ok:
            return release.unpushed_release_pr("0.7.6", "3")

    def test_the_passing_release_pr_tip_is_accepted(self):
        ok, text, _ = self.judge()
        self.assertTrue(ok, text)
        self.assertIn("PR #84", text)
        self.assertIn("검사 1개 통과·1개 건너뜀", text)

    def test_anything_short_of_the_passing_pr_tip_is_refused(self):
        cases = [({"fetch_ok": False}, "release/0.7.6가 없음"), ({"tip": "beef"}, "origin/release/0.7.6와 다름"),
                 ({"ancestor": False}, "빨리 감기"), ({"pr": {}}, "열린 PR 없음"),
                 ({"pr": {"number": 84, "headRefOid": "beef"}}, "PR #84의 끝"),
                 ({"checks": [check("macos", "pending")]}, "pending"), ({"checks": [check("macos", "fail")]}, "fail"),
                 ({"checks": [check("macos", "cancel")]}, "취소됨"), ({"checks": []}, "pending")]
        for kwargs, words in cases:
            with self.subTest(kwargs):
                ok, text, hint = self.judge(**kwargs)
                self.assertFalse(ok)
                self.assertIn(words, text)
                self.assertIn("릴리스 PR(release/0.7.6)", hint)

    def run_check(self, **kwargs):
        temp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, temp, True)
        fake_sh, fake_ok = self.fake(**kwargs)
        rows = []
        with fake_sh, fake_ok, patch.object(release, "RELEASE_ROOT", temp), \
                patch.object(release, "fetch_json", return_value={"version": "0.7.5"}), \
                patch.object(release, "read_version_file", return_value="0.7.5"), \
                patch.object(release.shutil, "which", return_value="/usr/bin/wrangler"), \
                patch.object(release, "say", side_effect=rows.append):
            state = release.load_state("0.7.6")
            try:
                release.step_check(state, release.parser().parse_args(["check", "--version", "0.7.6"]))
            except release.ReleaseError:
                pass
        return state, "\n".join(rows)

    def test_check_passes_with_the_unpushed_merge_and_still_fails_without_a_passing_pr(self):
        state, said = self.run_check()
        self.assertIn("check", state["done"], said)
        self.assertIn("[v] push 안 된 로컬 커밋 3개 = 통과한 릴리스 PR #84", said)
        state, said = self.run_check(checks=[check("macos", "pending")])
        self.assertNotIn("check", state["done"])
        self.assertIn("[ ] push 안 된 로컬 커밋 3개", said)

    def test_check_with_nothing_ahead_asks_for_no_pr(self):
        state, said = self.run_check(ahead="0", pr={}, checks=[check("macos", "fail")])
        self.assertIn("check", state["done"], said)
        self.assertIn("[v] push 안 된 로컬 커밋 없음", said)


class CheckAndVersionTests(unittest.TestCase):
    """check marks itself done only with every guard met, and version commits only on a clean main."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        for name, value in (("ROOT", self.temp.name), ("RELEASE_ROOT", os.path.join(self.temp.name, "release"))):
            patcher = patch.object(release, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        Path(self.temp.name, "VERSION").write_bytes(b"0.4.61\n")
        self.calls = []

    def git(self, branch="main", status="", behind="0"):
        def sh(args, **_):
            self.calls.append(list(args))
            return {"rev-parse": branch, "status": status, "log": "work"}.get(args[1], behind if args[-1] == "HEAD..origin/main" else "0")
        return patch.object(release, "sh", side_effect=sh)

    def check(self, live="0.4.61", signed_in=True, **git):
        """The unmet items of `check` for 0.5.0."""
        said, state = [], release.load_state("0.5.0")
        state["done"].pop("check", None)
        with self.git(**git), patch.object(release, "sh_ok", return_value=signed_in), patch.object(release.shutil, "which", return_value="/w"), \
                patch.object(release, "fetch_json", return_value={"version": live}), patch.object(release, "say", side_effect=said.append):
            try:
                release.step_check(state, release.parser().parse_args(["check"]))
            except release.ReleaseError:
                pass
        unmet = [line for line in said if line.startswith("  [ ]")]
        self.assertEqual("check" in state["done"], not unmet)
        return "\n".join(unmet)

    def test_check_passes_only_a_clean_up_to_date_main_with_a_newer_version(self):
        self.assertEqual(self.check(), "")
        self.assertIn("main 브랜치", self.check(branch="feature"))
        self.assertIn("작업 트리", self.check(status=" M VERSION"))
        self.assertIn("뒤처지지", self.check(behind="2"))
        self.assertIn("gh 로그인", self.check(signed_in=False))
        self.assertIn("공개 latest.json 0.5.0", self.check(live="0.5.0"))
        self.assertIn("공개 latest.json 0.5.1", self.check(live="0.5.1"))

    def test_version_commits_nothing_off_main_or_with_other_changes(self):
        for git in ({"branch": "feature"}, {"status": " M mobile/app.json"}):
            with self.subTest(git), self.git(**git):
                with self.assertRaises(release.ReleaseError):
                    release.step_version(release.load_state("0.5.0"), argparse.Namespace(summary="s", co_author=None))
        self.assertFalse([c for c in self.calls if c[1] in ("add", "commit")])
        self.assertEqual(Path(self.temp.name, "VERSION").read_bytes(), b"0.4.61\n")


class PushTests(unittest.TestCase):
    """MC-281: push sends the unpushed release PR commits and the release commit in one `git push origin main`."""

    def test_one_push_carries_the_merge_and_the_release_commit(self):
        temp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, temp, True)
        pushes, said = [], []

        def sh(args, **_):
            if args[:2] == ["git", "push"]:
                pushes.append(args)
            return "4" if args[:3] == ["git", "rev-list", "--count"] else ""
        state = {"version": "0.7.6", "data": {"commit": "c0ffee"}, "done": {}}
        with patch.object(release, "sh", side_effect=sh), patch.object(release, "sh_ok", return_value=False), \
                patch.object(release, "RELEASE_ROOT", temp), patch.object(release, "say", side_effect=said.append):
            release.step_push(state, release.parser().parse_args(["push", "--yes"]))
        self.assertEqual(pushes, [["git", "push", "origin", "main"]])
        self.assertIn("커밋 4개: 병합한 릴리스 PR 커밋과 릴리스 커밋", "\n".join(said))
        self.assertIn("push", state["done"])


class PreflightTests(unittest.TestCase):
    """preflight: every local check in one go before the release PR, each one run even after another fails (MC-319)."""

    def setUp(self):
        self.root = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.root, True)
        os.makedirs(os.path.join(self.root, "scripts"))
        Path(self.root, "scripts", "locale-touched-baseline").write_text("db8d661f\n", encoding="utf-8")
        for folder in ("native/windows/web", "mods/mighty-bridge/tests", "mobile", "relay", "relay/cloudflare", "phone-updates", "web",
                       "auth"):
            os.makedirs(os.path.join(self.root, folder, "node_modules"))
            Path(self.root, folder, "package.json").write_text("{}", encoding="utf-8")
            Path(self.root, folder, "package-lock.json").write_text("{}", encoding="utf-8")
            Path(self.root, folder, "node_modules", ".package-lock.json").write_text("{}", encoding="utf-8")
            os.utime(os.path.join(self.root, folder, "package-lock.json"), (1000, 1000))
        self.ran, self.said = [], []
        self.failing = set()

    def run_preflight(self, argv=("preflight",), changed=(), platform="linux", pwsh=True, guards=None, fetch=None):
        def run(args, cwd, env, log):
            self.ran.append((list(args), os.path.relpath(cwd, self.root), dict(env or {})))
            with open(log, "a", encoding="utf-8") as out:
                out.write("some output\n")
            return 1 if any(word in arg for arg in args for word in self.failing) else 0

        def sh(args, check=True, cwd=None, **_):
            if args[:2] == ["bash", "scripts/fetch-ghosttykit.sh"]:
                if fetch is None:
                    raise release.ReleaseError("curl failed")
                return fetch
            if args[:2] == ["git", "status"]:
                return ""
            raise AssertionError(args)
        guards = guards if guards is not None else [("guard one", "'ok'\n"), ("guard two", "'ok'\n")]
        which = lambda name: None if name == "pwsh" and not pwsh else f"/bin/{name}"
        with patch.object(release, "ROOT", self.root), patch.object(release, "RELEASE_ROOT", os.path.join(self.root, "release")), \
                patch.object(release, "preflight_run", side_effect=run), patch.object(release, "sh", side_effect=sh), \
                patch.object(release, "preflight_changed", return_value=None if changed is None else list(changed)), \
                patch.object(release, "workflow_job_scripts", side_effect=guards if callable(guards) else lambda *_: guards), \
                patch.object(release, "frozen_styles_unchanged", return_value=None), \
                patch.object(release.shutil, "which", side_effect=which), patch.object(release.sys, "platform", platform), \
                patch.dict(os.environ, {}, clear=False), patch.object(release, "say", side_effect=self.said.append):
            os.environ.pop("MIGHTY_MAC_NATIVE", None)
            return release.main(list(argv))

    def commands(self):
        return [" ".join(args) for args, _, _ in self.ran]

    def test_all_checks_pass_and_it_needs_no_release_in_progress(self):
        self.assertEqual(self.run_preflight(), 0)
        commands = self.commands()
        for expected in ["bash scripts/check-style-freeze.sh", "node scripts/check-locales.js --check --touched-since db8d661f",
                         "node scripts/check-design-tokens.js --check", "node scripts/help/build.mjs --check",
                         "bash scripts/tests/test-ci-changes.sh", "npm run typecheck", "npm test", "npm run check",
                         "cargo fmt --all --check", "cargo clippy --workspace --all-targets -- -D warnings"]:
            self.assertIn(expected, commands)
        test = next(c for c in commands if c.startswith("cargo nextest"))
        self.assertEqual(test, "cargo nextest run --workspace --no-fail-fast")  # the three CI skips run here (MC-539)
        self.assertIn("cargo test --workspace --doc", commands)  # MC-317: nextest runs no doctests
        self.assertIn("unittest scripts/tests/test_release.py scripts/test_delegation_record.py", " ".join(commands))
        self.assertFalse(any(c.startswith("npm ci") for c in commands))  # node_modules are there
        self.assertIn("모든 검사가 통과했습니다", "\n".join(self.said))
        self.assertFalse(os.path.exists(os.path.join(self.root, "release", "state.json")))

    def test_a_rust_test_missing_its_tool_fails_in_a_macs_preflight_only(self):
        for platform, expected in (("darwin", "1"), ("linux", None)):  # MC-544: the release Mac has every tool
            self.ran = []
            self.assertEqual(self.run_preflight(platform=platform), 0)
            env = next(env for args, _, env in self.ran if args[:2] == ["cargo", "nextest"])
            self.assertEqual(env.get("MIGHTY_TEST_REQUIRE_TOOLS"), expected, platform)

    def test_a_failure_does_not_stop_the_others_and_fails_with_a_summary(self):
        self.failing = {"fmt", "check-style-freeze.sh"}
        self.assertEqual(self.run_preflight(), 1)
        commands = self.commands()
        self.assertTrue(any(c.startswith("cargo clippy") for c in commands))
        self.assertTrue(any(c.startswith("cargo nextest") for c in commands))
        said = "\n".join(self.said)
        self.assertIn("스타일 엔진 고정 — 실패", said)
        self.assertIn("Rust 형식 (cargo fmt) — 실패", said)
        self.assertIn("    some output", said)  # the log's tail
        self.assertIn("실패 2", said)
        stop = self.said[-1]
        self.assertTrue(stop.startswith("멈춤: PR을 열기 전에 고칠 검사가 있습니다"))
        self.assertIn("스타일 엔진 고정  [CI: style-freeze.yml]", stop)
        self.assertIn("Rust 형식 (cargo fmt)  [CI: native-tauri.yml tauri", stop)
        self.assertNotIn("Rust clippy", stop)

    def test_skip_tests_leaves_out_cargo_test_only(self):
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests")), 0)
        commands = self.commands()
        self.assertFalse(any(c.startswith(("cargo test", "cargo nextest")) for c in commands))
        self.assertTrue(any(c.startswith("cargo clippy") for c in commands))
        said = "\n".join(self.said)
        self.assertIn("Rust 테스트 — 건너뜀 (--skip-tests)", said)
        self.assertIn("(Rust 테스트는 건너뛰었습니다)", said)

    def test_the_phone_and_relay_checks_run_only_when_their_folders_changed(self):
        self.run_preflight(("preflight", "--skip-tests"), changed=["docs/release.md", "native/tauri/src-tauri/src/lib.rs"])
        folders = {cwd for _, cwd, _ in self.ran}
        for folder in ("mobile", "relay", "relay/cloudflare", "phone-updates"):
            self.assertNotIn(folder, folders)
        self.assertIn("폰 앱 타입 검사·테스트 — 건너뜀 (mobile/", "\n".join(self.said))

        self.ran.clear()
        self.run_preflight(("preflight", "--skip-tests"), changed=["native/contracts/fixtures/push.json", "relay/src/protocol.ts"])
        folders = {cwd for _, cwd, _ in self.ran}
        self.assertTrue({"mobile", "relay", "relay/cloudflare"} <= folders)
        self.assertNotIn("phone-updates", folders)

        self.ran.clear()
        self.run_preflight(("preflight", "--skip-tests"), changed=None)  # no origin/main: everything
        self.assertTrue({"mobile", "relay", "relay/cloudflare", "phone-updates"} <= {cwd for _, cwd, _ in self.ran})

    def test_the_web_and_account_server_checks_run_only_when_they_or_their_inputs_changed(self):
        """MC-498: web/ builds from the desktop locales, labels and icons, the web contract fixture and the phone's relay crypto."""
        self.run_preflight(("preflight", "--skip-tests"), changed=["docs/release.md", "native/tauri/src-tauri/src/lib.rs"])
        folders = {cwd for _, cwd, _ in self.ran}
        self.assertFalse({"web", "auth"} & folders)
        self.assertFalse(any("web/qa/bundle.mjs" in c or "auth/deploy/oracle/tests" in c for c in self.commands()))
        said = "\n".join(self.said)
        self.assertIn("웹 클라이언트 — 건너뜀 (web/", said)
        self.assertIn("계정 서버 — 건너뜀 (auth/", said)

        for changed in (["locales/ko.json"], ["native/windows/web/src/i18n/browser.ts"], ["native/windows/web/src/icons/Icon.tsx"],
                        ["native/contracts/fixtures/web-0.9.json"], ["mobile/src/api/relay/crypto.ts"], ["web/src/App.tsx"],
                        # The flow view builds the desktop page's own components (MC-503).
                        ["native/windows/web/src/store/store.ts"], ["native/contracts/fixtures/web-flow.json"]):
            self.ran.clear()
            self.run_preflight(("preflight", "--skip-tests"), changed=changed)
            web = [" ".join(args) for args, cwd, _ in self.ran if cwd == "web"]
            self.assertEqual(web, ["node node_modules/typescript/bin/tsc --noEmit", "node node_modules/vite/bin/vite.js build",
                                   "node node_modules/vitest/vitest.mjs run"], changed)
            self.assertIn("node web/qa/bundle.mjs", self.commands(), changed)
            self.assertNotIn("auth", {cwd for _, cwd, _ in self.ran}, changed)

        for changed in (["auth/src/server.rs"], ["scripts/deploy-web.sh"]):
            self.ran.clear()
            self.run_preflight(("preflight", "--skip-tests"), changed=changed)
            auth = [" ".join(args) for args, cwd, _ in self.ran if cwd == "auth"]
            self.assertEqual(auth, [
                "cargo fmt --all --check", "cargo clippy --locked --all-targets -- -D warnings",
                "cargo build --locked --bins", "cargo test --locked",
                "node node_modules/typescript/bin/tsc --noEmit", "node --test test/*.test.ts",
            ])
            self.assertIn("node auth/deploy/oracle/runtime-check.mjs", self.commands())
            self.assertTrue(any("-B -m unittest discover -s auth/deploy/oracle/tests" in c for c in self.commands()))
            self.assertNotIn("web", {cwd for _, cwd, _ in self.ran})

        self.ran.clear()
        self.run_preflight(("preflight", "--skip-tests"), changed=["scripts/install-web.mjs"])
        self.assertTrue({"web", "auth"} <= {cwd for _, cwd, _ in self.ran})

    def test_the_connection_checks_run_for_the_web_the_account_server_or_a_rust_crate(self):
        """MC-532: they run before a release, not in CI, and build what they run."""
        steps = ["node web/node_modules/vite/bin/vite.js build web",
                 "cargo build --locked --bins --manifest-path auth/Cargo.toml",
                 "node web/qa/loopback.mjs", "node web/qa/journey.mjs",
                 "node web/node_modules/playwright/cli.js install webkit chromium", "node web/qa/browser.mjs"]
        chrome = patch.dict(os.environ, {"MIGHTY_CHROME_FOR_TESTING": ""})
        chrome.start()
        self.addCleanup(chrome.stop)
        for changed in (["web/src/App.tsx"], ["auth/src/server.rs"], ["native/tauri/crates/mighty-remote/src/lib.rs"], None):
            self.ran.clear()
            self.run_preflight(("preflight", "--skip-tests"), changed=changed)
            self.assertEqual([c for c in self.commands() if c in steps], steps, changed)
            # The page the browser cases open knows its own build.
            self.assertIn({"MIGHTY_WEB_BUILD": "preflight"}, [env for args, _, env in self.ran if " ".join(args) == steps[0]])
        self.ran.clear()
        self.run_preflight(("preflight", "--skip-tests"), changed=["docs/release.md", "mobile/app.json"])
        self.assertFalse(set(steps) & set(self.commands()))
        self.assertIn("웹·컴퓨터 연결 (e2e) — 건너뜀", "\n".join(self.said))

        # With a Chrome for Testing on this computer, only WebKit is fetched.
        with patch.dict(os.environ, {"MIGHTY_CHROME_FOR_TESTING": sys.executable}):
            self.run_preflight(("preflight", "--skip-tests"), changed=["web/src/App.tsx"])
        self.assertIn("node web/node_modules/playwright/cli.js install webkit", self.commands())

        # A Rust-only change skips the web and account server checks, so this one installs their packages.
        for folder in ("web", "auth"):
            shutil.rmtree(os.path.join(self.root, folder, "node_modules"))
        self.ran.clear()
        self.failing = {"journey.mjs"}
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), changed=["native/tauri/crates/mighty-remote/src/lib.rs"]), 1)
        commands = self.commands()
        for project in ("web", "auth"):
            self.assertLess(commands.index(f"node scripts/install-web.mjs {project}"), commands.index(steps[0]))
        self.assertIn("웹·컴퓨터 연결 (e2e)  [CI: 없음", self.said[-1])

    def test_web_and_auth_install_with_the_lockfile_tool_and_map_to_the_web_workflow(self):
        shutil.rmtree(os.path.join(self.root, "web", "node_modules"))
        # A merge brought a newer lockfile. Explicit times: "now" for both can land on one clock tick and look up to date.
        os.utime(os.path.join(self.root, "auth", "node_modules", ".package-lock.json"), (1000, 1000))
        os.utime(os.path.join(self.root, "auth", "package-lock.json"), (2000, 2000))
        self.failing = {"vite.js"}
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), changed=["web/src/App.tsx", "auth/src/server.rs"]), 1)
        installs = [(" ".join(args), cwd) for args, cwd, _ in self.ran if "scripts/install-web.mjs" in args]
        self.assertEqual(installs, [("node scripts/install-web.mjs web", "."), ("node scripts/install-web.mjs auth", ".")])
        self.assertFalse(any(args[:2] == ["npm", "ci"] and cwd in ("web", "auth") for args, cwd, _ in self.ran))
        stop = self.said[-1]
        self.assertIn("웹 클라이언트  [CI: web.yml web]", stop)
        self.assertNotIn("계정 서버", stop)

    def test_the_phone_lock_file_is_checked_with_cis_npm_on_a_copy(self):
        # MC-493: npm 11 here took a lock file CI's npm 10 refused; the check runs CI's npm on a copy, mobile/ untouched.
        Path(self.root, "mobile", "package-lock.json").write_text('{"lockfileVersion": 3}', encoding="utf-8")
        self.run_preflight(("preflight", "--skip-tests"), changed=["mobile/package-lock.json"])
        lock = [(args, cwd) for args, cwd, _ in self.ran if args[:1] == ["npx"]]
        copy = os.path.join("release", "preflight", "npm-lock", "mobile")
        self.assertEqual(lock, [(["npx", "-y", f"npm@{release.CI_NPM}", "ci", "--dry-run", "--ignore-scripts", "--no-audit",
                                  "--no-fund"], copy)])
        self.assertEqual(Path(self.root, copy, "package-lock.json").read_text(encoding="utf-8"), '{"lockfileVersion": 3}')
        self.assertTrue(Path(self.root, copy, "package.json").exists())
        ran = [(" ".join(args), cwd) for args, cwd, _ in self.ran]
        self.assertLess(ran.index((" ".join(lock[0][0]), copy)), ran.index(("npm run typecheck", "mobile")))

        self.ran.clear()
        self.run_preflight(("preflight", "--skip-tests"), changed=["docs/release.md"])
        self.assertFalse(any(args[:1] == ["npx"] for args, _, _ in self.ran))
        self.assertIn(f"폰 앱 lock 파일 (CI의 npm {release.CI_NPM}) — 건너뜀", "\n".join(self.said))

    def test_a_lock_file_cis_npm_refuses_fails_preflight_with_how_to_fix_it(self):
        self.failing = {f"npm@{release.CI_NPM}"}
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), changed=["mobile/package.json"]), 1)
        said = "\n".join(self.said)
        self.assertIn(f"폰 앱 lock 파일 (CI의 npm {release.CI_NPM}) — 실패", said)
        self.assertIn(f"npx npm@{release.CI_NPM} install --package-lock-only", said)
        self.assertIn("npm run typecheck", self.commands())  # the phone's own checks still run

    def test_cis_npm_follows_the_node_the_mobile_job_sets_up(self):
        # npm 10.9 is what Node 22 bundles: a new node-version in the workflow must move CI_NPM with it.
        workflow = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "mobile-relay-scripts.yml"
        job = workflow.read_text(encoding="utf-8").split("name: Mobile (Expo / React Native)", 1)[1]
        self.assertIn("node-version: '22'", job[:600])  # the job's own setup-node step
        self.assertTrue(release.CI_NPM.startswith("10."))

    @unittest.skipUnless(os.environ.get("MIGHTY_NPM_CI_TEST"), "runs npx npm@CI_NPM (network once); set MIGHTY_NPM_CI_TEST=1")
    def test_cis_npm_refuses_a_lock_file_missing_a_dependency(self):
        # The 0.8.8 case in small: package.json wants a package the lock file does not have (Dependabot dropped one).
        Path(self.root, "mobile", "package.json").write_text(
            '{"name": "t", "version": "1.0.0", "devDependencies": {"left-pad": "1.3.0"}}', encoding="utf-8")
        Path(self.root, "mobile", "package-lock.json").write_text(
            '{"name": "t", "version": "1.0.0", "lockfileVersion": 3, "requires": true,'
            ' "packages": {"": {"name": "t", "version": "1.0.0"}}}', encoding="utf-8")
        log_dir = os.path.join(self.root, "release", "preflight")
        with patch.object(release, "ROOT", self.root):
            [(args, cwd)] = release.npm_lock_check("mobile", log_dir)
        log = os.path.join(log_dir, "lock.log")
        self.assertNotEqual(release.preflight_run(args, cwd, None, log), 0)
        self.assertIn("Missing: left-pad@1.3.0 from lock file", Path(log).read_text(encoding="utf-8"))

    def test_a_missing_or_stale_node_modules_is_installed_first(self):
        shutil.rmtree(os.path.join(self.root, "mods/mighty-bridge/tests/node_modules"))
        os.utime(os.path.join(self.root, "native/windows/web/package-lock.json"))  # a merge brought a newer lockfile
        self.run_preflight(("preflight", "--skip-tests"))
        def ran_in(folder):
            return [" ".join(args) for args, cwd, _ in self.ran if cwd == os.path.join(*folder.split("/"))]
        self.assertEqual(ran_in("mods/mighty-bridge/tests"), ["npm ci --no-audit --no-fund", "npm run check"])
        self.assertEqual(ran_in("native/windows/web"), ["npm ci --no-audit --no-fund", "npm run typecheck", "npm test"])

    def test_the_guards_run_the_workflow_steps_in_pwsh(self):
        self.run_preflight(("preflight", "--skip-tests"))
        guards = [(args, cwd) for args, cwd, _ in self.ran if args[0] == "pwsh"]
        self.assertEqual(len(guards), 2)
        self.assertEqual({cwd for _, cwd in guards}, {os.path.join("native", "tauri")})
        script = Path(guards[0][0][-1]).read_text(encoding="utf-8")
        self.assertIn("$ErrorActionPreference = 'stop'", script)
        self.assertIn("'ok'", script)

    def test_without_pwsh_the_guards_are_skipped_and_a_moved_job_is_a_failure(self):
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), pwsh=False), 0)
        self.assertIn("Tauri 소스 가드 — 건너뜀 (pwsh 없음", "\n".join(self.said))

        def missing(*_):
            raise release.ReleaseError("native-tauri.yml에 잡 'guards'이(가) 없습니다")
        self.said.clear()
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), guards=missing), 1)
        self.assertIn("Tauri 소스 가드  [CI: native-tauri.yml guards]", self.said[-1])

    def test_on_a_mac_the_rust_checks_link_libghostty_as_ci_does(self):
        self.run_preflight(("preflight", "--skip-tests"), platform="darwin", fetch="/cache/GhosttyKit.xcframework")
        env = next(env for args, _, env in self.ran if args[:2] == ["cargo", "clippy"])
        self.assertEqual(env, {"MIGHTY_MAC_NATIVE": "1", "MIGHTY_GHOSTTY_XCFRAMEWORK": "/cache/GhosttyKit.xcframework"})

        self.ran.clear()
        self.assertEqual(self.run_preflight(("preflight", "--skip-tests"), platform="darwin", fetch=None), 0)
        env = next(env for args, _, env in self.ran if args[:2] == ["cargo", "clippy"])
        self.assertEqual(env, {})
        self.assertIn("libghostty를 받지 못해", "\n".join(self.said))

    def test_it_runs_every_script_test_the_scripts_job_runs(self):
        # A test added to mobile-relay-scripts.yml's scripts job without preflight would restart the PR's CI again.
        workflow = Path(release.ROOT, ".github", "workflows", "mobile-relay-scripts.yml").read_text(encoding="utf-8")
        job = workflow.split("\n  scripts:\n", 1)[1].split("\n  rust-audit:\n", 1)[0]
        wanted = set(re.findall(r"scripts/[\w/.-]+\.(?:mjs|py|sh|js)\b", job))
        self.assertIn("scripts/help/build.mjs", wanted)
        self.run_preflight(("preflight", "--skip-tests"))
        ran = set(arg for args, _, _ in self.ran for arg in args)
        self.assertEqual(sorted(wanted - ran), [])

    def test_preflight_takes_no_pr_number(self):
        with self.assertRaises(SystemExit), patch("sys.stderr"):
            release.main(["preflight", "83"])


class WorkflowJobScriptsTests(unittest.TestCase):
    def test_the_real_guards_job(self):
        scripts = release.workflow_job_scripts(str(Path(release.ROOT, ".github", "workflows", "native-tauri.yml")), "guards")
        self.assertGreaterEqual(len(scripts), 3)
        self.assertTrue(scripts[0][0].startswith("Detached starts only"))
        self.assertIn("$rules = @(", scripts[0][1])
        self.assertFalse(scripts[0][1].startswith(" "))
        for _, script in scripts:
            self.assertNotIn("- name:", script)

    def test_block_ends_at_the_next_step_and_job(self):
        temp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, temp, True)
        path = os.path.join(temp, "w.yml")
        Path(path).write_text("jobs:\n  a:\n    steps:\n      - run: |\n          echo a\n  guards:\n    steps:\n"
                              "      - name: One\n        # a comment\n        run: |\n          if (1) {\n            'x'\n          }\n\n"
                              "          'y'\n      - name: Two\n        run: echo inline\n      - name: Three\n        run: |\n"
                              "          'z'\n  after:\n    steps:\n      - run: |\n          echo after\n", encoding="utf-8")
        self.assertEqual(release.workflow_job_scripts(path, "guards"),
                         [("One", "if (1) {\n  'x'\n}\n\n'y'\n"), ("Three", "'z'\n")])
        with self.assertRaises(release.ReleaseError):
            release.workflow_job_scripts(path, "missing")


class PreflightHelperTests(unittest.TestCase):
    def test_changed_files_are_the_branch_against_origin_main_with_new_files(self):
        def sh(args, **_):
            return {"merge-base": "base", "diff": "mobile/app.json\nlocales/en.json\n", "ls-files": "relay/new.ts"}[args[1]]
        with patch.object(release, "sh", side_effect=sh):
            self.assertEqual(release.preflight_changed(), ["mobile/app.json", "locales/en.json", "relay/new.ts"])
        with patch.object(release, "sh", side_effect=release.ReleaseError("no origin/main")):
            self.assertIsNone(release.preflight_changed())

    def test_a_command_writes_its_output_to_the_log_and_returns_its_code(self):
        temp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, temp, True)
        log = os.path.join(temp, "01.log")
        code = release.preflight_run([sys.executable, "-c", "import os, sys; print(os.environ['PREFLIGHT_X']); sys.exit(3)"],
                                     temp, {"PREFLIGHT_X": "hello"}, log)
        self.assertEqual(code, 3)
        self.assertIn("hello", Path(log).read_text(encoding="utf-8"))
        self.assertEqual(release.preflight_run(["no-such-program-mc319"], temp, None, log), 127)


if __name__ == "__main__":
    unittest.main()
