"""Exercise the conversion gate without cadmpeg, user namespaces or a network."""
from pathlib import Path
import runpy
import unittest

supported = runpy.run_path(str(Path(__file__).parents[1] / "tools/formatlas-f3d-mesh"))["supported"]


def loss(namespace, code, severity="warning"):
    return {"severity": severity, "code": {"value": {"namespace": namespace, "code": code}}}


class FusionTests(unittest.TestCase):
    def setUp(self):
        self.source = {
            "identity": {"dialects": {"primary": {
                "dialect": "f3d:manifest-3-2-0-0", "admission": {"kind": "admitted"},
            }}},
            "transfer": {"geometry_transferred": True},
            "coverage": {"f3d/source.brep-bodies": 1, "f3d/source.mesh-bodies": 0},
            "losses": [loss("f3d", "scene.visibility-native")],
        }
        self.model = dict(bodies=1, product_definitions=1, regions=1, shells=1, faces=6,
                          occurrences=0, articulations=0, tessellations=0, surfaces_unknown_geometry=0)
        self.step = dict(PRODUCT=1, MANIFOLD_SOLID_BREP=1, CLOSED_SHELL=1, ADVANCED_FACE=6)
        self.report = {
            "generator": "cadmpeg 0.7.11+test", "status": "ok", "refusal": None,
            "decode_report": self.source,
            "check_report": {"findings": [], "entity_counts": self.model},
            "export": {"identity": {"target": "step:ap214"}, "losses": [],
                       "census": {"counts": self.step}},
        }

    def test_part(self):
        self.assertTrue(supported(self.report))

    def test_assembly_or_incomplete_geometry(self):
        for field, key, value in [
            (self.report, "generator", "cadmpeg 0.7.12"),
            (self.source["transfer"], "geometry_transferred", False),
            (self.source["coverage"], "f3d/source.brep-bodies", 2),
            (self.model, "occurrences", 1),
            (self.step, "NEXT_ASSEMBLY_USAGE_OCCURRENCE", 1),
            (self.step, "ADVANCED_FACE", 5),
            (self.step, "MANIFOLD_SOLID_BREP", 2),
        ]:
            with self.subTest(key=key):
                old = field.get(key, 0)
                field[key] = value
                self.assertFalse(supported(self.report))
                field[key] = old

    def test_losses_despite_success(self):
        for code in ("assembly.occurrence-visibility-native", "geometry.brep-blob-undecoded",
                     "xref.member-missing", "unknown"):
            self.source["losses"] = [loss("f3d", code)]
            self.assertFalse(supported(self.report))
        self.source["losses"] = []
        self.report["export"]["losses"] = [loss("step", "geometry.carrier-not-written")]
        self.assertFalse(supported(self.report))


if __name__ == "__main__":
    unittest.main()
