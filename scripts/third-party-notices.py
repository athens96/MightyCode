#!/usr/bin/env python3
"""Writes the notices of the packages built into the desktop app: native/licenses/rust-crates-NOTICES.txt (every crate of the Mac and
Windows apps) and native/licenses/page-packages-NOTICES.txt (every npm package of the page). Run it after a dependency is added:

    python3 scripts/third-party-notices.py          (npm ci in native/windows/web first; cargo fetches what it needs)
"""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"]
NAMES = re.compile(r"^(licen[sc]e|copying|notice|copyright|unlicense)", re.I)

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files
(the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR
ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH
THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
BSD = """Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following
conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE
COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED
AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def texts(folder):
    """The license texts a package carries."""
    found = [p for p in sorted(folder.iterdir()) if p.is_file() and NAMES.match(p.name) and p.suffix not in (".rs", ".js", ".html")]
    return ["\n".join(line.rstrip() for line in p.read_text("utf-8", "replace").strip().splitlines()) for p in found]


def crates():
    out = {}
    for target in TARGETS:
        command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
        data = json.loads(subprocess.check_output(command, cwd=ROOT / "native/tauri"))
        packages = {p["id"]: p for p in data["packages"]}
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        queue, seen = list(data["workspace_members"]), set()
        while queue:
            at = queue.pop()
            if at in seen:
                continue
            seen.add(at)
            # What is built in: no build scripts' or tests' own dependencies.
            queue += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        for p in (packages[i] for i in seen if packages[i]["source"]):
            out[f"{p['name']} {p['version']}"] = (p["license"] or "", ", ".join(p["authors"]), texts(Path(p["manifest_path"]).parent))
    return out


def npm():
    web = ROOT / "native/windows/web"
    out = {}
    for path, p in json.loads((web / "package-lock.json").read_text())["packages"].items():
        if path and not p.get("dev"):
            own = json.loads((web / path / "package.json").read_text())
            author = own.get("author") or ""
            author = author.get("name", "") if isinstance(author, dict) else author
            out[f"{own['name']} {own['version']}"] = (p.get("license", ""), author, texts(web / path))
    return out


def write(name, title, packages):
    by_text, without = {}, []
    for package, (license, author, found) in sorted(packages.items()):
        for text in found:
            by_text.setdefault(text, []).append(f"{package} ({license})")
        if not found:
            author = re.sub(r" *<[^>]*>", "", author)
            without.append((license, f"{package} ({license}) - Copyright (c) {author or 'its authors'}"))
    parts = [title]
    if without:
        for named, text in (("MIT", MIT), ("BSD-3-Clause", BSD), ("", "The text of their license is with the other packages below.")):
            mine = [line for license, line in without if named in license]
            without = [w for w in without if w[1] not in mine]
            if mine:
                parts.append("\n".join(mine) + "\n\n" + text)
    parts += ["\n".join(names) + "\n\n" + text for text, names in sorted(by_text.items(), key=lambda kv: kv[1][0])]
    (ROOT / "native/licenses" / name).write_text(("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n", "utf-8")
    print(f"{name}: {len(packages)} packages, {sum(not p[2] for p in packages.values())} without a text of their own")


write("rust-crates-NOTICES.txt", "The Rust crates built into the Mighty Code desktop app, and their licenses.", crates())
write("page-packages-NOTICES.txt", "The npm packages built into the Mighty Code desktop app's page, and their licenses.", npm())
