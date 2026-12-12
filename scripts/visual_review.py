"""MC-171. Compare two complete demo captures, producing an offline PR attachment."""
import base64
import json
import re
import sys
from html import escape
from pathlib import Path

from PIL import Image, ImageChops


def capture(folder):
    manifest = json.loads((folder / "manifest.json").read_text(encoding="utf8"))
    if not manifest.get("passed") or manifest.get("error") or manifest.get("language") != "ko":
        raise ValueError(f"Incomplete capture in {folder}")
    files = {}
    for shot in manifest["shots"]:
        name = shot["file"]
        if shot["status"] != "ok" or not re.fullmatch(r"[a-zA-Z0-9_-]+\.png", name) or name in files:
            raise ValueError(f"Unexpected shot in {folder}")
        files[name] = folder / name
    if not files:
        raise ValueError("No screenshots")
    return files


def read(path):
    if not path:
        return None
    with Image.open(path, formats=["PNG"]) as image:
        return image.convert("RGBA")


def compare(before, after):
    if before is None:
        return "추가"
    if after is None:
        return "삭제"
    if before.size != after.size:
        return "크기 변경"
    diff = ImageChops.difference(before, after)
    mask = diff.getchannel(0)
    for channel in range(1, 4):
        mask = ImageChops.lighter(mask, diff.getchannel(channel))
    pixels = mask.width * mask.height
    changed = pixels - mask.histogram()[0]
    return f"{changed:,} px ({changed / pixels:.2%})" if changed else None


def render(path, size, label):
    if size is None:
        return f"<div>{label} · 없음</div>"
    data = base64.b64encode(path.read_bytes()).decode("ascii")
    return (f"<div>{label} · {size[0]} × {size[1]}"
            f'<img alt="{label}" loading="lazy" src="data:image/png;base64,{data}"></div>')


def report(root, output, platforms=("macos", "windows"), caption=""):
    with output.open("w", encoding="utf8") as page:
        page.write('''<!doctype html><html lang="ko"><meta charset="utf-8"><title>화면 비교</title>
<style>body{font:16px system-ui;margin:3%;background:#15171b;color:#eee}
section{display:grid;grid-template-columns:1fr 1fr;gap:12px}img{width:100%;display:block;margin-top:8px}
div{overflow:auto}img:active{width:auto}h3,a{color:#91cfff}h3{margin-top:2.5rem}
nav{display:flex;gap:1rem;position:sticky;top:0;background:#15171b;padding:.8rem 0}
ul{column-width:23em;padding-left:1.3em}li{line-height:1.65;break-inside:avoid}
@media(max-width:700px){section{grid-template-columns:1fr}}</style>
<h1>변경 전후 화면 비교</h1>이미지를 누르고 있으면 원본 크기로 볼 수 있습니다. 픽셀 차이에는 시간 표시 등도 포함됩니다.''')
        if caption:
            page.write(f"<p>{escape(caption)}</p>")
        page.write('<nav>' + ''.join(f'<a href="#{escape(os)}">{escape(os)}</a>' for os in platforms) + '</nav>')
        for os in platforms:
            dirs = [root / f"shots-{os}-{rev}" for rev in ("base", "head")]
            images = [capture(d) for d in dirs]
            versions = [(d / "runner-image.txt").read_text(encoding="utf8").strip() for d in dirs]
            page.write(f'<h2 id="{escape(os)}" style="scroll-margin-top:4em">{escape(os)}</h2>')
            if not all(versions) or versions[0] != versions[1]:
                page.write("<p>주의 · 촬영 환경이 다르거나 확인되지 않았습니다.</p>")
            names = sorted(images[0].keys() | images[1].keys())
            changes = []
            for name in names:
                paths = [files.get(name) for files in images]
                pair = [read(path) for path in paths]
                change = compare(*pair)
                if change:
                    changes.append((name, change, [img.size if img else None for img in pair]))
            summary = f"{os} · {len(names)}개 중 {len(changes)}개 변경"
            print(summary)
            page.write(f"<p>{escape(summary)}</p><ul>")
            for name, change, _ in changes:
                page.write(f'<li><a href="#{escape(os)}-{name}">{name}</a> · {change}</li>')
            page.write("</ul>")
            for name, change, sizes in changes:
                page.write(f'<h3 id="{escape(os)}-{name}" style="scroll-margin-top:4em">{name} · {change}</h3><section>')
                for files, size, label in zip(images, sizes, ("변경 전", "변경 후")):
                    page.write(render(files.get(name), size, label))
                page.write("</section>")
        page.write("</html>")


if __name__ == "__main__":
    report(Path(sys.argv[1]), Path(sys.argv[2]))
