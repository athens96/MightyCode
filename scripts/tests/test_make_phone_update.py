"""scripts/make-phone-update.py with throwaway keys made at test time: python -m unittest scripts/tests/test_make_phone_update.py"""
import base64
import contextlib
import datetime
import hashlib
import importlib.util
import io
import json
import os
import re
import tempfile
import unittest
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, rsa
from cryptography.x509.oid import NameOID

spec = importlib.util.spec_from_file_location("make_phone_update", Path(__file__).resolve().parents[1] / "make-phone-update.py")
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)

RUNTIME = "a" * 40
COMMIT = "c" * 40
BUNDLE = b"\xc6\x1f\xbc\x03 hermes bytecode"
PNG = b"\x89PNG fake image"
TTF = b"\x00\x01\x00\x00 fake font"


def make_key_and_cert(folder, name, key=None):
    """A throwaway private key PEM (PKCS#8) and a self-signed certificate for it; their paths."""
    key = key or rsa.generate_private_key(public_exponent=65537, key_size=2048)
    subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "test")])
    now = datetime.datetime.now(datetime.timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(subject).issuer_name(subject).public_key(key.public_key())
            .serial_number(x509.random_serial_number()).not_valid_before(now).not_valid_after(now + datetime.timedelta(days=1))
            .sign(key, hashes.SHA256()))
    key_path, cert_path = os.path.join(folder, f"{name}.key"), os.path.join(folder, f"{name}.pem")
    with open(key_path, "wb") as f:
        f.write(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    with open(cert_path, "wb") as f:
        f.write(cert.public_bytes(serialization.Encoding.PEM))
    return key_path, cert_path


def b64url_sha(data):
    return base64.urlsafe_b64encode(hashlib.sha256(data).digest()).decode().rstrip("=")


class MakePhoneUpdateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.keys = tempfile.TemporaryDirectory()
        cls.key, cls.cert = make_key_and_cert(cls.keys.name, "main")
        cls.other_key, cls.other_cert = make_key_and_cert(cls.keys.name, "other")

    @classmethod
    def tearDownClass(cls):
        cls.keys.cleanup()

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = temp.name
        self.dist = os.path.join(self.temp, "dist")
        for rel, data in (("_expo/static/js/android/index-0123.hbc", BUNDLE), ("assets/aaa", PNG), ("assets/bbb", TTF)):
            os.makedirs(os.path.dirname(os.path.join(self.dist, rel)), exist_ok=True)
            with open(os.path.join(self.dist, rel), "wb") as f:
                f.write(data)
        metadata = {"version": 0, "bundler": "metro", "fileMetadata": {"android": {
            "bundle": "_expo/static/js/android/index-0123.hbc",
            "assets": [{"path": "assets/aaa", "ext": "png"}, {"path": "assets/bbb", "ext": "ttf"}]}}}
        with open(os.path.join(self.dist, "metadata.json"), "w", encoding="utf-8") as f:
            json.dump(metadata, f)
        self.config = os.path.join(self.temp, "expo-config.json")
        with open(self.config, "w", encoding="utf-8") as f:
            json.dump({"name": "Mighty Code", "version": "0.7.4", "description": "카메라",
                       "android": {"package": "xyz", "googleServicesFile": "/runner/temp/google-services.json"},
                       "ios": {"googleServicesFile": "/x/GoogleService-Info.plist", "buildNumber": "2"}}, f, ensure_ascii=False)
        self.out = os.path.join(self.temp, "out")

    def build(self, **kwargs):
        args = dict(dist=self.dist, config=self.config, runtime=RUNTIME, version="0.7.4", commit=COMMIT,
                    sign_key=self.key, cert=self.cert, out=self.out)
        args.update(kwargs)
        return tool.build(**args)

    def manifest_of(self, envelope):
        return json.loads(envelope["manifest"])

    def rewrite(self, change):
        """Change the envelope on disk with change(envelope) and write it back."""
        path = os.path.join(self.out, "update.json")
        with open(path, encoding="ascii") as f:
            envelope = json.load(f)
        change(envelope)
        with open(path, "w", encoding="ascii") as f:
            json.dump(envelope, f)

    def test_manifest_shape_hashes_and_asset_paths(self):
        envelope = self.build()
        self.assertEqual(set(envelope), {"format", "runtimeVersion", "signature", "manifest"})
        self.assertEqual(envelope["format"], "mighty-phone-update-v1")
        self.assertEqual(envelope["runtimeVersion"], RUNTIME)
        manifest = self.manifest_of(envelope)
        self.assertEqual(set(manifest), {"id", "createdAt", "runtimeVersion", "launchAsset", "assets", "metadata", "extra"})
        self.assertEqual(str(__import__("uuid").UUID(manifest["id"], version=4)), manifest["id"])
        self.assertRegex(manifest["createdAt"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$")
        self.assertEqual(manifest["runtimeVersion"], RUNTIME)
        self.assertEqual(manifest["metadata"], {})
        self.assertEqual(manifest["extra"]["mighty"], {"version": "0.7.4", "commit": COMMIT})
        base = f"{tool.PUBLIC_BASE}/phone/android/{RUNTIME}/{manifest['id']}/"
        launch = manifest["launchAsset"]
        # key: the md5 hex Metro names the asset by and the bundle looks it up by; the file in R2 is named by its sha256.
        self.assertEqual(launch, {"hash": b64url_sha(BUNDLE), "key": hashlib.md5(BUNDLE).hexdigest(),
                                  "contentType": "application/javascript",
                                  "url": base + hashlib.sha256(BUNDLE).hexdigest() + ".hbc"})
        self.assertNotIn("=", launch["hash"])
        expected = [(PNG, "png", "image/png"), (TTF, "ttf", "font/ttf")]
        self.assertEqual(len(manifest["assets"]), 2)
        for asset, (data, ext, mime) in zip(manifest["assets"], expected):
            name = hashlib.sha256(data).hexdigest()
            self.assertEqual(asset, {"hash": b64url_sha(data), "key": hashlib.md5(data).hexdigest(), "contentType": mime,
                                     "fileExtension": f".{ext}", "url": base + f"{name}.{ext}"})
            with open(os.path.join(self.out, manifest["id"], f"{name}.{ext}"), "rb") as f:
                self.assertEqual(f.read(), data)
        self.assertEqual(sorted(os.listdir(self.out)), sorted(["update.json", manifest["id"]]))
        self.assertEqual(len(os.listdir(os.path.join(self.out, manifest["id"]))), 3)

    def test_body_is_compact_sorted_ascii_and_firebase_paths_are_gone(self):
        envelope = self.build()
        body = envelope["manifest"]
        self.assertTrue(body.isascii())
        self.assertEqual(body, json.dumps(json.loads(body), sort_keys=True, separators=(",", ":"), ensure_ascii=True))
        self.assertIn("\\uce74\\uba54\\ub77c", body)  # 카메라, escaped
        client = self.manifest_of(envelope)["extra"]["expoClient"]
        self.assertNotIn("googleServicesFile", client["android"])
        self.assertNotIn("googleServicesFile", client["ios"])
        self.assertEqual(client["android"]["package"], "xyz")
        self.assertEqual(client["version"], "0.7.4")
        with open(os.path.join(self.out, "update.json"), "rb") as f:
            self.assertEqual(json.loads(f.read()), envelope)

    def test_signature_header_verifies_with_the_cert_and_not_another(self):
        envelope = self.build()
        # The Worker's check (phone-updates/src/worker.ts isSignatureHeader) and the exact form expo-updates reads.
        match = re.fullmatch(r'sig="([A-Za-z0-9+/]+={0,2})", keyid="main", alg="rsa-v1_5-sha256"', envelope["signature"])
        self.assertIsNotNone(match)
        from cryptography.hazmat.primitives.asymmetric import padding
        with open(self.cert, "rb") as f:
            public = x509.load_pem_x509_certificate(f.read()).public_key()
        public.verify(base64.b64decode(match.group(1)), envelope["manifest"].encode("utf-8"), padding.PKCS1v15(), hashes.SHA256())
        tool.verify_update(self.out, self.cert, RUNTIME)
        with self.assertRaisesRegex(tool.UpdateError, "does not verify"):
            tool.verify_update(self.out, self.other_cert, RUNTIME)

    def test_refuses_to_write_when_the_key_does_not_match_the_cert(self):
        with self.assertRaisesRegex(tool.UpdateError, "does not verify"):
            self.build(sign_key=self.other_key)
        self.assertFalse(os.path.exists(self.out))

    def test_a_non_rsa_key_is_refused_and_never_printed(self):
        ec_key, _ = make_key_and_cert(self.temp, "ec", key=ec.generate_private_key(ec.SECP256R1()))
        with self.assertRaisesRegex(tool.UpdateError, "not an RSA key"):
            self.build(sign_key=ec_key)
        with open(self.key, encoding="ascii") as f:
            secret = f.read().splitlines()[1]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = tool.main(["--dist", self.dist, "--config", self.config, "--runtime", RUNTIME, "--version", "0.7.4",
                              "--commit", COMMIT, "--sign-key", self.key, "--cert", self.other_cert, "--out", self.out])
        self.assertEqual(code, 1)
        self.assertNotIn(secret, out.getvalue() + err.getvalue())

    def test_unknown_extensions_get_octet_stream(self):
        self.assertEqual(tool.content_type("bin"), "application/octet-stream")
        self.assertEqual(tool.content_type("JPEG"), "image/jpeg")
        self.assertEqual(tool.content_type("js"), "application/javascript")

    def test_verify_main_reports_ok(self):
        self.build()
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(tool.main(["--verify", self.out, "--cert", self.cert, "--runtime", RUNTIME]), 0)
        self.assertIn("ok: update", out.getvalue())

    def test_verify_catches_a_tampered_asset(self):
        manifest = self.manifest_of(self.build())
        name = manifest["assets"][0]["url"].rsplit("/", 1)[1]
        with open(os.path.join(self.out, manifest["id"], name), "ab") as f:
            f.write(b"!")
        with self.assertRaisesRegex(tool.UpdateError, "does not match"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def test_verify_catches_a_missing_or_extra_asset(self):
        manifest = self.manifest_of(self.build())
        folder = os.path.join(self.out, manifest["id"])
        with open(os.path.join(folder, "stray.js"), "w") as f:
            f.write("x")
        with self.assertRaisesRegex(tool.UpdateError, "does not name"):
            tool.verify_update(self.out, self.cert, RUNTIME)
        os.remove(os.path.join(folder, "stray.js"))
        os.remove(os.path.join(folder, manifest["launchAsset"]["url"].rsplit("/", 1)[1]))
        with self.assertRaisesRegex(tool.UpdateError, "missing"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def resign(self, change):
        """Change the manifest with change(manifest) and sign it again, as a faulty build with the real key would."""
        with open(os.path.join(self.out, "update.json"), encoding="ascii") as f:
            manifest = self.manifest_of(json.load(f))
        change(manifest)
        body = tool.canonical(manifest)
        header = tool.signature_header(tool.sign(body.encode("ascii"), self.key))
        self.rewrite(lambda e: e.update(manifest=body, signature=header))

    def test_verify_refuses_an_asset_listed_twice(self):
        self.build()
        self.resign(lambda manifest: manifest["assets"].append(manifest["assets"][0]))
        with self.assertRaisesRegex(tool.UpdateError, "listed twice"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def test_verify_refuses_a_link_in_place_of_an_asset(self):
        manifest = self.manifest_of(self.build())
        path = os.path.join(self.out, manifest["id"], manifest["assets"][0]["url"].rsplit("/", 1)[1])
        elsewhere = os.path.join(self.temp, "elsewhere")
        os.rename(path, elsewhere)
        os.symlink(elsewhere, path)
        with self.assertRaisesRegex(tool.UpdateError, "missing"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def test_never_writes_into_a_folder_that_already_holds_something(self):
        os.makedirs(self.out)
        with open(os.path.join(self.out, "update.json"), "w") as f:
            f.write("an earlier update")
        said = io.StringIO()
        with contextlib.redirect_stderr(said), contextlib.redirect_stdout(said):
            code = tool.main(["--dist", self.dist, "--config", self.config, "--runtime", RUNTIME, "--version", "0.7.4",
                              "--commit", COMMIT, "--sign-key", self.key, "--cert", self.cert, "--out", self.out])
        self.assertNotEqual(code, 0)
        self.assertIn("is not empty", said.getvalue())
        self.assertEqual(os.listdir(self.out), ["update.json"])

    def test_verify_catches_a_tampered_manifest(self):
        self.build()
        self.rewrite(lambda e: e.update(manifest=e["manifest"].replace('"version":"0.7.4"', '"version":"0.7.5"', 1)))
        with self.assertRaisesRegex(tool.UpdateError, "does not verify"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def test_verify_catches_a_wrong_runtime(self):
        self.build()
        with self.assertRaisesRegex(tool.UpdateError, "not " + "b" * 40):
            tool.verify_update(self.out, self.cert, "b" * 40)
        self.rewrite(lambda e: e.update(runtimeVersion="b" * 40))
        with self.assertRaisesRegex(tool.UpdateError, "differs"):
            tool.verify_update(self.out, self.cert)

    def test_verify_catches_a_bad_envelope(self):
        self.build()
        self.rewrite(lambda e: e.update(format="other"))
        with self.assertRaisesRegex(tool.UpdateError, "format"):
            tool.verify_update(self.out, self.cert, RUNTIME)
        self.rewrite(lambda e: e.update(format=tool.FORMAT, signature=e["signature"].replace('keyid="main"', 'keyid="old"')))
        with self.assertRaisesRegex(tool.UpdateError, "signature header"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def write_metadata(self, bundle, assets):
        with open(os.path.join(self.dist, "metadata.json"), "w", encoding="utf-8") as f:
            json.dump({"version": 0, "bundler": "metro", "fileMetadata": {"android": {"bundle": bundle, "assets": assets}}}, f)

    def test_never_takes_a_file_from_outside_the_build_output(self):
        # The sign job writes the key next to build/dist; metadata.json comes from the build job, which ran npm.
        secret = os.path.join(self.temp, "phone-update-signing.pem")
        with open(secret, "w") as f:
            f.write("-----BEGIN PRIVATE KEY-----\n")
        os.symlink(secret, os.path.join(self.dist, "assets", "link"))
        os.symlink(os.path.dirname(secret), os.path.join(self.dist, "up"))
        bundle = "_expo/static/js/android/index-0123.hbc"
        for path in (secret, "../phone-update-signing.pem", "assets/../../phone-update-signing.pem", "assets/link",
                     "up/phone-update-signing.pem", "./assets/aaa", "assets//aaa", "assets\\aaa", "", None):
            self.write_metadata(bundle, [{"path": path, "ext": "png"}])
            with self.assertRaises(tool.UpdateError, msg=repr(path)):
                self.build()
            self.assertFalse(os.path.exists(self.out), repr(path))
        self.write_metadata(secret, [])
        with self.assertRaises(tool.UpdateError):
            self.build()
        self.write_metadata(bundle, [{"path": "assets/aaa", "ext": "../png"}])
        with self.assertRaisesRegex(tool.UpdateError, "extension"):
            self.build()

    def test_verify_refuses_a_signed_update_keyed_by_sha256(self):
        # The 0.7.4 review: a sha256 key is signed fine, but the bundle asks for an asset by its md5, so new assets never load.
        manifest = self.manifest_of(self.build())
        asset = manifest["assets"][0]
        asset["key"] = asset["url"].rsplit("/", 1)[1][:64]
        body = tool.canonical(manifest)
        header = tool.signature_header(tool.sign(body.encode("ascii"), self.key))
        self.rewrite(lambda e: e.update(manifest=body, signature=header))
        with self.assertRaisesRegex(tool.UpdateError, "md5 hex"):
            tool.verify_update(self.out, self.cert, RUNTIME)

    def test_bad_inputs_are_refused(self):
        for kwargs, words in [({"runtime": "../x"}, "runtime"), ({"commit": "HEAD"}, "commit"), ({"version": ""}, "version")]:
            with self.assertRaisesRegex(tool.UpdateError, words):
                self.build(**kwargs)
        os.remove(os.path.join(self.dist, "assets", "bbb"))
        with self.assertRaisesRegex(tool.UpdateError, "assets/bbb"):
            self.build()


if __name__ == "__main__":
    unittest.main()
