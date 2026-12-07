#!/usr/bin/env python3
"""Build and sign an over-the-air update of the phone app (expo-updates protocol 1, signed JSON manifest), or check one.

    make-phone-update.py --dist <expo export dir> --config <expo config json> --runtime <40-hex> --version 0.7.4 \
        --commit <40-hex> --sign-key <PEM> --cert mobile/certs/phone-update-certificate.pem --out <dir>
    make-phone-update.py --verify <dir> --cert mobile/certs/phone-update-certificate.pem [--runtime <40-hex>]

The first form writes <out>/update.json, the envelope the Worker `mighty-phone-updates` serves (docs/phone-updates.md),
and copies every asset to <out>/<update id>/<sha256 hex><.ext>, the layout of mightycode/phone/android/<runtime>/ in R2.
It signs the manifest with RSA PKCS#1 v1.5 SHA-256 and refuses to write anything the certificate does not verify.
--verify checks such a folder: envelope, signature, runtime, every asset's file and hash. scripts/release.py (`phone`)
and .github/workflows/phone-update.yml use the same check (verify_update). Needs `cryptography`.
"""
import argparse, base64, datetime, hashlib, json, os, re, shutil, sys, uuid

FORMAT = "mighty-phone-update-v1"
PUBLIC_BASE = "https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode"
KEY_ID = "main"
ALG = "rsa-v1_5-sha256"
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
SIGNATURE_RE = re.compile(r'^sig="([A-Za-z0-9+/]+={0,2})", keyid="main", alg="rsa-v1_5-sha256"$')
CREATED_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")
EXT_RE = re.compile(r"^[A-Za-z0-9]{1,16}$")
CONTENT_TYPES = {
    "hbc": "application/javascript", "js": "application/javascript", "json": "application/json",
    "png": "image/png", "jpg": "image/jpeg", "jpeg": "image/jpeg", "gif": "image/gif", "webp": "image/webp",
    "svg": "image/svg+xml", "ttf": "font/ttf", "otf": "font/otf",
}


class UpdateError(Exception):
    pass


def digests(path):
    """(sha256 digest, md5 hex) of a file. The md5 hex is the asset key: Metro names exported assets by it, the bundle
    asks expo-updates for an asset by it, and the APK's embedded assets are keyed by it. sha256 is the integrity hash."""
    sha, md5 = hashlib.sha256(), hashlib.md5(usedforsecurity=False)
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            sha.update(chunk)
            md5.update(chunk)
    return sha.digest(), md5.hexdigest()


def inside(dist, rel_path):
    """The file rel_path names inside dist, or UpdateError. metadata.json comes from the build job, which ran npm: a
    path out of dist (absolute, .., or through a link) could name the signing key next to it, so none is followed."""
    if (not isinstance(rel_path, str) or not rel_path or os.path.isabs(rel_path) or "\\" in rel_path
            or any(part in ("", ".", "..") for part in rel_path.split("/"))):
        raise UpdateError(f"{rel_path!r} from metadata.json is not a plain relative path inside {dist}")
    root = os.path.realpath(dist)
    source = os.path.join(root, *rel_path.split("/"))
    if os.path.realpath(source) != source:
        raise UpdateError(f"{rel_path} from metadata.json goes through a link")
    if not os.path.isfile(source):
        raise UpdateError(f"{rel_path} from metadata.json is not in {dist}")
    return source


def b64url(raw):
    return base64.urlsafe_b64encode(raw).decode("ascii").rstrip("=")


def content_type(ext):
    return CONTENT_TYPES.get(ext.lower(), "application/octet-stream")


def canonical(value):
    """The manifest body: compact, sorted keys, pure ASCII, so its bytes are the same everywhere."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def signature_header(signature):
    return f'sig="{base64.b64encode(signature).decode("ascii")}", keyid="{KEY_ID}", alg="{ALG}"'


def load_certificate_key(cert_path):
    from cryptography import x509
    from cryptography.hazmat.primitives.asymmetric import rsa
    with open(cert_path, "rb") as f:
        key = x509.load_pem_x509_certificate(f.read()).public_key()
    if not isinstance(key, rsa.RSAPublicKey):
        raise UpdateError(f"{cert_path} does not hold an RSA public key")
    return key


def check_signature(body, header, cert_path):
    """Raise unless header is our signature header over body for the certificate's key."""
    from cryptography.exceptions import InvalidSignature
    from cryptography.hazmat.primitives import hashes
    from cryptography.hazmat.primitives.asymmetric import padding
    match = SIGNATURE_RE.match(header or "")
    if not match:
        raise UpdateError(f"signature header is not sig=\"…\", keyid=\"{KEY_ID}\", alg=\"{ALG}\"")
    try:
        load_certificate_key(cert_path).verify(base64.b64decode(match.group(1), validate=True), body, padding.PKCS1v15(), hashes.SHA256())
    except (InvalidSignature, ValueError):
        raise UpdateError(f"the signature does not verify with {cert_path}")


def sign(body, key_path):
    """RSA PKCS#1 v1.5 SHA-256 signature of body with the PEM key file (PKCS#8 or PKCS#1). The key is never printed."""
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import padding, rsa
    with open(key_path, "rb") as f:
        data = f.read()
    try:
        key = serialization.load_pem_private_key(data, password=None)
    except (ValueError, TypeError):
        raise UpdateError("the signing key is not an unencrypted PEM private key")
    finally:
        del data
    if not isinstance(key, rsa.RSAPrivateKey):
        raise UpdateError("the signing key is not an RSA key")
    return key.sign(body, padding.PKCS1v15(), hashes.SHA256())


def created_at(now=None):
    now = now or datetime.datetime.now(datetime.timezone.utc)
    return now.strftime("%Y-%m-%dT%H:%M:%S.") + f"{now.microsecond // 1000:03d}Z"


def expo_client(config):
    """The public Expo config the app reads as Constants.expoConfig, without the Firebase file paths of the build machine."""
    config = json.loads(json.dumps(config))
    for platform in ("android", "ios"):
        if isinstance(config.get(platform), dict):
            config[platform].pop("googleServicesFile", None)
    return config


def asset_url(public_base, runtime, update_id, name):
    return f"{public_base.rstrip('/')}/phone/android/{runtime}/{update_id}/{name}"


def build(dist, config, runtime, version, commit, sign_key, cert, out, public_base=PUBLIC_BASE, update_id=None, now=None):
    """Write <out>/update.json and the assets; the envelope."""
    if not SHA_RE.match(runtime or ""):
        raise UpdateError(f"runtime {runtime!r} is not a 40-hex fingerprint")
    if not SHA_RE.match(commit or ""):
        raise UpdateError(f"commit {commit!r} is not a 40-hex sha")
    if not version:
        raise UpdateError("version is empty")
    with open(os.path.join(dist, "metadata.json"), encoding="utf-8") as f:
        android = json.load(f)["fileMetadata"]["android"]
    with open(config, encoding="utf-8") as f:
        client = expo_client(json.load(f))
    update_id = update_id or str(uuid.uuid4())
    files = {}  # name in <out>/<id>/ -> source path

    def entry(rel_path, ext):
        source = inside(dist, rel_path)
        if not isinstance(ext, str) or not EXT_RE.match(ext):
            raise UpdateError(f"{rel_path}: odd file extension {ext!r}")
        raw, md5 = digests(source)
        name = f"{raw.hex()}.{ext}"  # the file in R2: immutable, named by its sha256
        files[name] = source
        return {"hash": b64url(raw), "key": md5, "contentType": content_type(ext),
                "url": asset_url(public_base, runtime, update_id, name)}, ext, name

    bundle = android["bundle"]
    launch, bundle_ext, launch_name = entry(bundle, os.path.splitext(str(bundle))[1].lstrip("."))
    if bundle_ext not in ("hbc", "js"):
        raise UpdateError(f"the bundle {bundle} is neither .hbc nor .js")
    assets, seen = [], {launch_name}
    for item in android.get("assets", []):
        asset, ext, name = entry(item["path"], item["ext"])
        if name in seen:  # the same bytes twice: one asset is enough
            continue
        seen.add(name)
        assets.append({**asset, "fileExtension": f".{ext}"})
    manifest = {
        "id": update_id, "createdAt": created_at(now), "runtimeVersion": runtime,
        "launchAsset": launch, "assets": assets, "metadata": {},
        "extra": {"expoClient": client, "mighty": {"version": version, "commit": commit}},
    }
    body = canonical(manifest)
    header = signature_header(sign(body.encode("ascii"), sign_key))
    check_signature(body.encode("ascii"), header, cert)  # never write an update the app would refuse
    envelope = {"format": FORMAT, "runtimeVersion": runtime, "signature": header, "manifest": body}
    os.makedirs(os.path.join(out, update_id))
    for name, source in files.items():
        shutil.copyfile(source, os.path.join(out, update_id, name))
    with open(os.path.join(out, "update.json"), "w", encoding="ascii", newline="\n") as f:
        f.write(canonical(envelope))
    return envelope


def verify_update(folder, cert, runtime=None, public_base=PUBLIC_BASE):
    """Check an update folder: the envelope's form, the signature with the certificate, the runtime, and that every asset
    the manifest names is in <folder>/<id>/ with its hash, and nothing else is. Returns (envelope, manifest, files) where
    files are (name inside <id>/, content type) in manifest order, the launch bundle first."""
    try:
        with open(os.path.join(folder, "update.json"), encoding="ascii") as f:
            envelope = json.load(f)
    except (OSError, ValueError) as error:
        raise UpdateError(f"update.json cannot be read: {error}")
    if not isinstance(envelope, dict) or set(envelope) != {"format", "runtimeVersion", "signature", "manifest"}:
        raise UpdateError("update.json is not an envelope {format, runtimeVersion, signature, manifest}")
    if envelope["format"] != FORMAT:
        raise UpdateError(f"update.json format is {envelope['format']!r}, not {FORMAT}")
    if not isinstance(envelope["manifest"], str) or not isinstance(envelope["signature"], str):
        raise UpdateError("update.json manifest and signature must be strings")
    body = envelope["manifest"]
    if not body.isascii():
        raise UpdateError("the manifest is not pure ASCII")
    check_signature(body.encode("ascii"), envelope["signature"], cert)
    manifest = json.loads(body)
    if canonical(manifest) != body:
        raise UpdateError("the manifest is not in its compact sorted form")
    rt = envelope["runtimeVersion"]
    if not SHA_RE.match(rt if isinstance(rt, str) else ""):
        raise UpdateError(f"runtimeVersion {rt!r} is not a 40-hex fingerprint")
    if manifest.get("runtimeVersion") != rt:
        raise UpdateError("the manifest's runtimeVersion differs from the envelope's")
    if runtime is not None and rt != runtime:
        raise UpdateError(f"the update is for runtime {rt}, not {runtime}")
    try:
        update_id = str(uuid.UUID(manifest["id"]))
    except (KeyError, ValueError, TypeError, AttributeError):
        raise UpdateError("the manifest id is not a uuid")
    if update_id != manifest["id"]:
        raise UpdateError("the manifest id is not a lowercase uuid")
    if not CREATED_RE.match(str(manifest.get("createdAt"))):
        raise UpdateError(f"createdAt {manifest.get('createdAt')!r} is not UTC with milliseconds")
    mighty = (manifest.get("extra") or {}).get("mighty") or {}
    if not SHA_RE.match(str(mighty.get("commit"))) or not mighty.get("version"):
        raise UpdateError("extra.mighty needs version and the 40-hex commit")
    if not isinstance((manifest.get("extra") or {}).get("expoClient"), dict):
        raise UpdateError("extra.expoClient is missing")
    launch, assets = manifest.get("launchAsset"), manifest.get("assets")
    if not isinstance(launch, dict) or not isinstance(assets, list):
        raise UpdateError("the manifest needs launchAsset and assets")
    if launch.get("contentType") != "application/javascript":
        raise UpdateError("the launch asset is not application/javascript")
    prefix = asset_url(public_base, rt, update_id, "")
    files = []
    for asset in [launch] + assets:
        if not isinstance(asset, dict):
            raise UpdateError("an asset is not an object")
        key, url = str(asset.get("key")), str(asset.get("url"))
        name = url[len(prefix):] if url.startswith(prefix) else ""
        if not re.fullmatch(r"[0-9a-f]{64}\.[A-Za-z0-9]{1,16}", name):
            raise UpdateError(f"asset url {url} is not {prefix}<sha256 hex>.<ext>")
        if not re.fullmatch(r"[0-9a-f]{32}", key):
            raise UpdateError(f"asset {name}: key {key!r} is not the md5 hex the app looks assets up by")
        if asset is not launch and asset.get("fileExtension") != name[64:]:
            raise UpdateError(f"asset {name}: fileExtension {asset.get('fileExtension')!r} does not match its url")
        path = os.path.join(folder, update_id, name)
        if os.path.islink(path) or not os.path.isfile(path):
            raise UpdateError(f"asset {name} is missing from {update_id}/")
        raw, md5 = digests(path)
        if raw.hex() != name[:64] or md5 != key or asset.get("hash") != b64url(raw):
            raise UpdateError(f"asset {name}: its file does not match the manifest's key/hash")
        if any(name == seen for seen, _ in files):
            raise UpdateError(f"asset {name} is listed twice")
        files.append((name, asset.get("contentType")))
    extra = set(os.listdir(folder)) - {"update.json", update_id}
    extra |= {f"{update_id}/{n}" for n in set(os.listdir(os.path.join(folder, update_id))) - {n for n, _ in files}}
    if extra:
        raise UpdateError(f"files the manifest does not name: {', '.join(sorted(extra))}")
    return envelope, manifest, files


def main(argv=None):
    p = argparse.ArgumentParser(description="Build and sign a phone app over-the-air update, or --verify one.")
    p.add_argument("--dist", help="expo export --platform android output folder (metadata.json)")
    p.add_argument("--config", help="npx expo config --type public --json output")
    p.add_argument("--runtime", help="the runtime fingerprint (40 hex) the update is for")
    p.add_argument("--version", help="VERSION at the built commit")
    p.add_argument("--commit", help="the built commit (40 hex)")
    p.add_argument("--sign-key", help="RSA private key PEM file (read, never printed)")
    p.add_argument("--cert", required=True, help="the app's code signing certificate PEM")
    p.add_argument("--public-base", default=PUBLIC_BASE, help="public URL of the bucket folder (default: %(default)s)")
    p.add_argument("--out", help="output folder (must not exist or be empty)")
    p.add_argument("--verify", metavar="DIR", help="check an update folder instead of building one")
    a = p.parse_args(argv)
    try:
        if a.verify:
            envelope, manifest, files = verify_update(a.verify, a.cert, a.runtime, a.public_base)
            mighty = manifest["extra"]["mighty"]
            print(f"ok: update {manifest['id']} for runtime {envelope['runtimeVersion']}, {mighty['version']} ({mighty['commit']}), "
                  f"created {manifest['createdAt']}, {len(files)} files")
            return 0
        missing = [n for n in ("dist", "config", "runtime", "version", "commit", "sign_key", "out") if not getattr(a, n)]
        if missing:
            p.error("missing " + ", ".join("--" + n.replace("_", "-") for n in missing))
        if os.path.exists(a.out) and os.listdir(a.out):
            raise UpdateError(f"{a.out} is not empty")
        envelope = build(a.dist, a.config, a.runtime, a.version, a.commit, a.sign_key, a.cert, a.out, a.public_base)
        manifest = json.loads(envelope["manifest"])
        print(f"wrote {os.path.join(a.out, 'update.json')}: update {manifest['id']} for runtime {a.runtime}, "
              f"{1 + len(manifest['assets'])} files, signature verified with {a.cert}")
        return 0
    except UpdateError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
