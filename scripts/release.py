#!/usr/bin/env python3
"""Release Mighty Code one step at a time (docs/release.md).

    release.py preflight [--skip-tests]   (PR을 열기 전 로컬 전체 검사 — 하나라도 실패하면 PR을 열지 않음, 릴리스 PR 단계)
    release.py check --version 0.4.48
    release.py version --summary "<한 줄 요약>"
    release.py push --yes
    release.py ci [--commit <later CI-fix sha on main>]
    release.py download
    release.py manifest [--apk PATH]      (CI signs: release-manifest.yml; --sign-key PATH signs locally instead)
    release.py page
    release.py upload --dry-run | --yes
    release.py github --yes
    release.py verify
    release.py status | next [...]
    release.py pr-watch [<PR 번호>] [--interval 60]   (PR 검사를 보다 첫 실패에서 바로 멈춤, 릴리스 PR 단계)
    release.py phone [--commit SHA] [--yes]      (the phone bundle over the air, when only JavaScript changed)
    release.py phone --withdraw [--yes]          (stop offering the current phone bundle)

State lives in release/<ver>/state.json (release/ is gitignored). Every step needs the steps
before it (unless --force). Steps that publish (push, upload, github) do nothing without --yes.
latest.json is signed by the release-manifest.yml workflow with the repository secret MIGHTY_UPDATE_SIGNING_KEY
(the only copy of the key). With --sign-key the key is only a path handed to make-update-manifest.py; this script never reads it.
"""
import argparse, base64, datetime, difflib, hashlib, importlib.util, json, os, re, shutil, subprocess, sys, textwrap, time, urllib.error, urllib.request, zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RELEASE_ROOT = os.path.join(ROOT, "release")
MOBILE = os.path.join(ROOT, "mobile")
PUBLIC_BASE = "https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode"
BUCKET = "mightycode"
# Where the apps from before the rename to Mighty Code (0.4.53 and older) look for updates and the download page
# (docs/rename-identifiers.md). Each release also writes its signed latest.json there, whose package addresses point
# into the new bucket, and a page that sends a visitor on to the new one.
LEGACY_BASE = "https://pub-fd035e0a9ad7411f8d8d8963cc2b9702.r2.dev/mightyclaude"
LEGACY_BUCKET = "mightyclaude"
# The public half of the update signing key (also in .github/workflows/native-windows.yml).
PUBLIC_KEY = "C02DD3qWG+A5gJdYwpaEnvpzYugo354CLtUtU+oXmZ4="
FORMAT = "mightyclaude-update-v1"
REPO = "athens96/MightyCode"
# The phone app's runtime fingerprint (mobile/fingerprint.config.js) decides which installed APKs an over-the-air bundle
# may go to. Each new APK publishes its own next to it, and `phone` sends a bundle only for that fingerprint
# (docs/release.md "폰 앱 번들 업데이트").
PHONE_FINGERPRINT = "fingerprint.json"
PHONE_FINGERPRINT_KEY = "android/fingerprint.json"
# Over-the-air bundles: phone-update.yml builds and signs one in CI (the key is only the release environment's secret
# MIGHTY_PHONE_UPDATE_SIGNING_KEY), `phone` checks it with the app's certificate and puts it in R2 under
# mightycode/phone/android/<runtime>/, and the Worker mighty-phone-updates serves it to the app (docs/phone-updates.md).
PHONE_WORKFLOW = "phone-update.yml"
PHONE_ARTIFACT = "MightyCode-phone-update"
PHONE_CERT = os.path.join(MOBILE, "certs", "phone-update-certificate.pem")
PHONE_UPDATE_SCRIPT = os.path.join(ROOT, "scripts", "make-phone-update.py")
PHONE_MANIFEST_URL = "https://mighty-phone-updates.athens96.workers.dev/android/manifest"  # mobile/app.json updates.url
PHONE_IMMUTABLE = "public, max-age=31536000, immutable"
FINGERPRINT_RE = re.compile(r"^[0-9a-f]{40}$")
STEPS = ["check", "version", "push", "ci", "download", "manifest", "page", "upload", "github", "verify"]
# Re-running these replaces files the later steps used, so the later steps must run again.
PRODUCERS = {"ci", "download", "manifest", "page"}
PUBLISHING = {"push", "upload", "github"}
# `wrangler r2 object put` refuses larger files (MAX_UPLOAD_SIZE_BYTES in wrangler 4).
MAX_UPLOAD_BYTES = 300 * 1024 * 1024
VERSION_RE = re.compile(r"^\d+\.\d+\.\d+$")
PLACEHOLDER = "(채워 주세요)"
WORKFLOWS = {"macos": "native-macos.yml", "windows": "native-windows.yml"}
# Signs latest.json with the repository secret MIGHTY_UPDATE_SIGNING_KEY, the only copy of the private key.
MANIFEST_WORKFLOW = "release-manifest.yml"
MANIFEST_ARTIFACT = "MightyCode-release-manifest"
ARTIFACTS = {  # artifact name -> (workflow, files inside)
    "MightyCode-native-macos": ("macos", ["MightyCode-macos.zip"]),
    "MightyCode-native-windows-x64": ("windows", ["MightyCode-windows-x64.zip", "MightyCode-windows-x64.zip.sha256",
                                                    "MightyCode-windows-x64-setup.exe", "MightyCode-windows-x64-setup.exe.sha256"]),
    "MightyCode-native-windows-arm64": ("windows", ["MightyCode-windows-arm64.zip", "MightyCode-windows-arm64.zip.sha256",
                                                      "MightyCode-windows-arm64-setup.exe", "MightyCode-windows-arm64-setup.exe.sha256"]),
}
# The five packages, in upload order; the manifest names the three zips.
PACKAGES = ["MightyCode-macos.zip", "MightyCode-windows-x64.zip", "MightyCode-windows-arm64.zip",
            "MightyCode-windows-x64-setup.exe", "MightyCode-windows-arm64-setup.exe"]
MANIFEST_ROLES = {"macos": "MightyCode-macos.zip", "x64": "MightyCode-windows-x64.zip", "arm64": "MightyCode-windows-arm64.zip"}
# Shipped when the run made them: the Mac dmg comes from the notarize-macos job, which runs only once
# notarization is set up (repository variable MIGHTY_MAC_NOTARIZE). artifact -> files it may hold.
OPTIONAL_ARTIFACT_FILES = {"MightyCode-native-macos": ["MightyCode-macos.dmg"]}
OPTIONAL_PACKAGES = ["MightyCode-macos.dmg"]


class ReleaseError(Exception):
    pass


class FetchError(ReleaseError):
    """A public URL could not be read (network, HTTP error, or not JSON)."""


def say(message):
    print(message, flush=True)


# ---------------------------------------------------------------- small helpers (patched in tests)

def sh(args, check=True, capture=True, cwd=ROOT):
    """Run a command; its stdout as text. A missing tool or a failure is a ReleaseError."""
    exe = shutil.which(args[0]) or args[0]  # wrangler/gh are .cmd shims on Windows
    try:
        done = subprocess.run([exe] + list(args[1:]), cwd=cwd, capture_output=capture, text=True, encoding="utf-8", errors="replace")
    except FileNotFoundError:
        raise ReleaseError(f"{args[0]}을(를) 찾을 수 없습니다")
    if check and done.returncode != 0:
        detail = (done.stderr or done.stdout or "").strip() if capture else ""
        raise ReleaseError(f"실패: {' '.join(args)}" + (f"\n{detail}" if detail else ""))
    return (done.stdout or "").strip() if capture else ""


def sh_ok(args):
    try:
        exe = shutil.which(args[0])
        return bool(exe) and subprocess.run([exe] + list(args[1:]), cwd=ROOT, capture_output=True).returncode == 0
    except OSError:
        return False


def fetch(url):
    request = urllib.request.Request(url, headers={"Cache-Control": "no-cache", "User-Agent": "mightyclaude-release"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.read()
    except (OSError, ValueError) as error:  # URLError/HTTPError/timeouts are OSErrors
        raise FetchError(f"{url}을(를) 읽지 못했습니다: {error}")


def fetch_response(url, headers):
    """(status, headers with lowercase names, body) of a GET; an HTTP error status is an answer, not an exception."""
    request = urllib.request.Request(url, headers={"Cache-Control": "no-cache", "User-Agent": "mightyclaude-release", **headers})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.status, {k.lower(): v for k, v in response.headers.items()}, response.read()
    except urllib.error.HTTPError as error:
        return error.code, {k.lower(): v for k, v in error.headers.items()}, error.read()
    except (OSError, ValueError) as error:
        raise FetchError(f"{url}을(를) 읽지 못했습니다: {error}")


def head_size(url):
    request = urllib.request.Request(url, method="HEAD", headers={"Cache-Control": "no-cache", "User-Agent": "mightyclaude-release"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return int(response.headers.get("Content-Length", "-1"))
    except (OSError, ValueError) as error:
        raise FetchError(f"{url}: {error}")


def fetch_json(url):
    try:
        return json.loads(fetch(url))
    except ValueError as error:
        raise FetchError(f"{url}이(가) JSON이 아닙니다: {error}")


def read_text(path):
    """A notes file as text; a BOM from Windows editors is dropped."""
    with open(path, encoding="utf-8-sig") as f:
        return f.read()


def envelope_payload(envelope):
    try:
        return json.loads(base64.b64decode(envelope["payload"]).decode("utf-8"))
    except (KeyError, ValueError) as error:
        raise ReleaseError(f"봉투의 payload를 읽을 수 없습니다: {error}")


def check_upload_size(path):
    size = os.path.getsize(path)
    if size > MAX_UPLOAD_BYTES:
        raise ReleaseError(f"{os.path.basename(path)}이(가) {size:,} B로 wrangler r2 object put 한도(300 MiB)를 넘습니다 — "
                           "패키지를 줄이거나 다른 업로드 방법이 필요합니다")


def digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def rel(path):
    try:
        return os.path.relpath(path, ROOT)
    except ValueError:  # another drive on Windows
        return path


def version_tuple(version):
    if not VERSION_RE.match(version or ""):
        raise ReleaseError(f"버전 {version!r}은(는) x.y.z 꼴이 아닙니다")
    return tuple(int(p) for p in version.split("."))


def read_version_file():
    with open(os.path.join(ROOT, "VERSION"), encoding="utf-8") as f:
        return f.read().strip()


def phone_fingerprint():
    """mobile/'s runtime fingerprint for Android, as EAS computes it when it builds or publishes."""
    if not os.environ.get("GOOGLE_SERVICES_JSON"):
        # app.config.js adds the Firebase plugins only with it, and the plugins are part of the fingerprint.
        raise ReleaseError("GOOGLE_SERVICES_JSON이 없습니다 — APK를 만들 때와 같은 설정으로 지문을 계산해야 합니다")
    out = sh(["npx", "expo-updates", "fingerprint:generate", "--platform", "android"], cwd=MOBILE)
    try:
        value = json.loads(out)["hash"]
    except (ValueError, KeyError, TypeError) as error:
        raise ReleaseError(f"런타임 지문을 읽지 못했습니다: {error}")
    if not FINGERPRINT_RE.match(value or ""):
        raise ReleaseError(f"런타임 지문이 이상합니다: {value!r}")
    return value


def apk_has_runtime(path, fingerprint):
    """True when the APK was built for that runtime: with the fingerprint policy, expo-updates writes the runtime it was
    built with to assets/fingerprint and reads it from there to ask for bundles."""
    try:
        with zipfile.ZipFile(path) as apk:
            try:
                built = apk.read("assets/fingerprint").decode("ascii", "replace").strip()
            except KeyError:
                raise ReleaseError("APK에 assets/fingerprint가 없습니다 — expo-updates가 든 APK가 아닙니다")
    except (OSError, zipfile.BadZipFile) as error:
        raise ReleaseError(f"APK를 읽지 못했습니다: {error}")
    return built == fingerprint


def write_phone_fingerprint(folder, apk_version, fingerprint):
    path = os.path.join(folder, PHONE_FINGERPRINT)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"version": apk_version, "runtimeVersion": fingerprint}, f, indent=2)
        f.write("\n")
    return path


# ---------------------------------------------------------------- state

def release_dir(version):
    return os.path.join(RELEASE_ROOT, version)


def current_pointer():
    return os.path.join(RELEASE_ROOT, ".current")


def resolve_version(given):
    if given:
        return given
    if os.path.exists(current_pointer()):
        with open(current_pointer(), encoding="utf-8") as f:
            return f.read().strip()
    raise ReleaseError("진행 중인 릴리스가 없습니다. 먼저 `release.py check --version x.y.z`를 실행하세요")


def load_state(version):
    path = os.path.join(release_dir(version), "state.json")
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    return {"version": version, "done": {}, "data": {}}


def save_state(state):
    folder = release_dir(state["version"])
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, "state.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(state, f, ensure_ascii=False, indent=2)
        f.write("\n")


def mark_done(state, step, changed=True):
    state["done"][step] = datetime.datetime.now().isoformat(timespec="seconds")
    if step in PRODUCERS and changed:
        later = [s for s in STEPS[STEPS.index(step) + 1:] if s in state["done"]]
        for s in later:
            del state["done"][s]
        if later:
            say(f"  ※ 파일이 새로 만들어져 다음 단계를 다시 해야 합니다: {', '.join(later)}")
    save_state(state)


def next_step(state):
    return next((s for s in STEPS if s not in state["done"]), None)


def require_previous(state, step, force=False):
    missing = [s for s in STEPS[:STEPS.index(step)] if s not in state["done"]]
    if missing and not force:
        raise ReleaseError(f"'{step}' 전에 끝내야 할 단계가 있습니다: {', '.join(missing)} (무시하려면 --force)")


# ---------------------------------------------------------------- notes

def notes_path(version):
    return os.path.join(RELEASE_ROOT, f"{version}-notes.md")


def update_notes_path(version):
    return os.path.join(release_dir(version), "update-notes.md")


def notes_template(version):
    rows = "\n".join(f"| {name}{' (Apple Silicon)' if 'macos' in name else ''} | `{{{{SHA:{name}}}}}` | {{{{SIZE:{name}}}}} |"
                     for name in ["MightyCode-macos.zip", "MightyCode-windows-x64-setup.exe", "MightyCode-windows-arm64-setup.exe",
                                  "MightyCode-windows-x64.zip", "MightyCode-windows-arm64.zip"])
    return f"""{{{{DATE}}}} · Mac build {{{{MAC_BUILD}}}} · Windows (beta) x64·ARM64 · Android {{{{ANDROID}}}}

<details open>
<summary><b>한국어</b></summary>

{PLACEHOLDER} {version}에서 바뀐 점

</details>

<details>
<summary><b>English</b></summary>

{PLACEHOLDER} What changed in {version}

</details>

## Downloads · 내려받기 · 下载 · ダウンロード
{PUBLIC_BASE}/

Mac and Windows can also update from inside the app. · 맥과 윈도우는 앱 안의 업데이트로도 받을 수 있습니다. · Mac 和 Windows 也可以在应用内更新。 · Mac と Windows はアプリ内のアップデートでも入手できます。

| File · 파일 · 文件 · ファイル | SHA-256 | Size · 크기 · 大小 · サイズ |
|---|---|---|
{rows}
{{{{DMG_ROW}}}}{{{{ANDROID_ROW}}}}
"""


def ensure_notes(version):
    """Create the release notes and the short update notes from templates when missing; the paths created."""
    created = []
    if not os.path.exists(notes_path(version)):
        os.makedirs(RELEASE_ROOT, exist_ok=True)
        with open(notes_path(version), "w", encoding="utf-8", newline="\n") as f:
            f.write(notes_template(version))
        created.append(notes_path(version))
    if not os.path.exists(update_notes_path(version)):
        os.makedirs(release_dir(version), exist_ok=True)
        with open(update_notes_path(version), "w", encoding="utf-8", newline="\n") as f:
            f.write(f"- {PLACEHOLDER} 앱의 업데이트 안내에 보일 짧은 한국어 요약 (한 줄에 하나)\n")
        created.append(update_notes_path(version))
    return created


def fill_notes(text, values):
    """Replace {{TOKEN}} placeholders the release now knows; unknown tokens stay."""
    return re.sub(r"\{\{([A-Z_]+(?::[^}]+)?)\}\}", lambda m: str(values[m.group(1)]) if m.group(1) in values else m.group(0), text)


def unfinished_notes(text):
    return [m for m in ([PLACEHOLDER, "(fill in)"] + re.findall(r"\{\{[^}]+\}\}", text)) if m in text]


def rendered_notes_path(version):
    """The GitHub release body: release/<ver>-notes.md (kept with its {{…}} tokens) filled from the current state."""
    return os.path.join(release_dir(version), "release-notes.md")


def note_values(state):
    data = state["data"]
    values = {"DATE": data.get("date") or datetime.date.today().isoformat()}
    if "build" in data:
        values["MAC_BUILD"] = data["build"]
    for name, info in data.get("files", {}).items():
        values[f"SHA:{name}"], values[f"SIZE:{name}"] = info["sha256"], info["size"]
    dmg = data.get("files", {}).get("MightyCode-macos.dmg")
    values["DMG_ROW"] = f"| MightyCode-macos.dmg (Apple Silicon) | `{dmg['sha256']}` | {dmg['size']} |\n" if dmg else ""
    apk, old = data.get("apk"), data.get("previousApk")
    if apk:
        values["ANDROID"] = apk["version"]
        values["ANDROID_ROW"] = f"| MightyCode-{apk['version']}.apk (Android) | `{apk['sha256']}` | {apk['size']} |"
    elif old:
        values["ANDROID"] = old
        values["ANDROID_ROW"] = f"\nAndroid: {old} APK — https://github.com/{REPO}/releases/tag/v{old}"
    return values


def render_notes(state):
    """Write the release body from the template and today's state (re-rendered every time); its text."""
    version = state["version"]
    template = read_text(notes_path(version))
    if not template.strip():
        raise ReleaseError(f"{rel(notes_path(version))}이(가) 비었습니다")
    text = fill_notes(template, note_values(state))
    os.makedirs(release_dir(version), exist_ok=True)
    with open(rendered_notes_path(version), "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    return text


# ---------------------------------------------------------------- manifest

def make_manifest(version, build, folder, sign_key, notes_file, out, base=PUBLIC_BASE):
    """Run scripts/make-update-manifest.py for the three zips in folder; it reads the key, not us."""
    args = [sys.executable, os.path.join(ROOT, "scripts", "make-update-manifest.py"),
            "--macos", os.path.join(folder, MANIFEST_ROLES["macos"]),
            "--windows-x64", os.path.join(folder, MANIFEST_ROLES["x64"]),
            "--windows-arm64", os.path.join(folder, MANIFEST_ROLES["arm64"]),
            "--base-url", f"{base}/{version}", "--out", out, "--version", version, "--build", str(build),
            "--notes-file", notes_file, "--sign-key", sign_key]
    done = subprocess.run(args, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.returncode != 0:
        raise ReleaseError("make-update-manifest.py 실패:\n" + (done.stderr or done.stdout).strip())


def verify_envelope(envelope, version, build, folder, public_key=PUBLIC_KEY, base=PUBLIC_BASE):
    """Check the signed envelope against the public key and the files in folder; the payload, or ReleaseError."""
    from cryptography.exceptions import InvalidSignature
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
    if envelope.get("format") != FORMAT:
        raise ReleaseError(f"봉투 format이 {envelope.get('format')!r}입니다")
    try:
        payload_bytes = base64.b64decode(envelope["payload"], validate=True)
        signature = base64.b64decode(envelope["signature"], validate=True)
        Ed25519PublicKey.from_public_bytes(base64.b64decode(public_key)).verify(signature, payload_bytes)
    except InvalidSignature:
        raise ReleaseError("서명이 공개 키와 맞지 않습니다 (다른 키로 서명했거나 내용이 바뀌었습니다)")
    except (KeyError, ValueError) as error:
        raise ReleaseError(f"봉투를 읽을 수 없습니다: {error}")
    payload = json.loads(payload_bytes.decode("utf-8"))
    problems = []
    if payload.get("version") != version or envelope.get("version") != version:
        problems.append(f"버전 {payload.get('version')}/{envelope.get('version')} ≠ {version}")
    if payload.get("build") != build:
        problems.append(f"build {payload.get('build')} ≠ {build}")
    if not str(payload.get("notes", "")).strip() or PLACEHOLDER in str(payload.get("notes", "")):
        problems.append("notes가 비었거나 채워지지 않았습니다")
    entries = {"macos": payload.get("macos"), "x64": (payload.get("windows") or {}).get("x64"),
               "arm64": (payload.get("windows") or {}).get("arm64")}
    for role, name in MANIFEST_ROLES.items():
        entry, path = entries[role], os.path.join(folder, name)
        if not entry:
            problems.append(f"{role} 항목이 없습니다")
            continue
        if entry.get("url") != f"{base}/{version}/{name}":
            problems.append(f"{role} url {entry.get('url')}")
        if entry.get("size") != os.path.getsize(path):
            problems.append(f"{role} size {entry.get('size')} ≠ {os.path.getsize(path)}")
        if entry.get("sha256") != digest(path):
            problems.append(f"{role} sha256이 파일과 다릅니다")
    if problems:
        raise ReleaseError("매니페스트 확인 실패: " + "; ".join(problems))
    return payload


# ---------------------------------------------------------------- download page

PAGE_TEMPLATE = os.path.join(ROOT, "scripts", "download-page", "index.html")
PAGE_ICON = os.path.join(ROOT, "scripts", "download-page", "icon.png")


def page_version(html):
    """The version a download page announces (`버전 X`, in the old page's bare <p> or the template's)."""
    found = re.search(r'<p(?: class="version")?>버전 (\d+\.\d+\.\d+)</p>', html)
    return found.group(1) if found else None


def render_page(version, apk_version, has_dmg, template=None):
    """The download page for version from scripts/download-page: its {{…}} fields filled, the app icon inlined,
    and the <!-- dmg-begin --> … <!-- dmg-end --> blocks kept only when the release ships a dmg."""
    html = template if template is not None else read_text(PAGE_TEMPLATE)
    block = re.compile(r"[ \t]*<!-- dmg-begin -->\n(.*?)[ \t]*<!-- dmg-end -->\n", re.S)
    html = block.sub((lambda m: m.group(1)) if has_dmg else "", html)
    with open(PAGE_ICON, "rb") as f:
        icon = "data:image/png;base64," + base64.b64encode(f.read()).decode("ascii")
    html = html.replace("{{VERSION}}", version).replace("{{APK_VERSION}}", apk_version).replace("{{ICON}}", icon)
    left = re.findall(r"\{\{[A-Z_]+\}\}|<!-- dmg-(?:begin|end) -->", html)
    if left:
        raise ReleaseError(f"내려받기 페이지 템플릿에 채우지 못한 자리가 있습니다: {', '.join(sorted(set(left)))}")
    return html


def page_apk_version(html):
    found = re.search(r'download="MightyCode-(\d+\.\d+\.\d+)\.apk"', html)
    return found.group(1) if found else None


# ---------------------------------------------------------------- upload

CONTENT_TYPES = {".zip": "application/zip", ".exe": "application/vnd.microsoft.portable-executable", ".dmg": "application/x-apple-diskimage",
                 ".apk": "application/vnd.android.package-archive", ".json": "application/json", ".html": "text/html; charset=utf-8"}


def upload_plan(version, folder, apk=None, names=PACKAGES, fingerprint=None):
    """(key, file, content type, cache control) in upload order: packages, latest.json, APK, its fingerprint, download page.
    The APK key is fixed (the old one is overwritten), so it goes only once the update itself is live; its runtime
    fingerprint follows it, so a phone bundle is never aimed at an APK that is not public yet."""
    def entry(key, path, cache=None):
        return (f"mightycode/{key}", path, CONTENT_TYPES[os.path.splitext(path)[1]], cache)
    plan = [entry(f"{version}/{name}", os.path.join(folder, name)) for name in names]
    plan.append(entry("latest.json", os.path.join(folder, "latest.json"), "no-cache"))
    if apk:
        plan.append(entry("android/MightyCode-android.apk", apk, "no-cache"))  # fixed key, so never cached long
        if fingerprint:
            plan.append(entry(PHONE_FINGERPRINT_KEY, fingerprint, "no-cache"))
    # The public bucket URL does not add index.html, so the page is also written at the folder key.
    page = os.path.join(folder, "index.html")
    plan += [entry("index.html", page, "no-cache"), ("mightycode/", page, CONTENT_TYPES[".html"], "no-cache")]
    return plan


def legacy_page():
    """The page left at the old download address: it sends the visitor on to the new one."""
    return (f'<!doctype html><html lang="ko"><head><meta charset="utf-8"><meta http-equiv="refresh" content="0; url={PUBLIC_BASE}/">'
            f'<title>Mighty Code</title></head><body><p>Mighty Code는 <a href="{PUBLIC_BASE}/">{PUBLIC_BASE}/</a>로 옮겼습니다. '
            f'Mighty Code moved to <a href="{PUBLIC_BASE}/">{PUBLIC_BASE}/</a>.</p></body></html>\n')


def legacy_plan(folder):
    """(bucket, key, file, content type, cache control) for the old address, after the new one is live: the same signed
    latest.json, so an app from before the rename updates, and the page that points on."""
    page = os.path.join(folder, "legacy-index.html")
    with open(page, "w", encoding="utf-8") as f:
        f.write(legacy_page())
    html = CONTENT_TYPES[".html"]
    return [(LEGACY_BUCKET, "mightyclaude/latest.json", os.path.join(folder, "latest.json"), CONTENT_TYPES[".json"], "no-cache"),
            (LEGACY_BUCKET, "mightyclaude/index.html", page, html, "no-cache"),
            (LEGACY_BUCKET, "mightyclaude/", page, html, "no-cache")]


def wrangler_command(key, path, content_type, cache, bucket=BUCKET):
    command = ["wrangler", "r2", "object", "put", f"{bucket}/{key}", "--file", path, "--content-type", content_type]
    if cache:
        command += ["--cache-control", cache]
    return command + ["--remote"]


def put_all(commands, again):
    """`wrangler r2 object put` each (bucket, key, file, content type, cache control) in order; stops at the first that
    fails three times. again: the command that starts over."""
    for index, (bucket, *entry) in enumerate(commands, 1):
        say(f"  [{index}/{len(commands)}] {bucket}/{entry[0]} ({entry[2]})")
        for attempt in (1, 2, 3):  # R2 answers an occasional 500 "internal error, try again"
            try:
                sh(wrangler_command(*entry, bucket=bucket))
                break
            except ReleaseError as error:
                if attempt == 3:
                    raise ReleaseError(f"{entry[0]} 세 번 실패 — 다시 `{again}` (처음부터 다시 올려도 됩니다)\n{error}")
                say(f"    다시 시도 ({attempt})")
                time.sleep(attempt * 5)


# ---------------------------------------------------------------- steps

def files_of(state):
    return state["data"].get("files", {})


def package_names(files):
    """The packages this release ships, in upload order: the five, then any optional one the run made."""
    return PACKAGES + [name for name in OPTIONAL_PACKAGES if name in files]


def has_packages(files):
    return set(PACKAGES) <= set(files) and set(files) <= set(PACKAGES + OPTIONAL_PACKAGES)


def open_pr(head):
    """The open PR whose branch is `head`: {"number", "headRefOid"}, or None."""
    found = json.loads(sh(["gh", "pr", "list", "--head", head, "--state", "open", "--json", "number,headRefOid"]) or "[]")
    return found[0] if found else None


def pr_checks(number):
    """A PR's checks (`gh pr checks --json`). gh lists only the newest run of each check (name, workflow, event) on the PR's
    head commit. A PR whose CI has not registered a check yet has none."""
    try:
        return json.loads(sh(["gh", "pr", "checks", str(number), "--json", "name,bucket,link,workflow,event"]) or "[]")
    except ReleaseError as error:
        if "no checks reported" in str(error):
            return []
        raise


def check_label(check):
    # A commit status (dependabot's) has no workflow.
    return " / ".join(part for part in (check.get("workflow"), check.get("name") or "?") if part)


def pr_checks_verdict(checks):
    """"pass", "pending" or "fail: <checks and links>" for a PR's checks (pr_checks). One failed check is a failure at once,
    while others still run. A cancelled check is the newest run of that check (gh lists no older one), so once nothing is left
    running it counts as a failure; while checks run it may still be a newer push's leftover. Skipped checks pass. A PR with no
    check yet, or a bucket gh may add later, is pending."""
    def listed(found):
        return "\n".join(check_label(c) + (f"  {c['link']}" if c.get("link") else "") for c in found)
    failed = [c for c in checks if c.get("bucket") == "fail"]
    if failed:
        return "fail: " + listed(failed)
    if not checks or any(c.get("bucket") not in ("pass", "skipping", "cancel") for c in checks):
        return "pending"
    cancelled = [c for c in checks if c.get("bucket") == "cancel"]
    if cancelled:
        return "fail: 취소됨 " + listed(cancelled)
    return "pass"


def unpushed_release_pr(version, ahead):
    """(ok, text, hint) for local main ahead of origin/main. It is fine only when main is the passing release PR's tip: the PR's
    commits fast-forwarded locally and not pushed, so `push` sends them with the release commit and main's CI runs once, on the
    release commit (GitHub runs a push's workflows only for the pushed head)."""
    branch = f"release/{version}"
    hint = f"{ahead}개 — 릴리스 PR({branch})의 검사를 끝내고 그 끝으로 main을 맞추거나, 먼저 push하세요"
    text = f"push 안 된 로컬 커밋 {ahead}개"
    try:
        sh(["git", "fetch", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}", "--quiet"])
    except ReleaseError:
        return False, f"{text}: origin에 {branch}가 없음", hint
    head = sh(["git", "rev-parse", "HEAD"])
    if sh(["git", "rev-parse", f"origin/{branch}"]) != head:
        return False, f"{text}: main 끝이 origin/{branch}와 다름", hint
    if not sh_ok(["git", "merge-base", "--is-ancestor", "origin/main", "HEAD"]):
        return False, f"{text}: origin/main에서 빨리 감기(fast-forward)가 아님", hint
    try:
        pr = open_pr(branch)
        checks = pr_checks(pr["number"]) if pr else []
    except (ReleaseError, ValueError) as error:
        return False, f"{text}: 릴리스 PR을 읽지 못함 ({str(error).splitlines()[0]})", hint
    if not pr:
        return False, f"{text}: {branch}의 열린 PR 없음", hint
    if pr.get("headRefOid") != head:
        return False, f"{text}: PR #{pr['number']}의 끝이 main 끝과 다름", hint
    verdict = pr_checks_verdict(checks)
    if verdict != "pass":
        return False, f"{text}: PR #{pr['number']} 검사가 아직 통과하지 않음 ({verdict.splitlines()[0]})", hint
    passed = sum(c.get("bucket") == "pass" for c in checks)
    skipped = len(checks) - passed
    return True, (f"{text} = 통과한 릴리스 PR #{pr['number']}({branch})의 끝, 검사 {passed}개 통과"
                  + (f"·{skipped}개 건너뜀" if skipped else "") + " — push 단계가 릴리스 커밋과 한 번에 올립니다"), ""


def step_check(state, a):
    version = state["version"]
    rows = []

    def item(ok, text, hint=""):
        rows.append(ok)
        say(f"  [{'v' if ok else ' '}] {text}" + (f" — {hint}" if hint and not ok else ""))

    say(f"릴리스 {version} 준비 확인")
    branch = sh(["git", "rev-parse", "--abbrev-ref", "HEAD"])
    item(branch == "main", f"main 브랜치 (지금 {branch})", "git switch main")
    item(sh(["git", "status", "--porcelain"]) == "", "작업 트리가 깨끗함", "커밋하거나 치워 두세요")
    sh(["git", "fetch", "origin", "main", "--quiet"], check=False)
    behind = sh(["git", "rev-list", "--count", "HEAD..origin/main"], check=False)
    item(behind == "0", "origin/main보다 뒤처지지 않음", "git pull --ff-only")
    ahead = sh(["git", "rev-list", "--count", "origin/main..HEAD"], check=False)
    if ahead == "0":
        item(True, "push 안 된 로컬 커밋 없음")
    else:
        item(*unpushed_release_pr(version, ahead))
    item(sh_ok(["gh", "auth", "status"]), "gh 로그인", "gh auth login")
    item(bool(shutil.which("wrangler")), "wrangler 설치됨 (로그인은 확인하지 않음 — upload 전에 wrangler login)", "npm i -g wrangler")
    try:
        import cryptography.hazmat.primitives.asymmetric.ed25519  # noqa: F401
        item(True, "python cryptography")
    except ImportError:
        item(False, "python cryptography", "pip install cryptography")
    key = a.sign_key or state["data"].get("signKey")
    if key:
        item(os.path.isfile(os.path.expanduser(key)), f"로컬 서명 키 경로 {key}", "--sign-key PATH (빼면 CI가 서명합니다)")
        if os.path.isfile(os.path.expanduser(key)):
            state["data"]["signKey"] = os.path.abspath(os.path.expanduser(key))
    else:
        item(sh_ok(["gh", "workflow", "view", MANIFEST_WORKFLOW]), f"CI 서명 워크플로 {MANIFEST_WORKFLOW} (기본 브랜치에 있어야 함)",
             "main에 .github/workflows/release-manifest.yml이 있어야 합니다")
    current = read_version_file()
    try:
        version_tuple(version)
        item(version_tuple(current) <= version_tuple(version), f"VERSION {current} → {version}")
    except ReleaseError as error:
        item(False, str(error))
    try:
        live = fetch_json(f"{PUBLIC_BASE}/latest.json").get("version", "")
        item(version_tuple(version) > version_tuple(live), f"공개 latest.json {live} < {version}")
    except ReleaseError as error:
        item(False, f"공개 latest.json 읽기 ({error})")
    for path in ensure_notes(version):
        say(f"  · 템플릿을 만들었습니다: {rel(path)}")
    for path in (notes_path(version), update_notes_path(version)):
        left = unfinished_notes(read_text(path))
        say(f"  · {rel(path)}" + (f" — 아직 채울 곳: {', '.join(sorted(set(left)))[:120]}" if left else " 준비됨"))
    if all(rows):
        mark_done(state, "check")
        say("확인 완료. 다음: release.py version --summary \"…\"")
    else:
        save_state(state)
        raise ReleaseError("확인하지 못한 항목이 있습니다")


def write_tauri_version(version):
    """The Rust + Tauri app's version follows VERSION (W9 plan D12): src-tauri/Cargo.toml's [package] version and the `mightycode`
    entry of Cargo.lock, each only when the file exists (from the 0.5 merge on), line endings kept. The paths changed."""
    changed = []
    for name, pattern in (("native/tauri/src-tauri/Cargo.toml", rb'(?m)^(version = )"[^"]*"'),
                          ("native/tauri/Cargo.lock", rb'(?m)^(name = "mightycode"\r?\nversion = )"[^"]*"')):
        path = os.path.join(ROOT, *name.split("/"))
        if not os.path.exists(path):
            continue
        with open(path, "rb") as f:
            data = f.read()
        updated, count = re.subn(pattern, lambda m: m.group(1) + b'"' + version.encode("ascii") + b'"', data, count=1)
        if count != 1:
            raise ReleaseError(f"{name}에서 버전 줄을 찾지 못했습니다")
        if updated != data:
            with open(path, "wb") as f:
                f.write(updated)
            changed.append(name)
    return changed


def step_version(state, a):
    version = state["version"]
    if sh(["git", "rev-parse", "--abbrev-ref", "HEAD"]) != "main":
        raise ReleaseError("main 브랜치에서 실행하세요")
    subject = sh(["git", "log", "-1", "--format=%s"])
    if read_version_file() == version and subject.startswith(f"(release) {version}:"):
        say(f"이미 릴리스 커밋이 있습니다: {subject}")
    else:
        if not a.summary:
            raise ReleaseError("--summary \"한 줄 요약\"이 필요합니다")
        if sh(["git", "status", "--porcelain"]) != "":
            raise ReleaseError("작업 트리가 깨끗하지 않습니다")
        path = os.path.join(ROOT, "VERSION")
        with open(path, "rb") as f:
            newline = "\r\n" if f.read().endswith(b"\r\n") else "\n"
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(version + newline)
        tauri = write_tauri_version(version)
        message = ["-m", f"(release) {version}: {a.summary}"] + (["-m", f"Co-Authored-By: {a.co_author}"] if a.co_author else [])
        sh(["git", "add", "VERSION"] + tauri)
        sh(["git", "commit", "--quiet"] + message)
        say(f"릴리스 커밋을 만들었습니다: (release) {version}: {a.summary}")
    state["data"]["commit"] = sh(["git", "rev-parse", "HEAD"])
    ensure_notes(version)
    mark_done(state, "version")
    say("다음 (올리기): release.py push --yes   (= git push origin main, 아직 올리지 않은 병합 커밋도 함께)")


def step_push(state, a):
    commit = state["data"]["commit"]
    sh(["git", "fetch", "origin", "main", "--quiet"], check=False)
    if sh_ok(["git", "merge-base", "--is-ancestor", commit, "origin/main"]):
        say("origin/main에 이미 릴리스 커밋이 있습니다")
    else:
        # One push for the merged release PR and the release commit: GitHub runs a push's workflows only for the pushed head,
        # so main's CI runs once, on the release commit, instead of first on the merge (the PR already tested that tree)
        # while the release commit's macOS jobs wait behind it on the one self-hosted Mac runner.
        count = sh(["git", "rev-list", "--count", "origin/main..HEAD"], check=False) or "?"
        what = "릴리스 커밋" if count == "1" else "병합한 릴리스 PR 커밋과 릴리스 커밋"
        if not a.yes:
            say(f"올리려면: release.py push --yes   (git push origin main 을 실행합니다 — 커밋 {count}개: {what})")
            raise ReleaseError("--yes 없이 push하지 않습니다")
        say(f"git push origin main … (커밋 {count}개: {what}을 한 번에 올려 main CI는 릴리스 커밋에서 한 번만 돕니다)")
        sh(["git", "push", "origin", "main"], capture=False)
    mark_done(state, "push")
    say("다음: release.py ci")


def find_run(workflow, commit):
    # The commit's push run, or a run started by hand on main for the same commit (a push run GitHub left queued, as
    # 0.4.57's fd01f1d3 runs were): the newest of them.
    runs = []
    for event in ("push", "workflow_dispatch"):
        found = json.loads(sh(["gh", "run", "list", "--commit", commit, "--workflow", workflow, "--event", event,
                               "--json", "databaseId,status,conclusion,url,headBranch,createdAt,attempt", "--limit", "20"]) or "[]")
        runs += [r for r in found if (event == "push" or r.get("headBranch") == "main") and r.get("conclusion") != "cancelled"]
    runs.sort(key=lambda r: (r.get("headBranch") == "main", r.get("createdAt", "")), reverse=True)
    return runs[0] if runs else None


def build_skipped(run_id):
    """Whether a completed run skipped every build job: its `changes` job found only the other platform's files changed
    (scripts/ci-changes.sh), so it made no package."""
    jobs = json.loads(sh(["gh", "run", "view", str(run_id), "--json", "jobs"]) or "{}").get("jobs", [])
    builds = [j for j in jobs if j.get("name") != "changes"]
    return bool(builds) and all(j.get("conclusion") == "skipped" for j in builds)


# GitHub's annotations on a job that never got a hosted runner (0.7.4's notarize-macos on macos-latest, MC-272): the job
# is cancelled after about 15 minutes in the queue and runs no step. Matched lower-case.
NO_RUNNER_MARKS = ("was not acquired by runner", "due to capacity constraints")
# A job a newer run of the same concurrency group cancelled: GitHub may also leave the capacity notice on it, but it is no
# runner shortage.
PREEMPTED_MARK = "higher priority waiting request"
JOB_OK = {"success", "skipped", "neutral"}


def classify_jobs(jobs, annotations):
    """Split a completed run's jobs (`gh run view --json jobs`) that did not succeed into
    {"failed": [names], "no_runner": [names]}. no_runner: cancelled or failed without running a step, with an annotation
    saying no hosted runner took it. annotations(job_id) gives the job's check-run annotations; it is asked only for
    those jobs."""
    failed, no_runner = [], []
    for job in jobs:
        conclusion = job.get("conclusion") or ""
        if job.get("status") not in (None, "completed") or conclusion in JOB_OK:
            continue
        ran = any(s.get("conclusion") not in (None, "", "skipped") for s in job.get("steps") or [])
        messages = [] if ran or conclusion not in ("cancelled", "failure") else \
            [str(n.get("message", "")).lower() for n in annotations(job.get("databaseId")) or []]
        preempted = any(PREEMPTED_MARK in m for m in messages)
        if not preempted and any(mark in m for m in messages for mark in NO_RUNNER_MARKS):
            no_runner.append(job.get("name", "?"))
        else:
            failed.append(job.get("name", "?"))
    return {"failed": failed, "no_runner": no_runner}


def job_annotations(job_id):
    """A job's check-run annotations; none when they cannot be read (the job then counts as a real failure)."""
    try:
        return json.loads(sh(["gh", "api", f"repos/{REPO}/check-runs/{job_id}/annotations"]) or "[]")
    except (ReleaseError, ValueError):
        return []


def run_failures(run_id):
    jobs = json.loads(sh(["gh", "run", "view", str(run_id), "--json", "jobs"]) or "{}").get("jobs", [])
    return classify_jobs(jobs, job_annotations)


def step_ci(state, a):
    version, commit = state["version"], a.commit or state["data"].get("buildCommit") or state["data"]["commit"]
    commit = sh(["git", "rev-parse", commit])
    sh(["git", "fetch", "origin", "main", "--quiet"], check=False)
    if not sh_ok(["git", "merge-base", "--is-ancestor", commit, "origin/main"]):
        raise ReleaseError(f"{commit[:8]}이(가) origin/main에 없습니다 — 먼저 main에 push하세요 (main의 CI만 릴리스에 씁니다)")
    if commit != state["data"]["commit"]:
        # A CI fix after the release commit (as 0.4.47 shipped from 73879aeb): same VERSION, on top of the release commit.
        if not sh_ok(["git", "merge-base", "--is-ancestor", state["data"]["commit"], commit]):
            raise ReleaseError(f"{commit[:8]}은(는) 릴리스 커밋 뒤의 커밋이 아닙니다")
        if sh(["git", "show", f"{commit}:VERSION"]).strip() != version:
            raise ReleaseError(f"{commit[:8]}의 VERSION이 {version}이 아닙니다")
    build = int(sh(["git", "rev-list", "--count", commit]))
    say(f"빌드 커밋 {commit[:8]} (Mac build {build})의 CI를 기다립니다")
    deadline = time.time() + a.timeout_min * 60
    seen = {}
    dispatched = {}  # workflow name -> when release.py asked for its full run (runs made before it do not count)
    rerun = {}  # workflow name -> (run id, attempt) rerun once because no hosted runner took some of its jobs
    failures = {}
    while True:
        runs = {name: find_run(workflow, commit) for name, workflow in WORKFLOWS.items()}
        for name, since in dispatched.items():
            if runs[name] and runs[name].get("createdAt", "") < since:
                runs[name] = None
        for name, (run_id, attempt) in rerun.items():
            # Until GitHub starts the new attempt the list still shows the old, completed one.
            if runs[name] and runs[name]["databaseId"] == run_id and runs[name].get("attempt", 1) <= attempt:
                runs[name] = dict(runs[name], status="재실행 대기")
        for name, run in runs.items():
            status = (run or {}).get("status", "아직 없음")
            if seen.get(name) != status:
                say(f"  {name}: {status}" + (f"  {run['url']}" if run else ""))
                seen[name] = status
        if all(r and r["status"] == "completed" for r in runs.values()):
            # A push run that skipped this platform (only the other one's files changed) made no package: a full run
            # started by hand on main builds it, when the build commit is main's head (a dispatch builds main's head).
            skipped = [name for name, r in runs.items() if r["conclusion"] == "success" and name not in dispatched and build_skipped(r["databaseId"])]
            if not skipped:
                failures = {name: run_failures(r["databaseId"]) for name, r in runs.items() if r["conclusion"] != "success"}
                stalled = {name: f["no_runner"] for name, f in failures.items() if f["no_runner"] and not f["failed"]}
                if not stalled or len(stalled) < len(failures):
                    break
                listed = "; ".join(f"{name}: {', '.join(jobs)}" for name, jobs in stalled.items())
                again = [name for name in stalled if name in rerun]
                if again:
                    raise ReleaseError(f"GitHub 러너 부족 — 다시 돌린 뒤에도 GitHub 호스트 러너가 잡을 받지 않았습니다({listed}). "
                                       "코드 실패가 아닙니다. 나중에 다시 `release.py ci`"
                                       + "".join(f"\n  {name}: gh run rerun {runs[name]['databaseId']} --failed" for name in again))
                say(f"  GitHub 러너 부족 — 러너가 받지 않아 취소된 잡(코드 실패 아님): {listed}. 한 번 다시 돌립니다")
                for name in stalled:
                    run = runs[name]
                    sh(["gh", "run", "rerun", str(run["databaseId"]), "--failed"])
                    rerun[name] = (run["databaseId"], run.get("attempt", 1))
                    seen.pop(name, None)
                continue
            if sh(["git", "rev-parse", "origin/main"]) != commit:
                raise ReleaseError(f"{', '.join(skipped)} CI가 {commit[:8]}의 빌드를 건너뛰었습니다(다른 플랫폼 파일만 바뀜). "
                                   "main의 마지막 커밋으로 `release.py ci --commit <sha>`를 하면 그 커밋의 전체 실행을 시작합니다")
            for name in skipped:
                since = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - 5))
                sh(["gh", "workflow", "run", WORKFLOWS[name], "--ref", "main", "-f", "full=true"])
                dispatched[name] = since
                seen.pop(name, None)
                say(f"  {name}: 이 커밋의 푸시 실행이 빌드를 건너뛰어 전체 실행을 시작했습니다")
            continue
        if time.time() > deadline:
            raise ReleaseError("CI가 시간 안에 끝나지 않았습니다. 나중에 다시 `release.py ci`")
        time.sleep(a.poll_sec)
    failed = [f"{name}: {r['conclusion']} {r['url']}  (로그: gh run view {r['databaseId']} --log-failed)"
              for name, r in runs.items() if r["conclusion"] != "success"]
    if failed:
        no_runner = [f"{name}: {', '.join(f['no_runner'])}" for name, f in failures.items() if f["no_runner"]]
        raise ReleaseError("CI 실패 — 고친 커밋을 main에 올린 뒤 `release.py ci --commit <sha>`:\n  " + "\n  ".join(failed)
                           + ("\n러너가 받지 않아 취소된 잡(GitHub 러너 부족, 코드 실패 아님):\n  " + "\n  ".join(no_runner) if no_runner else ""))
    new = {"buildCommit": commit, "build": build, "runs": {n: r["databaseId"] for n, r in runs.items()}}
    changed = any(state["data"].get(k) != v for k, v in new.items())
    state["data"].update(new)
    mark_done(state, "ci", changed)
    say("CI 성공. 다음: release.py download")


def read_sha256_file(path):
    with open(path, encoding="ascii") as f:
        return f.read().split()[0].lower()


# The browser engine 0.4.x bundled (CEF and its bridge). 0.5 has no in-app browser (web pages open in the default browser), so a zip
# that still holds one is a stale build.
MAC_ENGINE = ("MightyCode.app/Contents/Frameworks/Chromium Embedded Framework.framework/", "MightyCode.app/Contents/Frameworks/MightyCEFBridge.dylib")


def check_mac_package(path, version):
    """A Mac zip a release can ship: this version, the update channel's key and address, and no browser engine. Which app it
    holds is reported too (Info.plist's MightyEngine: `tauri` for the Rust build of 0.5, none for the Swift app)."""
    import plistlib, zipfile
    try:
        with zipfile.ZipFile(path) as z:
            info = plistlib.loads(z.read("MightyCode.app/Contents/Info.plist"))
            engine = any(n.startswith(MAC_ENGINE) for n in z.namelist())  # str.startswith takes the tuple
    except (OSError, KeyError, zipfile.BadZipFile, plistlib.InvalidFileException) as e:
        raise ReleaseError(f"Mac zip을 읽지 못했습니다: {e}")
    problems = []
    if info.get("CFBundleShortVersionString") != version:
        problems.append(f"버전 {info.get('CFBundleShortVersionString')!r} (기대 {version})")
    if info.get("MightyUpdatePublicKey") != PUBLIC_KEY:
        problems.append("업데이트 공개 키가 없거나 다름 (이 앱은 업데이트를 확인하지 못함)")
    if info.get("MightyUpdateManifestURL") != f"{PUBLIC_BASE}/latest.json":
        problems.append("업데이트 주소가 없거나 다름")
    if engine:
        problems.append("브라우저 엔진(Chromium Embedded Framework)이 들어 있음: 0.5에는 앱 안 브라우저가 없으니 예전 빌드")
    if problems:
        raise ReleaseError("Mac zip을 릴리스할 수 없습니다: " + "; ".join(problems)
                           + " — main push의 native-macos.yml 빌드인지 확인하세요")
    say("  Mac zip: 버전·업데이트 키·주소 확인, 브라우저 엔진 없음"
        + f" (앱: {'Rust (MightyEngine ' + info['MightyEngine'] + ')' if info.get('MightyEngine') else 'Swift'})")


def step_download(state, a):
    folder, runs = release_dir(state["version"]), state["data"]["runs"]
    sources = state["data"].setdefault("sources", {})  # artifact -> the run its files came from
    for artifact, (workflow, names) in ARTIFACTS.items():
        have = all(os.path.exists(os.path.join(folder, n)) for n in names)
        if have and sources.get(artifact) == runs[workflow] and not a.redownload:
            say(f"  {artifact}: 이미 있음 (실행 {runs[workflow]})")
            continue
        sources.pop(artifact, None)
        temp = os.path.join(folder, "_download", artifact)
        shutil.rmtree(temp, ignore_errors=True)
        say(f"  {artifact} 내려받는 중 …")
        sh(["gh", "run", "download", str(runs[workflow]), "-n", artifact, "-D", temp])
        for name in names:
            source = os.path.join(temp, name)
            if not os.path.exists(source):
                raise ReleaseError(f"{artifact}에 {name}이(가) 없습니다")
            os.replace(source, os.path.join(folder, name))
        for name in OPTIONAL_ARTIFACT_FILES.get(artifact, []):
            source, target = os.path.join(temp, name), os.path.join(folder, name)
            if os.path.exists(source):
                os.replace(source, target)
            elif os.path.exists(target):
                os.remove(target)  # left from another run; this run made none
        sources[artifact] = runs[workflow]
        save_state(state)
    shutil.rmtree(os.path.join(folder, "_download"), ignore_errors=True)
    files = {}
    for name in PACKAGES + [n for n in OPTIONAL_PACKAGES if os.path.exists(os.path.join(folder, n))]:
        path = os.path.join(folder, name)
        files[name] = {"sha256": digest(path), "size": os.path.getsize(path)}
        compared = os.path.exists(path + ".sha256")
        if compared and read_sha256_file(path + ".sha256") != files[name]["sha256"]:
            raise ReleaseError(f"{name}의 sha256이 .sha256 파일과 다릅니다")
        say(f"  {name:<38} {files[name]['size']:>13,} B  {files[name]['sha256'][:16]}…" + ("  (.sha256 일치)" if compared else ""))
        check_upload_size(path)
    check_mac_package(os.path.join(folder, "MightyCode-macos.zip"), state["version"])
    state["data"]["files"] = files
    mark_done(state, "download")
    say("다음: release.py manifest [--apk PATH]")


def dispatch_and_wait(workflow, command, token, a, again):
    """Run `gh workflow run` (command) and wait for the run on main whose name carries [token]; the completed run.
    again: the command to run when it takes too long."""
    sh(command)
    deadline = time.time() + a.timeout_min * 60
    seen = None
    while True:
        # Filtered here, not with --event/--branch: GitHub's filtered run list can miss a new run for most of an hour (0.6.9).
        runs = json.loads(sh(["gh", "run", "list", "--workflow", workflow,
                              "--json", "databaseId,displayTitle,status,conclusion,url,createdAt,headBranch,headSha",
                              "--limit", "20"]) or "[]")
        mine = [r for r in runs if r.get("headBranch") == "main" and f"[{token}]" in r.get("displayTitle", "")]
        if len(mine) > 1:
            raise ReleaseError(f"요청 {token}의 실행이 {len(mine)}개입니다: " + ", ".join(str(r["databaseId"]) for r in mine))
        run = mine[0] if mine else None
        status = (run or {}).get("status", "아직 없음")
        if status != seen:
            say(f"  {workflow}: {status}" + (f"  {run['url']}" if run else ""))
            seen = status
        if run and run["status"] == "completed":
            return run
        if time.time() > deadline:
            raise ReleaseError(f"{workflow} 실행이 시간 안에 끝나지 않았습니다 (요청 {token}). 다시 `{again}`")
        time.sleep(min(a.poll_sec, 15))


def download_artifact(run, artifact, target):
    """The run's artifact into an emptied folder."""
    shutil.rmtree(target, ignore_errors=True)
    sh(["gh", "run", "download", str(run["databaseId"]), "-n", artifact, "-D", target])


def ci_manifest(state, a, notes):
    """Dispatch release-manifest.yml for this release, wait for it, and put its latest.json(+unsigned) in the release folder."""
    version, folder, data = state["version"], release_dir(state["version"]), state["data"]
    token = f"{version}-{os.urandom(4).hex()}"  # the run name carries it, so the run found is this dispatch's
    # No build input: the workflow counts it from the runs' commit, and the signed payload must match data["build"].
    inputs = {"version": version, "macos_run": str(data["runs"]["macos"]),
              "windows_run": str(data["runs"]["windows"]), "notes_b64": base64.b64encode(notes.encode("utf-8")).decode("ascii"),
              "request": token}
    command = ["gh", "workflow", "run", MANIFEST_WORKFLOW, "--ref", "main"]
    for name, value in inputs.items():
        command += ["-f", f"{name}={value}"]
    shown = [f"notes_b64=<update-notes.md, base64 {len(inputs['notes_b64'])}자>" if c.startswith("notes_b64=") else c for c in command]
    say("CI가 release 환경의 시크릿 키로 latest.json에 서명합니다 (아무것도 내보내지 않음):")
    say("  " + " ".join(shown))
    for name in ("latest.json", "latest.unsigned.json"):  # never verify a manifest left from an earlier run
        if os.path.exists(os.path.join(folder, name)):
            os.remove(os.path.join(folder, name))
    run = dispatch_and_wait(MANIFEST_WORKFLOW, command, token, a, "release.py manifest")
    data["manifestRun"], data["manifestRunSha"] = run["databaseId"], run.get("headSha")
    save_state(state)
    if run["conclusion"] != "success":
        raise ReleaseError(f"{MANIFEST_WORKFLOW}: {run['conclusion']} {run['url']}  (로그: gh run view {run['databaseId']} --log-failed)")
    temp = os.path.join(folder, "_download", MANIFEST_ARTIFACT)
    download_artifact(run, MANIFEST_ARTIFACT, temp)
    for name in ("latest.json", "latest.unsigned.json"):
        if not os.path.exists(os.path.join(temp, name)):
            raise ReleaseError(f"{MANIFEST_ARTIFACT}에 {name}이(가) 없습니다")
        os.replace(os.path.join(temp, name), os.path.join(folder, name))
    shutil.rmtree(os.path.join(folder, "_download"), ignore_errors=True)


def step_manifest(state, a):
    version, folder, data = state["version"], release_dir(state["version"]), state["data"]
    key = a.sign_key or data.get("signKey")  # a local key file is the alternative; without one CI signs
    if key and not os.path.isfile(os.path.expanduser(key)):
        raise ReleaseError(f"서명 키 파일이 없습니다: {key} (CI가 서명하게 하려면 --sign-key 없이, state.json의 signKey를 지우세요)")
    short = read_text(update_notes_path(version)) if os.path.exists(update_notes_path(version)) else ""
    if not short.strip() or unfinished_notes(short):
        raise ReleaseError(f"{rel(update_notes_path(version))}을(를) 먼저 채우세요 (앱의 업데이트 안내)")
    if not files_of(state):
        raise ReleaseError("받은 패키지 기록이 없습니다. release.py download")
    for name, info in files_of(state).items():
        if digest(os.path.join(folder, name)) != info["sha256"]:
            raise ReleaseError(f"{name}이(가) download 뒤에 바뀌었습니다. release.py download --redownload")
    if a.apk:
        if not os.path.isfile(a.apk):
            raise ReleaseError(f"APK가 없습니다: {a.apk}")
        check_upload_size(a.apk)
        apk_version = a.apk_version or version
        copy = os.path.join(folder, f"MightyCode-{apk_version}.apk")
        if os.path.abspath(a.apk) != os.path.abspath(copy):
            shutil.copyfile(a.apk, copy)
        data["apk"] = {"version": apk_version, "path": copy, "sha256": digest(copy), "size": os.path.getsize(copy)}
        say(f"  APK {apk_version}: {data['apk']['size']:,} B")
        # Phone bundles go to this APK's runtime from now on, so it must be the runtime of mobile/ as it is here.
        runtime = phone_fingerprint()
        if not apk_has_runtime(copy, runtime):
            raise ReleaseError(f"APK에 지금 mobile/의 런타임 지문({runtime})이 없습니다 — 이 트리에서 만든 APK인지 확인하세요")
        path = write_phone_fingerprint(folder, apk_version, runtime)
        data["apk"].update(runtime=runtime, fingerprint=path, fingerprintSha256=digest(path))
        say(f"  런타임 지문 {runtime} → {rel(path)}")
    elif a.no_apk:
        data.pop("apk", None)
    if "apk" not in data:
        say("  APK 없음 — 폰 APK는 그대로 둡니다")
    out = os.path.join(folder, "latest.json")
    if key:
        make_manifest(version, data["build"], folder, os.path.expanduser(key), update_notes_path(version), out)
    else:
        ci_manifest(state, a, short)
    with open(out, encoding="utf-8") as f:
        payload = verify_envelope(json.load(f), version, data["build"], folder, public_key=PUBLIC_KEY)
    if not key and payload.get("notes") != short.strip():
        raise ReleaseError(f"CI가 서명한 notes가 {rel(update_notes_path(version))}과(와) 다릅니다")
    say(f"  latest.json 서명·버전·build {payload['build']}·3개 패키지의 url/sha256/size 확인")
    data["date"] = datetime.date.today().isoformat()
    if "apk" not in data:
        try:
            data["previousApk"] = page_apk_version(fetch(f"{PUBLIC_BASE}/").decode("utf-8"))
        except ReleaseError as error:
            say(f"  (공개 페이지에서 이전 APK 버전을 읽지 못했습니다: {error})")
    # The template keeps its {{…}} tokens; the body is rendered again from the state each time.
    filled = render_notes(state)
    say(f"  {rel(rendered_notes_path(version))}: 날짜·build·SHA-256·크기를 채운 릴리스 본문")
    left = unfinished_notes(filled)
    if left:
        say(f"  ※ 릴리스 노트에 아직 채울 곳: {', '.join(sorted(set(left)))} (github 단계 전에)")
    mark_done(state, "manifest")
    say("다음: release.py page")


def step_page(state, a):
    version, folder = state["version"], release_dir(state["version"])
    live = fetch(f"{PUBLIC_BASE}/").decode("utf-8")
    apk = state["data"].get("apk")
    if page_version(live) == version and os.path.exists(os.path.join(folder, "index.html")):
        say("공개 페이지가 이미 이 버전입니다 — 만들어 둔 index.html을 그대로 씁니다")
    else:
        # Without a new APK the phone download keeps the version the live page names.
        apk_version = apk["version"] if apk else page_apk_version(live)
        if not apk_version:
            raise ReleaseError("공개 페이지에서 Android APK 버전을 찾지 못했습니다 (--apk로 새 APK를 주세요)")
        page = render_page(version, apk_version, "MightyCode-macos.dmg" in files_of(state))
        for href in re.findall(rf'href="{re.escape(version)}/([^"]+)"', page):
            if href not in package_names(files_of(state)):
                raise ReleaseError(f"페이지가 올리지 않는 파일을 가리킵니다: {version}/{href}")
        with open(os.path.join(folder, "index.html"), "w", encoding="utf-8", newline="") as f:
            f.write(page)
        shown = re.sub(r"data:image/png;base64,[A-Za-z0-9+/=]+", "data:image/png;base64,…", page)
        say(f"내려받기 페이지 {page_version(live) or '?'} → {version} (scripts/download-page에서):")
        for line in difflib.unified_diff(live.splitlines(), shown.splitlines(), "공개 페이지", "release/" + version + "/index.html", lineterm="", n=0):
            say("  " + line)
    mark_done(state, "page")
    say("다음: release.py upload --dry-run  →  release.py upload --yes")


def step_upload(state, a):
    version, folder, data = state["version"], release_dir(state["version"]), state["data"]
    apk = data.get("apk")
    files = files_of(state)
    plan = upload_plan(version, folder, apk and apk["path"], package_names(files), apk and apk.get("fingerprint"))
    # Nothing goes up unless every file is the one recorded, and the manifest still matches them and the public key.
    if not has_packages(files):
        raise ReleaseError("받은 패키지 기록이 없거나 모자랍니다. release.py download")
    check_recorded(state, [path for _, path, *_ in plan])
    for _, path, *_ in plan:
        check_upload_size(path)
    with open(os.path.join(folder, "latest.json"), encoding="utf-8") as f:
        local = json.load(f)
    payload = verify_envelope(local, version, data["build"], folder)
    try:
        live = fetch_json(f"{PUBLIC_BASE}/latest.json")
        live_version = live.get("version", "0.0.0")
        if version_tuple(live_version) > version_tuple(version):
            raise ReleaseError(f"공개 latest.json이 더 새 버전({live_version})입니다")
        if live_version == version:
            def sums(p):
                return [(p.get("macos") or {}).get("sha256")] + [w.get("sha256") for _, w in sorted((p.get("windows") or {}).items())]
            if sums(envelope_payload(live)) != sums(payload) and not a.force_overwrite_live:
                raise ReleaseError(f"공개 latest.json이 이미 {version}인데 다른 패키지를 가리킵니다 — 덮어쓰려면 --force-overwrite-live")
            say(f"  공개 latest.json이 이미 {version}입니다 (다시 올리기)")
    except FetchError as error:
        if not a.allow_unreadable_live:
            raise ReleaseError(f"공개 latest.json을 확인할 수 없어 멈춥니다 (버전 되돌림 방지): {error}\n"
                               "  그래도 올리려면 --allow-unreadable-live")
        say(f"  (공개 latest.json을 읽지 못했지만 --allow-unreadable-live: {error})")
    # The old address comes last, once the new one is live.
    commands = [(BUCKET, *entry) for entry in plan] + legacy_plan(folder)
    if a.dry_run or not a.yes:
        say(f"올릴 순서 ({len(commands)}개, 아무것도 보내지 않음):")
        for bucket, *entry in commands:
            say("  " + " ".join(f'"{p}"' if " " in p else p for p in wrangler_command(*entry, bucket=bucket)))
        if not a.dry_run:
            raise ReleaseError("올리려면 --yes (wrangler가 로그인되어 있어야 합니다)")
        return
    put_all(commands, "release.py upload --yes")
    mark_done(state, "upload")
    say("올리기 완료. 다음: release.py github --yes")


def release_assets(state):
    folder = release_dir(state["version"])
    assets = [os.path.join(folder, n) for n in package_names(files_of(state))]
    if state["data"].get("apk"):
        assets.append(state["data"]["apk"]["path"])
    return assets


def recorded_sums(state):
    """file path -> the sha256 the release recorded for it (packages from download, APK from manifest)."""
    folder, data = release_dir(state["version"]), state["data"]
    sums = {os.path.join(folder, name): info["sha256"] for name, info in files_of(state).items()}
    if data.get("apk"):
        sums[data["apk"]["path"]] = data["apk"]["sha256"]
        if data["apk"].get("fingerprint"):
            sums[data["apk"]["fingerprint"]] = data["apk"]["fingerprintSha256"]
    return sums


def check_recorded(state, paths):
    sums = recorded_sums(state)
    for path in paths:
        if not os.path.exists(path):
            raise ReleaseError(f"{path}이(가) 없습니다")
        if path in sums and digest(path) != sums[path]:
            raise ReleaseError(f"{os.path.basename(path)}이(가) 기록된 sha256과 다릅니다 (download/manifest 뒤에 바뀜)")


def step_github(state, a):
    version, tag = state["version"], f"v{state['version']}"
    if not has_packages(files_of(state)):
        raise ReleaseError("받은 패키지 기록이 없거나 모자랍니다. release.py download")
    notes = render_notes(state)
    left = unfinished_notes(notes)
    if left:
        raise ReleaseError(f"{rel(notes_path(version))}에 채울 곳이 남았습니다: {', '.join(sorted(set(left)))}")
    apk = state["data"].get("apk")
    header = notes.splitlines()[0]
    if apk and f"Android {apk['version']}" not in header:
        raise ReleaseError(f"노트 첫 줄이 Android {apk['version']}을(를) 말하지 않습니다: {header}")
    if not apk and f"Android {version}" in header:
        raise ReleaseError(f"APK를 넣지 않았는데 노트 첫 줄이 Android {version}입니다: {header}")
    assets = release_assets(state)
    check_recorded(state, assets)
    try:
        existing = json.loads(sh(["gh", "release", "view", tag, "--json", "isDraft,assets"]))
    except (ReleaseError, ValueError):
        existing = None
    commands = []
    if existing is None:
        # A draft first, so the release is never public without its files; published once all are attached.
        commands.append(["gh", "release", "create", tag, "--draft", "--target", state["data"]["buildCommit"],
                         "--title", f"Mighty Code {version}", "--notes-file", rendered_notes_path(version)] + assets)
    else:
        names = {x["name"] for x in existing.get("assets", [])}
        missing = [p for p in assets if os.path.basename(p) not in names]
        say(f"GitHub 릴리스 {tag}이(가) 이미 있습니다" + (" (초안)" if existing.get("isDraft") else "")
            + (f" — 빠진 첨부 {len(missing)}개" if missing else " — 첨부 모두 있음"))
        if missing:
            commands.append(["gh", "release", "upload", tag] + missing)
    if existing is None or existing.get("isDraft"):
        commands.append(["gh", "release", "edit", tag, "--draft=false", "--latest"])
    if commands and not a.yes:
        for command in commands:
            say("할 명령: " + " ".join(command))
        raise ReleaseError("하려면 --yes")
    for command in commands:
        sh(command, capture=False)
    mark_done(state, "github")
    say("다음: release.py verify")


def step_verify(state, a):
    version, folder, data = state["version"], release_dir(state["version"]), state["data"]
    problems = []
    for base in (PUBLIC_BASE, LEGACY_BASE):
        try:
            verify_envelope(fetch_json(f"{base}/latest.json"), version, data["build"], folder)
            say(f"  [v] 공개 latest.json {version}, 서명 확인 ({base})")
        except ReleaseError as error:
            problems.append(str(error))
    checks = [(f"{PUBLIC_BASE}/{version}/{n}", info["size"]) for n, info in files_of(state).items()]
    if data.get("apk"):
        checks.append((f"{PUBLIC_BASE}/android/MightyCode-android.apk", data["apk"]["size"]))
    for url, size in checks:
        try:
            got = head_size(url)
        except FetchError as error:
            say(f"  [ ] {url}  읽지 못함")
            problems.append(str(error))
            continue
        say(f"  [{'v' if got == size else ' '}] {url}  {got:,} B")
        if got != size:
            problems.append(f"{url} 크기 {got} ≠ {size}")
    runtime = (data.get("apk") or {}).get("runtime")
    if runtime:
        url = f"{PUBLIC_BASE}/{PHONE_FINGERPRINT_KEY}"
        try:
            live = fetch_json(url).get("runtimeVersion")
        except (FetchError, AttributeError) as error:
            live = None
            problems.append(str(error))
        say(f"  [{'v' if live == runtime else ' '}] {url}  {live}")
        if live != runtime:
            problems.append(f"공개 런타임 지문 {live} ≠ {runtime}")
    try:
        page = fetch(f"{PUBLIC_BASE}/").decode("utf-8")
        ok = page_version(page) == version and f'href="{version}/' in page
    except FetchError as error:
        page, ok = None, False
        problems.append(str(error))
    say(f"  [{'v' if ok else ' '}] 내려받기 페이지 버전 {version}")
    if page is not None and not ok:
        problems.append("내려받기 페이지가 새 버전이 아닙니다")
    try:
        release = json.loads(sh(["gh", "release", "view", f"v{version}", "--json", "assets,isDraft"]))
        names = {x["name"] for x in release["assets"]}
        missing = [os.path.basename(p) for p in release_assets(state) if os.path.basename(p) not in names]
        say(f"  [{' ' if missing or release.get('isDraft') else 'v'}] GitHub 릴리스 v{version} 첨부 {len(names)}개")
        if missing:
            problems.append("GitHub 릴리스에 없는 첨부: " + ", ".join(missing))
        if release.get("isDraft"):
            problems.append("GitHub 릴리스가 아직 초안입니다")
    except (ReleaseError, ValueError, KeyError) as error:
        say(f"  [ ] GitHub 릴리스 v{version}")
        problems.append(f"GitHub 릴리스를 읽지 못했습니다: {error}")
    if problems:
        raise ReleaseError("확인 실패:\n  " + "\n  ".join(problems))
    mark_done(state, "verify")
    emit_release_done(version)
    say(f"릴리스 {version} 끝. 같은 macOS 실행의 MightyCode-macos-help-shots로 도움말도 갱신하세요. "
        "node scripts/help/build.mjs --shots <폴더> → scripts/help/upload.sh --dry-run → scripts/help/upload.sh")


def takes_events(mighty):
    """MC-587: whether the installed `mighty` hands `event` to the app. An old script does not know the word: it opens Mighty Code with
    the command as a request and exits 0, so it is read, never run to find out. A program (mighty.exe) says itself what it cannot do."""
    try:
        with open(mighty, "rb") as file:
            text = file.read(65536).decode("utf-8", "replace")
    except OSError:
        return False
    if not text.startswith("#!"):
        return True
    words = re.search(r'^case "\$1" in ([^)\n]*)\)', text, re.M)
    return "# Mighty Code:" in text and words is not None and "event" in words.group(1).split("|")


def emit_release_done(version):
    """MC-66: tells this computer's Mighty Code the release is out (`mighty event emit release.done`), so a bot listening for it
    (the 릴리스 뒤 점검 template) goes on. Nothing happens when the command or the app is missing. Sent only when the app's own answer
    says so ({"event": "release.done", "fired": n}); a failure never fails the release."""
    mighty = shutil.which("mighty")
    if not mighty:
        return
    if not takes_events(mighty):
        say(f"  release.done 이벤트를 보내지 않았습니다: {mighty}가 event 명령을 모릅니다 (오래된 스크립트). "
            "앱의 워크스페이스 메뉴에서 셸 명령 'mighty'를 다시 설치하세요.")
        return
    data = json.dumps({"version": version, "tag": f"v{version}"})
    try:
        done = subprocess.run([mighty, "event", "emit", "release.done", "--data", data], capture_output=True, text=True, timeout=20)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        say(f"  release.done 이벤트를 보내지 못했습니다: {error}")
        return
    try:
        answer = json.loads(done.stdout)
    except ValueError:
        answer = None
    fired = answer.get("fired") if isinstance(answer, dict) and answer.get("event") == "release.done" else None
    if done.returncode == 0 and type(fired) is int:
        say(f"  release.done 이벤트를 앱이 받았습니다 (실행한 트리거 {fired}개).")
    else:
        reason = (done.stderr.strip().splitlines() or ["앱의 답이 없습니다"])[0]
        say(f"  release.done 이벤트를 보내지 못했습니다: {reason}")


def phone_update_module():
    """scripts/make-phone-update.py, whose verify_update is the one check of an update folder (CI runs it too)."""
    spec = importlib.util.spec_from_file_location("make_phone_update", PHONE_UPDATE_SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def public_phone_runtime():
    """(runtime, APK version) of the APK on the download page."""
    url = f"{PUBLIC_BASE}/{PHONE_FINGERPRINT_KEY}"
    try:
        live = fetch_json(url)
    except FetchError as error:
        raise ReleaseError(f"공개 APK의 런타임 지문이 없습니다 ({error}).\n"
                           "  번들 업데이트를 받을 수 있는 APK가 아직 공개되지 않았습니다 — 새 APK로 릴리스하세요 (manifest --apk)")
    published = live.get("runtimeVersion") if isinstance(live, dict) else None
    if not FINGERPRINT_RE.match(published or ""):
        raise ReleaseError(f"{url}의 runtimeVersion이 이상합니다: {published!r}")
    return published, live.get("version", "?")


def phone_key(runtime, name):
    return f"mightycode/phone/android/{runtime}/{name}"


def phone_upload_plan(folder, runtime, update_id, files):
    """(bucket, key, file, content type, cache control): every asset first, then update.json, the one switch to the new
    update, so a phone never sees a manifest whose assets are not there yet."""
    plan = [(BUCKET, phone_key(runtime, f"{update_id}/{name}"), os.path.join(folder, update_id, name), content_type, PHONE_IMMUTABLE)
            for name, content_type in files]
    plan.append((BUCKET, phone_key(runtime, "update.json"), os.path.join(folder, "update.json"), CONTENT_TYPES[".json"], "no-cache"))
    return plan


def phone_live(runtime):
    """What the Worker answers a phone of that runtime: (status, headers, body)."""
    return fetch_response(PHONE_MANIFEST_URL, {
        "expo-platform": "android", "expo-protocol-version": "1", "expo-runtime-version": runtime,
        "expo-expect-signature": 'sig, keyid="main", alg="rsa-v1_5-sha256"',
        "accept": "multipart/mixed,application/expo+json,application/json"})


def withdraw_phone(a, runtime):
    """Delete the runtime's update.json, so the Worker answers "no update" (204). Phones keep the bundle they have."""
    command = ["wrangler", "r2", "object", "delete", f"{BUCKET}/{phone_key(runtime, 'update.json')}", "--remote"]
    say("할 명령: " + " ".join(command))
    if not a.yes:
        raise ReleaseError("내리려면 --yes (wrangler가 로그인되어 있어야 합니다)")
    sh(command)
    status, _, _ = phone_live(runtime)
    if status != 204:
        raise ReleaseError(f"지운 뒤에도 {PHONE_MANIFEST_URL}이(가) {status}로 답합니다 (204여야 합니다)")
    say("번들을 내렸습니다. 폰은 이미 받은 번들을 그대로 쓰고, 새 번들은 받지 않습니다.")


def step_phone(a):
    """Sends the phone app's JavaScript bundle over the air to the APK on the download page: CI (phone-update.yml) builds
    a commit on main and signs it, this checks it with the app's certificate and puts it in R2. A native change needs a
    new APK instead (manifest --apk)."""
    published, apk_version = public_phone_runtime()
    say(f"  공개 APK {apk_version}: {published}")
    if a.withdraw:
        withdraw_phone(a, published)
        return
    sh(["git", "fetch", "origin", "main", "--quiet"], check=False)
    commit = sh(["git", "rev-parse", "--verify", f"{a.commit or 'HEAD'}^{{commit}}"])
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ReleaseError(f"커밋을 찾지 못했습니다: {a.commit or 'HEAD'}")
    if not sh_ok(["git", "merge-base", "--is-ancestor", commit, "origin/main"]):
        raise ReleaseError(f"{commit[:8]}이(가) origin/main에 없습니다 — 먼저 main에 push하세요 (CI는 main의 커밋만 빌드합니다)")
    if commit == sh(["git", "rev-parse", "HEAD"]):
        local = phone_fingerprint()
        say(f"  지금 mobile/:  {local}")
        if local != published:
            raise ReleaseError("폰 앱의 네이티브 부분이 바뀌었습니다 — 번들 업데이트로는 보낼 수 없습니다.\n"
                               "  새 APK를 만들어 릴리스에 넣으세요 (eas build … --profile preview, 그다음 manifest --apk)")
        # What goes out is what is committed: a bundle cannot be traced back to an uncommitted tree.
        dirty = sh(["git", "status", "--porcelain", "--", "mobile", "VERSION"])
        if dirty:
            raise ReleaseError(f"mobile/에 커밋하지 않은 변경이 있습니다:\n{dirty}")
    else:
        say(f"  {commit[:8]}은(는) HEAD가 아닙니다 (되돌리기) — 그 커밋의 런타임은 CI가 확인합니다")
    token = f"phone-{commit[:8]}-{os.urandom(4).hex()}"  # the run name carries it, so the run found is this dispatch's
    command = ["gh", "workflow", "run", PHONE_WORKFLOW, "--ref", "main", "-f", f"commit={commit}", "-f", f"request={token}"]
    say("CI가 번들을 빌드하고 release 환경의 시크릿 키로 서명합니다 (아무것도 내보내지 않음):")
    say("  " + " ".join(command))
    run = dispatch_and_wait(PHONE_WORKFLOW, command, token, a, "release.py phone")
    if run["conclusion"] != "success":
        raise ReleaseError(f"{PHONE_WORKFLOW}: {run['conclusion']} {run['url']}  (로그: gh run view {run['databaseId']} --log-failed)")
    folder = os.path.join(RELEASE_ROOT, "phone", token)
    download_artifact(run, PHONE_ARTIFACT, folder)
    tool = phone_update_module()
    try:
        envelope, manifest, files = tool.verify_update(folder, PHONE_CERT, runtime=published, public_base=PUBLIC_BASE)
    except tool.UpdateError as error:
        raise ReleaseError(f"CI가 만든 번들을 믿을 수 없습니다: {error}")
    mighty = manifest["extra"]["mighty"]
    if mighty["commit"] != commit:
        raise ReleaseError(f"CI가 {commit}이(가) 아니라 {mighty['commit']}을(를) 빌드했습니다")
    say(f"  {rel(folder)}: 번들 {mighty['version']} ({commit[:8]}), 업데이트 {manifest['id']}, {manifest['createdAt']}, "
        f"파일 {len(files)}개 — 앱의 인증서로 서명·런타임·해시 확인")
    plan = phone_upload_plan(folder, published, manifest["id"], files)
    if not a.yes:
        say(f"올릴 순서 ({len(plan)}개, 아무것도 보내지 않음):")
        for bucket, *entry in plan:
            say("  " + " ".join(wrangler_command(*entry, bucket=bucket)))
        raise ReleaseError("올리려면 --yes (wrangler가 로그인되어 있어야 합니다)")
    put_all(plan, "release.py phone --yes")
    status, headers, body = phone_live(published)
    if status != 200:
        raise ReleaseError(f"{PHONE_MANIFEST_URL}이(가) {status}로 답합니다 (200이어야 합니다)")
    if body != envelope["manifest"].encode("ascii") or headers.get("expo-signature") != envelope["signature"]:
        raise ReleaseError(f"{PHONE_MANIFEST_URL}이(가) 올린 번들과 다른 매니페스트나 서명을 줍니다")
    say(f"번들 {mighty['version']} ({commit[:8]})을(를) 런타임 {published[:12]}… 폰에 냈습니다. 폰은 다음에 앱을 열 때 받아 두고 "
        "「새 버전을 받아 두었습니다」 안내를 띄웁니다. 「다시 시작」을 누르거나 앱을 다시 열면 새 번들로 바뀝니다.")


# `gh pr checks` failing this many times in a row (network, GitHub) ends pr-watch; fewer are retried at the next poll.
PR_WATCH_RETRIES = 5


def watched_pr(a):
    """pr-watch's PR: the one named, else the open PR of release/<the version being released>, else of the current branch."""
    if a.target:
        if not a.target.isdigit():
            raise ReleaseError(f"PR 번호가 아닙니다: {a.target}")
        return a.target
    heads = []
    try:
        heads.append(f"release/{resolve_version(a.version)}")
    except ReleaseError:
        pass
    branch = sh(["git", "rev-parse", "--abbrev-ref", "HEAD"], check=False)
    if branch and branch not in ("HEAD", "main") and branch not in heads:
        heads.append(branch)
    for head in heads:
        pr = open_pr(head)
        if pr:
            say(f"{head}의 PR #{pr['number']}")
            return str(pr["number"])
    raise ReleaseError(f"열린 PR을 찾지 못했습니다 ({', '.join(heads) or '브랜치 없음'}) — release.py pr-watch <PR 번호>")


def step_pr_watch(a):
    """Watch a PR's checks and stop at the first failure (`gh pr checks --watch` waits for every check, so a failure waited half
    an hour in 0.7.5). Exit 0 when all pass, 1 with the failing check and its link as soon as one fails."""
    number = watched_pr(a)
    say(f"PR #{number}의 검사를 {a.poll_sec}초마다 봅니다 — 하나라도 실패하면 바로 멈춥니다")
    deadline = time.time() + a.timeout_min * 60
    seen, errors = {}, 0
    while True:
        try:
            checks = pr_checks(number)
            errors = 0
        except (ReleaseError, ValueError) as error:
            errors += 1
            if errors >= PR_WATCH_RETRIES:
                raise ReleaseError(f"gh pr checks가 {errors}번 잇달아 실패했습니다: {error}")
            say(f"  gh pr checks 실패 — 다음에 다시 봅니다 ({errors}/{PR_WATCH_RETRIES}): {str(error).splitlines()[0]}")
            time.sleep(a.poll_sec)
            continue
        for check in checks:
            key = (check.get("workflow"), check.get("name"), check.get("event"))
            bucket = check.get("bucket")
            if bucket != "pending" and seen.get(key) != bucket:
                note = "  ※ 취소됨 — 더 새 실행이 없으면 끝에 실패로 봅니다" if bucket == "cancel" else ""
                say(f"  {bucket}: {check_label(check)}" + (f"  {check['link']}" if bucket != "pass" and check.get("link") else "") + note)
            seen[key] = bucket
        verdict = pr_checks_verdict(checks)
        if verdict == "pass":
            say(f"PR #{number}: 검사 {len(checks)}개가 모두 통과했습니다")
            return
        if verdict.startswith("fail: "):
            runs = sorted(set(re.findall(r"/actions/runs/(\d+)", verdict)))
            if verdict.startswith("fail: 취소됨 "):
                # Nothing failed, but a check ended cancelled with no newer run to wait for: run it again.
                raise ReleaseError(f"PR #{number} 검사가 취소된 채 끝났습니다:\n  " + verdict[len("fail: 취소됨 "):].replace("\n", "\n  ")
                                   + "".join(f"\n  다시 돌리기: gh run rerun {run} --failed" for run in runs))
            raise ReleaseError(f"PR #{number} 검사 실패:\n  " + verdict[len("fail: "):].replace("\n", "\n  ")
                               + "".join(f"\n  로그: gh run view {run} --log-failed" for run in runs)
                               + "\n  ci-failure 에이전트에게 그 실행을 넘기세요")
        if time.time() > deadline:
            raise ReleaseError(f"PR #{number}의 검사가 {a.timeout_min}분 안에 끝나지 않았습니다. 다시 `release.py pr-watch {number}`")
        time.sleep(a.poll_sec)


# ---------------------------------------------------------------- preflight (MC-319)
# Every check a release PR's CI fails on that this machine can run, in one go before the PR is opened: each fix commit pushed to
# an open PR restarts its CI (~90 minutes; 0.7.6 restarted four times for a style freeze, cargo fmt, the Mac build and Tauri).
# The commands are .claude/rules/checks.md's and the workflows' own; what cannot run here (app builds, smokes, Windows-only
# code, the perf scenario, npm/cargo audits) is listed in docs/release.md.

# native-tauri.yml's last step: the tests leave the frozen style files as checked out.
FROZEN_STYLE_PATHS = ["styles", "native/tauri/crates/mighty-styles/bundled", "mobile/src/lib/styles.ts", "docs/mighty-styles.md"]
# What each path-gated package's checks read beside its own folder (mobile's tests read the contracts' fixtures, the push steps
# in Rust and the app icon; the Cloudflare relay imports relay/src).
MOBILE_PATHS = ("mobile/", "native/contracts/", "native/tauri/crates/mighty-remote/src/push/", "assets/icons/")
# MC-498: what web.yml's path filters watch. The browser client builds from the desktop locales, labels, icons and app icon, the web
# contract fixture and the phone's relay crypto; the account server only from its own folder.
WEB_PATHS = ("web/", "locales/", "native/windows/web/src/", "native/windows/web/package-lock.json",
             "native/licenses/lucide-LICENSE", "native/contracts/fixtures/", "mobile/src/api/", "scripts/install-web.mjs",
             ".github/workflows/web.yml")
AUTH_PATHS = ("auth/", "scripts/deploy-web.sh", "scripts/install-web.mjs", ".github/workflows/web.yml")
# MC-532: the web-to-computer connection checks also run the desktop relay host (mighty-remote's web_qa example and its crates).
CONNECTION_PATHS = WEB_PATHS + AUTH_PATHS + ("native/tauri/crates/", "native/tauri/Cargo.")
PREFLIGHT_LOG_LINES = 30


def preflight_changed():
    """Files this branch changes against origin/main (committed, uncommitted or new), or None when there is no origin/main."""
    try:
        base = sh(["git", "merge-base", "origin/main", "HEAD"])
        names = sh(["git", "diff", "--name-only", base]) + "\n" + sh(["git", "ls-files", "--others", "--exclude-standard"])
    except ReleaseError:
        return None
    return [name.strip() for name in names.splitlines() if name.strip()]


def touches(changed, prefixes):
    return changed is None or any(name.startswith(prefixes) for name in changed)


def workflow_job_scripts(path, job):
    """The `run: |` scripts of one job's steps, as (step name, script). Only as much YAML as the workflows here use for them."""
    lines = read_text(path).splitlines()
    try:
        start = lines.index(f"  {job}:")
    except ValueError:
        raise ReleaseError(f"{rel(path)}에 잡 '{job}'이(가) 없습니다")
    end = next((i for i in range(start + 1, len(lines)) if re.match(r"^  \S", lines[i])), len(lines))
    scripts, name, i = [], None, start + 1
    while i < end:
        step = re.match(r"^\s*- name:\s*(.*)$", lines[i])
        if step:
            name = step.group(1).strip()
        run = re.match(r"^(\s*)(- )?run:\s*\|\s*$", lines[i])
        if not run:
            i += 1
            continue
        indent, block = len(run.group(1)) + len(run.group(2) or ""), []
        i += 1
        while i < end and (not lines[i].strip() or len(lines[i]) - len(lines[i].lstrip()) > indent):
            block.append(lines[i])
            i += 1
        scripts.append((name, textwrap.dedent("\n".join(block)).strip() + "\n"))
    if not scripts:
        raise ReleaseError(f"{rel(path)}의 잡 '{job}'에 run 단계가 없습니다")
    return scripts


def preflight_run(args, cwd, env, log):
    """Run one command with its output in the log file; its exit code (127 when the program is missing)."""
    exe = shutil.which(args[0]) or args[0]  # npm is npm.cmd on Windows
    with open(log, "a", encoding="utf-8") as out:
        out.write(f"$ {' '.join(args)}   ({rel(cwd)})\n")
        out.flush()
        try:
            return subprocess.run([exe] + list(args[1:]), cwd=cwd, env={**os.environ, **(env or {})}, stdout=out,
                                  stderr=subprocess.STDOUT).returncode
        except OSError as error:
            out.write(f"{args[0]}을(를) 실행하지 못했습니다: {error}\n")
            return 127


def frozen_styles_unchanged():
    changed = sh(["git", "status", "--porcelain", "--untracked-files=all", "--"] + FROZEN_STYLE_PATHS)
    return f"검사가 고정 스타일 파일을 바꿨습니다:\n{changed}" if changed else None


def rust_env():
    """On a Mac, the Rust checks link libghostty as CI's Mac legs do (MIGHTY_MAC_NATIVE=1), so its code is linted and tested too."""
    if sys.platform != "darwin" or os.environ.get("MIGHTY_MAC_NATIVE"):
        return {}
    try:
        return {"MIGHTY_MAC_NATIVE": "1", "MIGHTY_GHOSTTY_XCFRAMEWORK": sh(["bash", "scripts/fetch-ghosttykit.sh"])}
    except ReleaseError as error:
        say(f"  ※ libghostty를 받지 못해 Rust 검사가 맥 터미널 코드 없이 돕니다: {str(error).splitlines()[0]}")
        return {}


def npm_stale(cwd):
    """Whether node_modules is missing or older than package-lock.json (npm writes node_modules/.package-lock.json at each
    install; a merge that adds a package leaves an older one, and the checks then fail on a missing package CI would have)."""
    try:
        return os.path.getmtime(os.path.join(cwd, "node_modules", ".package-lock.json")) < \
            os.path.getmtime(os.path.join(cwd, "package-lock.json"))
    except OSError:
        return True


def npm_check(folder, scripts):
    """npm scripts in one package's folder, after `npm ci` when its node_modules is missing or stale (CI always installs)."""
    cwd = os.path.join(ROOT, folder)
    install = [(["npm", "ci", "--no-audit", "--no-fund"], cwd)] if npm_stale(cwd) else []
    return install + [(["npm", "test"] if script == "test" else ["npm", "run", script], cwd) for script in scripts]


def web_check(project, steps):
    """web/ or auth/: `node scripts/install-web.mjs <project>` (npm ci of its lockfile in a scratch folder, as CI does) when its
    node_modules is missing or stale, then each step in its folder. Node drives only the client and interoperability tests."""
    cwd = os.path.join(ROOT, project)
    install = [(["node", "scripts/install-web.mjs", project], ROOT)] if npm_stale(cwd) else []
    # The web's flow view builds the desktop page's own components, so their packages come from that page's lockfile (MC-503).
    desk = os.path.join(ROOT, "native", "windows", "web")
    if project == "web" and npm_stale(desk):
        install.append((["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], desk))
    return install + [(args, cwd) for args in steps]


def connection_check(changed):
    """MC-532: the built web client against the real account server and two real Rust hosts. Release-time only, by the user's choice:
    no workflow runs it. It builds what it runs, as a Rust-only change skips the web and account server checks. Those two install
    their own packages when they run, so this installs only for one that is skipped."""
    install = [cmd for project, paths in (("web", WEB_PATHS), ("auth", AUTH_PATHS)) if not touches(changed, paths)
               for cmd in web_check(project, [])]
    # The browsers of the Playwright version in web/package-lock.json; nothing to do when they are there. Chromium is the Chrome for
    # Testing the other checks use, when this computer has it.
    chrome = os.environ.get("MIGHTY_CHROME_FOR_TESTING")
    engines = ["webkit"] if chrome and os.path.exists(chrome) else ["webkit", "chromium"]
    return install + [(args, ROOT) for args in (
        ["node", "web/node_modules/vite/bin/vite.js", "build", "web"],
        ["cargo", "build", "--locked", "--bins", "--manifest-path", "auth/Cargo.toml"],
        ["node", "web/qa/loopback.mjs"],
        ["node", "web/qa/journey.mjs"],
        ["node", "web/node_modules/playwright/cli.js", "install", *engines],
        ["node", "web/qa/browser.mjs"])]


# The npm CI's `npm ci` runs: setup-node's Node 22 (mobile-relay-scripts.yml) bundles npm 10.9. npm 11 here accepts a lock file
# npm 10 refuses (0.8.8: a Dependabot lock dropped a nested typescript entry and only CI's `npm ci` saw it, MC-493).
CI_NPM = "10.9.9"


def npm_lock_check(folder, log_dir):
    """`npm ci --dry-run` with CI's npm on a copy of the folder's package.json and lock file: fails as CI's install would when
    the two are out of sync for that npm. The copy keeps the folder's own node_modules untouched; nothing is installed."""
    copy = os.path.join(log_dir, "npm-lock", folder.replace("/", "-"))
    os.makedirs(copy, exist_ok=True)
    for name in ("package.json", "package-lock.json"):
        shutil.copyfile(os.path.join(ROOT, folder, name), os.path.join(copy, name))
    return [(["npx", "-y", f"npm@{CI_NPM}", "ci", "--dry-run", "--ignore-scripts", "--no-audit", "--no-fund"], copy)]


def preflight_checks(a, changed, log_dir):
    """The checks, cheap ones first. Each: name, the CI job it mirrors, and cmds [(args, cwd)] or fn, or skip (why it does not run)."""
    with open(os.path.join(ROOT, "scripts", "locale-touched-baseline"), encoding="utf-8") as f:
        baseline = f.read().strip()
    checks = [
        {"name": "스타일 엔진 고정", "ci": "style-freeze.yml", "cmds": [(["bash", "scripts/check-style-freeze.sh"], ROOT)]},
        {"name": "로케일", "ci": "native-windows.yml windows, mobile-relay-scripts.yml scripts",
         "cmds": [(["node", "scripts/check-locales.js", "--check", "--touched-since", baseline], ROOT)]},
        {"name": "디자인 토큰", "ci": "native-macos.yml macos-tests, native-windows.yml windows, mobile-relay-scripts.yml scripts",
         "cmds": [(["node", "scripts/check-design-tokens.js", "--check"], ROOT)]},
        {"name": "도움말 빌드", "ci": "mobile-relay-scripts.yml scripts", "cmds": [(["node", "scripts/help/build.mjs", "--check"], ROOT)]},
        {"name": "스크립트 Node 테스트", "ci": "mobile-relay-scripts.yml scripts",
         "cmds": [(["node", "--test", "scripts/tests/check-locales.test.mjs", "scripts/tests/check-design-tokens.test.mjs",
                    "scripts/tests/help-build.test.mjs", "scripts/tests/site-help.test.mjs", "scripts/tests/perf-budget.test.mjs",
                    "scripts/tests/pair-simulator.test.mjs", "scripts/tests/web-watch.test.mjs"], ROOT)]},
        {"name": "로컬 도구 테스트", "ci": "없음, 릴리스 전 로컬에서만",
         "cmds": [([sys.executable, "-B", "-m", "unittest", "scripts/tests/test_make_phone_update.py", "scripts/tests/test_diagnose_bedrock.py",
                    "scripts/tests/test_reset_claude_bedrock.py",
                    *(["scripts/tests/test_install_macos.py"] if sys.platform == "darwin" else [])], ROOT),
                  *((["bash", f"scripts/tests/{name}"], ROOT) for name in ("test-ats-plist.sh", "test-turn-live-check.sh")),
                  (["node", "--test", "scripts/tests/install-web.test.mjs"], ROOT)]},
        {"name": "스크립트 Python 테스트", "ci": "mobile-relay-scripts.yml scripts", "env": {"MIGHTY_SIGNER": "cryptography"},
         "cmds": [([sys.executable, "-m", "unittest", "scripts/tests/test_release.py", "scripts/test_delegation_record.py"], ROOT)]},
        {"name": "릴리스·CI·라이선스 셸 검사", "ci": "mobile-relay-scripts.yml scripts",
         "cmds": [(["bash", f"scripts/tests/{name}"], ROOT) for name in
                  ("test-release-size-gate.sh", "test-ci-changes.sh", "test-help-upload.sh", "test-license-notices.sh")]},
        {"name": "페이지 타입 검사·단위 테스트", "ci": "native-tauri.yml tauri, native-windows.yml windows",
         "cmds": npm_check("native/windows/web", ["typecheck", "test"])},
        {"name": "Claude 모드 검사", "ci": "native-macos.yml macos-tests", "cmds": npm_check("mods/mighty-bridge/tests", ["check"])},
        {"name": f"폰 앱 lock 파일 (CI의 npm {CI_NPM})", "ci": "mobile-relay-scripts.yml mobile", "paths": MOBILE_PATHS,
         "hint": f"`npx npm@{CI_NPM} install --package-lock-only`로 mobile/package-lock.json을 다시 만드세요",
         "cmds": lambda: npm_lock_check("mobile", log_dir)},
        {"name": "폰 앱 타입 검사·테스트", "ci": "mobile-relay-scripts.yml mobile", "paths": MOBILE_PATHS,
         "hint": "`.expo/types`의 /loops 경로 오류는 가짜입니다: mobile/.expo/types를 지우고 다시 돌리세요",
         "cmds": lambda: npm_check("mobile", ["typecheck", "test"])},
        {"name": "릴레이 (Node)", "ci": "mobile-relay-scripts.yml relay", "paths": ("relay/",),
         "cmds": lambda: npm_check("relay", ["build", "test"])},
        {"name": "릴레이 (Cloudflare Worker)", "ci": "mobile-relay-scripts.yml relay-cloudflare", "paths": ("relay/",),
         "cmds": lambda: npm_check("relay/cloudflare", ["typecheck", "test"])},
        {"name": "폰 업데이트 Worker", "ci": "mobile-relay-scripts.yml phone-updates", "paths": ("phone-updates/",),
         "cmds": lambda: npm_check("phone-updates", ["typecheck", "test"])},
        {"name": "웹 클라이언트", "ci": "web.yml web", "paths": WEB_PATHS,
         "hint": "Node 24.15 이상인 24.x 또는 Node 26 이상이 필요합니다 (web/README.md)",
         "cmds": lambda: web_check("web", [["node", "node_modules/typescript/bin/tsc", "--noEmit"],
                                           ["node", "node_modules/vite/bin/vite.js", "build"],
                                           ["node", "node_modules/vitest/vitest.mjs", "run"]])
         + [(["node", "web/qa/bundle.mjs"], ROOT)]},
        {"name": "계정 서버", "ci": "web.yml auth", "paths": AUTH_PATHS, "hint": "Rust stable과 테스트용 Node 24.15 이상 설치를 확인하세요.",
         "cmds": lambda: web_check("auth", [["cargo", "fmt", "--all", "--check"],
                                            ["cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings"],
                                            ["cargo", "build", "--locked", "--bins"],
                                            ["cargo", "test", "--locked"],
                                            ["node", "node_modules/typescript/bin/tsc", "--noEmit"],
                                            ["node", "--test", "test/*.test.ts"]])
         + [(["node", "auth/deploy/oracle/runtime-check.mjs"], ROOT),
            ([sys.executable, "-B", "-m", "unittest", "discover", "-s", "auth/deploy/oracle/tests"], ROOT)]},
        {"name": "웹·컴퓨터 연결 (e2e)", "ci": "없음, 릴리스 전 로컬에서만", "paths": CONNECTION_PATHS,
         "hint": "로그의 'Timed out at …'이 멈춘 단계입니다. 따로 돌리기: node web/qa/loopback.mjs, node web/qa/journey.mjs, "
                 "node web/qa/browser.mjs [chromium|webkit] --shots <폴더>(화면 저장) --case <이름 일부>(그 사례만)",
         # The browser cases need a page that knows its own build: one without an ID never offers an update.
         "env": {"MIGHTY_WEB_BUILD": "preflight"},
         "cmds": lambda: connection_check(changed)},
        {"name": "Tauri 소스 가드", "ci": "native-tauri.yml guards", "cmds": lambda: guard_cmds(log_dir)},
    ]
    if not shutil.which("pwsh"):
        checks[-1]["skip"] = "pwsh 없음 — CI에서만 봅니다"
    for check in checks:
        if "paths" in check and not touches(changed, check["paths"]):
            check["skip"] = f"{', '.join(check['paths'])} 바뀌지 않음"
        if callable(check["cmds"]):
            try:
                check["cmds"] = [] if check.get("skip") else check["cmds"]()
            except ReleaseError as error:  # e.g. the guards job moved: a failed check, not a stopped preflight
                check["cmds"], check["error"] = [], str(error)
    env = rust_env()
    rust = os.path.join(ROOT, "native", "tauri")
    rust_ci = "native-tauri.yml tauri, native-macos.yml macos-rust, native-windows.yml rust"
    fmt = {"name": "Rust 형식 (cargo fmt)", "ci": rust_ci, "env": env, "cmds": [(["cargo", "fmt", "--all", "--check"], rust)]}
    if os.name == "nt":  # `cargo fmt --all` passes Windows' command-line limit (MC-288): one package at a time, as CI does
        try:
            packages = [package["name"] for package in
                        json.loads(sh(["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=rust))["packages"]]
            fmt["cmds"] = [(["cargo", "fmt", "-p", package, "--check"], rust) for package in packages]
        except (ReleaseError, ValueError, KeyError) as error:
            fmt["cmds"], fmt["error"] = [], f"cargo metadata: {str(error).splitlines()[0]}"
    checks += [
        fmt,
        {"name": "Rust clippy", "ci": rust_ci, "env": env,
         "cmds": [(["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"], rust)]},
    ]
    if a.skip_tests:
        checks.append({"name": "Rust 테스트", "ci": rust_ci, "skip": "--skip-tests"})
    else:
        checks += [
            # MC-317: as CI runs them, nextest side by side and then the doctests nextest does not run. All of them: the three CI
            # skips (they fail under a hosted runner's load) run here before a release (MC-539).
            # MC-544: on the release Mac git, sandbox-exec, uv and IPv6 are all there, so a test that would skip for one fails.
            {"name": "Rust 테스트", "ci": rust_ci, "env": {**env, "MIGHTY_TEST_REQUIRE_TOOLS": "1"} if sys.platform == "darwin" else env,
             "cmds": [(["cargo", "nextest", "run", "--workspace", "--no-fail-fast"], rust),
                      (["cargo", "test", "--workspace", "--doc"], rust)],
             "hint": "cargo-nextest가 없으면 `brew install cargo-nextest` 또는 `cargo install cargo-nextest --locked`로 설치하세요"},
            {"name": "고정 스타일 파일이 그대로", "ci": "native-tauri.yml tauri", "fn": frozen_styles_unchanged},
        ]
    return checks


def guard_cmds(log_dir):
    """native-tauri.yml's guards job, each step as GitHub runs a pwsh step: stop on the first error, the last exit code out."""
    cmds = []
    for number, (name, script) in enumerate(workflow_job_scripts(os.path.join(ROOT, ".github", "workflows", "native-tauri.yml"),
                                                                 "guards"), 1):
        path = os.path.join(log_dir, f"guard-{number}.ps1")
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"# {name}\n$ErrorActionPreference = 'stop'\n{script}"
                    "if ((Test-Path -LiteralPath variable:\\LASTEXITCODE)) { exit $LASTEXITCODE }\n")
        cmds.append((["pwsh", "-NoProfile", "-NonInteractive", "-File", path], os.path.join(ROOT, "native", "tauri")))
    return cmds


def run_preflight_check(check, log):
    """None when the check passed, else why it failed."""
    if check.get("error"):
        return check["error"]
    if "fn" in check:
        error = check["fn"]()
        if error:
            with open(log, "a", encoding="utf-8") as out:
                out.write(error + "\n")
        return error and error.splitlines()[0]
    for args, cwd in check["cmds"]:
        code = preflight_run(args, cwd, check.get("env"), log)
        if code != 0:
            shown = [os.path.basename(args[0])] + list(args[1:4]) + (["…"] if len(args) > 4 else [])
            return f"{' '.join(shown)} 종료 코드 {code}"
    return None


def log_tail(log, lines=PREFLIGHT_LOG_LINES):
    try:
        return read_text(log).splitlines()[-lines:]
    except OSError:
        return []


def step_preflight(a):
    """Run every check in .claude/rules/checks.md and the workflows that can run here, all of them, and fail with a summary."""
    log_dir = os.path.join(RELEASE_ROOT, "preflight")
    shutil.rmtree(log_dir, ignore_errors=True)
    os.makedirs(log_dir, exist_ok=True)
    if sh(["git", "status", "--porcelain"], check=False):
        say("※ 커밋하지 않은 변경이 있습니다 — 검사는 작업 트리를 봅니다. push하기 전에 커밋하세요")
    changed = preflight_changed()
    if changed is None:
        say("※ origin/main을 찾지 못해 경로로 가르는 검사도 모두 돌립니다")
    checks = preflight_checks(a, changed, log_dir)
    say(f"PR을 열기 전 로컬 검사 {len(checks)}개 (로그: {rel(log_dir)}/)")
    failed, skipped = [], []
    for number, check in enumerate(checks, 1):
        label = f"[{number}/{len(checks)}] {check['name']}"
        if check.get("skip"):
            say(f"{label} — 건너뜀 ({check['skip']})")
            skipped.append(check)
            continue
        log = os.path.join(log_dir, f"{number:02d}.log")
        started = time.time()
        error = run_preflight_check(check, log)
        took = f"{time.time() - started:.0f}초"
        if error is None:
            say(f"{label} — 통과 ({took})")
            continue
        say(f"{label} — 실패 ({took}): {error}   [CI: {check['ci']}]")
        for line in log_tail(log):
            say(f"    {line}")
        if check.get("hint"):
            say(f"    ※ {check['hint']}")
        check["log"] = log
        failed.append(check)
    passed = len(checks) - len(failed) - len(skipped)
    say(f"preflight: 통과 {passed}, 실패 {len(failed)}, 건너뜀 {len(skipped)}")
    for check in skipped:
        say(f"  건너뜀: {check['name']} ({check['skip']})")
    if failed:
        raise ReleaseError("PR을 열기 전에 고칠 검사가 있습니다 — 고쳐 커밋하고 preflight를 다시 돌리세요:\n"
                           + "\n".join(f"  {check['name']}  [CI: {check['ci']}]  로그: {rel(check['log'])}" for check in failed))
    say("모든 검사가 통과했습니다 — 이제 push하고 PR을 여세요" + (" (Rust 테스트는 건너뛰었습니다)" if a.skip_tests else ""))


def step_status(state, a):
    say(f"릴리스 {state['version']}")
    for step in STEPS:
        say(f"  [{'v' if step in state['done'] else ' '}] {step:<9} {state['done'].get(step, '')}")
    upcoming = next_step(state)
    say(f"다음: {upcoming}" if upcoming else "모든 단계를 마쳤습니다")


HANDLERS = {"check": step_check, "version": step_version, "push": step_push, "ci": step_ci, "download": step_download,
            "manifest": step_manifest, "page": step_page, "upload": step_upload, "github": step_github, "verify": step_verify}


def run_step(step, state, a):
    if a.force and step in PUBLISHING:
        raise ReleaseError(f"'{step}'는 내보내는 단계라 --force를 받지 않습니다. 앞 단계를 끝내세요")
    if step != "check":
        require_previous(state, step, a.force)
    HANDLERS[step](state, a)


def parser():
    p = argparse.ArgumentParser(description="Mighty Code 릴리스를 한 단계씩 (docs/release.md)")
    p.add_argument("step", choices=STEPS + ["status", "next", "phone", "pr-watch", "preflight"],
                   help="릴리스 단계, 또는 status·next·phone·pr-watch (PR 검사를 보다 첫 실패에서 멈추기)·preflight (PR을 열기 전 로컬 전체 검사)")
    p.add_argument("target", nargs="?", help="pr-watch: PR 번호 (기본: release/<버전>이나 지금 브랜치의 열린 PR)")
    p.add_argument("--version", help="릴리스 버전 x.y.z (check에서 정하면 이후 단계는 기억합니다)")
    p.add_argument("--summary", help="version: 릴리스 커밋 제목의 한 줄 요약")
    p.add_argument("--co-author", help="version: 커밋에 붙일 Co-Authored-By 값")
    p.add_argument("--sign-key", help="로컬 서명 키 파일 경로 — 주면 CI 대신 로컬에서 서명 (내용은 make-update-manifest.py만 읽습니다)")
    p.add_argument("--apk", help="manifest: 이번에 함께 낼 Android APK")
    p.add_argument("--apk-version", help="manifest: APK 버전 (기본: 릴리스 버전)")
    p.add_argument("--no-apk", action="store_true", help="manifest: 전에 고른 APK를 빼기")
    p.add_argument("--commit", help="ci: 릴리스 커밋 대신 쓸 그 뒤의 main 커밋 (CI 수정). phone: HEAD 대신 보낼 main 커밋 (되돌리기)")
    p.add_argument("--timeout-min", type=int, default=180, help="ci·pr-watch: 이만큼(분) 기다려도 끝나지 않으면 멈추기")
    p.add_argument("--poll-sec", "--interval", type=int, default=60, help="ci·pr-watch: 몇 초마다 볼지")
    p.add_argument("--dry-run", action="store_true", help="upload: 명령만 보여 주기")
    p.add_argument("--yes", action="store_true", help="push/upload/github/phone: 정말 내보내기 (phone --withdraw: 정말 내리기)")
    p.add_argument("--withdraw", action="store_true", help="phone: 지금 번들을 내려 폰이 더 받지 않게 하기")
    p.add_argument("--force", action="store_true", help="앞 단계가 끝나지 않았어도 실행 (push/upload/github 제외)")
    p.add_argument("--redownload", action="store_true", help="download: 이미 받은 파일도 다시 받기")
    p.add_argument("--skip-tests", action="store_true", help="preflight: 가장 오래 걸리는 Rust 테스트(cargo test)를 빼기")
    p.add_argument("--allow-unreadable-live", action="store_true", help="upload: 공개 latest.json을 읽지 못해도 올리기")
    p.add_argument("--force-overwrite-live", action="store_true", help="upload: 같은 버전의 다른 공개 latest.json을 덮어쓰기")
    return p


def main(argv=None):
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except AttributeError:
            pass
    p = parser()
    a = p.parse_args(argv)
    if a.target and a.step != "pr-watch":
        p.error(f"'{a.step}'는 {a.target}을(를) 받지 않습니다 (PR 번호는 pr-watch만)")
    try:
        if a.step == "phone":  # not a release step: it needs no release in progress
            step_phone(a)
            return 0
        if a.step == "pr-watch":  # watches the release PR before `check`, so it needs no release in progress either
            step_pr_watch(a)
            return 0
        if a.step == "preflight":  # runs on the release branch before its PR, so it needs no release in progress either
            step_preflight(a)
            return 0
        if a.step == "check" and a.version:
            version_tuple(a.version)
            os.makedirs(RELEASE_ROOT, exist_ok=True)
            with open(current_pointer(), "w", encoding="utf-8") as f:
                f.write(a.version)
        state = load_state(resolve_version(a.version))
        step = next_step(state) if a.step == "next" else a.step
        if step is None:
            say("모든 단계를 마쳤습니다")
        elif step == "status":
            step_status(state, a)
        else:
            if a.step == "next":
                say(f"다음 단계: {step}")
            run_step(step, state, a)
    except ReleaseError as error:
        say(f"멈춤: {error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
