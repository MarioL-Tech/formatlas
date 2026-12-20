"""Exercise the installed DXF helper with original drawings generated in memory."""
import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import ezdxf


class Sheets(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "drawing.dxf"
        self.doc = ezdxf.new("R2010")
        self.model = self.doc.modelspace()
        self.sheet = self.doc.layout()
        self.sheet.page_setup(size=(200, 100), units="mm")

    def render(self, *args, refused=False):
        self.doc.saveas(self.path)
        source = self.path.read_bytes()
        result = subprocess.run(["formatlas-dxf-svg", *args, self.path],
                                capture_output=True, timeout=30)
        self.assertEqual(self.path.read_bytes(), source)
        self.assertEqual(result.returncode == 0, not refused, result.stderr)
        if refused:
            self.assertFalse(result.stdout)
        return result.stdout

    def test_paper_limits_margins_and_rotation(self):
        self.model.add_line((0, 0), (30, 40))
        # Paper coordinates after offsets: border (5,8)..(195,8),
        # projected line (25,30)..(55,70). SVG has its origin at top left.
        for rotation, expected in enumerate([
            [(5, 92, 190, 0), (25, 70, 30, -40)],
            [(92, 195, 0, -190), (70, 175, -40, -30)],
            [(195, 8, -190, 0), (175, 30, -30, 40)],
            [(8, 5, 0, 190), (30, 25, 40, 30)],
        ]):
            sheet = self.doc.layouts.new(f"Plan {rotation}")
            sheet.page_setup(size=(200, 100), margins=(10, 5, 4, 3),
                             offset=(2, 4), units="mm", rotation=rotation)
            sheet.add_line((0, 0), (190, 0))
            sheet.add_viewport(center=(45, 42), size=(80, 60),
                               view_center_point=(25, 20), view_height=60)
            svg = self.render("--sheet", sheet.name)
            self.assertNotIn(b"\0", svg)
            lines = re.findall(rb'<path d="M ([-0-9 ]+) l ([-0-9 ]+)"', svg)
            self.assertEqual([tuple(int(v) / 5000 for v in (a + b" " + b).split())
                              for a, b in lines], expected)
        model, measurements, names = self.render("--preview").split(b"\0")
        self.assertIn(b" L 50.0", measurements)
        self.assertIn(b"dxf-measure-", model)
        self.assertEqual(json.loads(names), [f"Plan {n}" for n in range(4)])
        self.assertNotIn(b"dxf-measure-", self.render())

    def test_frozen_viewport_layer_and_unsupported_projection(self):
        self.doc.layers.new("Block")
        self.doc.layers.new("Part")
        block = self.doc.blocks.new("Bracket")
        block.add_line((0, 0), (10, 0), dxfattribs={"layer": "Part"})
        self.model.add_blockref("Bracket", (0, 0), dxfattribs={"layer": "Block"})
        self.sheet.add_line((5, 5), (195, 5))
        view = self.sheet.add_viewport(center=(50, 50), size=(80, 60),
                                       view_center_point=(0, 0), view_height=60)
        sheet = ("--sheet", self.sheet.name)
        self.assertEqual(self.render(*sheet).count(b"<path "), 2)
        view.freeze("Block")
        self.assertEqual(self.render(*sheet).count(b"<path "), 1)
        view.dxf.view_direction_vector = (1, 0, 1)
        self.render(*sheet, refused=True)

    def test_paper_only_and_missing_sheet(self):
        self.sheet.add_line((0, 0), (10, 10))
        model, metadata, names = self.render("--preview").split(b"\0")
        self.assertEqual((model, metadata), (b"", b""))
        self.assertEqual(json.loads(names), [self.sheet.name])
        self.assertIn(b"<svg ", self.render("--sheet", self.sheet.name))
        self.render("--sheet", "Missing", refused=True)
        self.render(refused=True)  # model-space export remains unavailable


if __name__ == "__main__":
    unittest.main()
