import json
import tempfile
import unittest
from pathlib import Path

from PIL import Image
from scripts.visual_review import capture, compare, report


class Screens(unittest.TestCase):
    def test_channels(self):
        image = Image.new("RGBA", (2, 1), "white")
        self.assertIsNone(compare(image, image))
        for color in ("black", (255, 255, 255, 1)):
            edit = image.copy()
            edit.putpixel((0, 0), Image.new("RGBA", (1, 1), color).getpixel((0, 0)))
            self.assertEqual(compare(image, edit), "1 px (50.00%)")
        self.assertEqual(compare(image, image.resize((1, 1))), "크기 변경")

    def test_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for os in ("windows", "macos"):
                for rev in ("base", "head"):
                    path = root / f"shots-{os}-{rev}"
                    path.mkdir()
                    (path / "runner-image.txt").write_text(os)
                    shots = []
                    for name in ("same", "edit", rev):
                        file = f"{name}-dark.png"
                        color = "black" if rev == "head" and name == "edit" else "white"
                        Image.new("RGB", (2, 2), color).save(path / file)
                        shots.append(dict(file=file, status="ok"))
                    manifest = dict(language="ko", passed=True, shots=shots)
                    (path / "manifest.json").write_text(json.dumps(manifest))
            out = root / "index.html"
            report(root, out)
            html = out.read_text(encoding="utf8")
            self.assertNotIn("same-dark", html)
            self.assertEqual(html.count("data:image/png"), 8)
            for label in ("추가", "삭제", "100.00%"):
                self.assertEqual(html.count(label), 4)
            self.assertIn('href="#macos-edit-dark.png"', html)
            for bad in (dict(status="failed"), dict(status="skipped"), dict(status="ok", file="../x.png")):
                shots[0].update(bad)
                (path / "manifest.json").write_text(json.dumps(manifest))
                with self.assertRaises(ValueError):
                    capture(path)
