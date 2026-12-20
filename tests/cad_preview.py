"""Exercise the conversion gate without cadmpeg, user namespaces or a network."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

helper = runpy.run_path(str(Path(__file__).parents[1] / "tools/formatlas-cad-preview"))
supported = helper["supported"]


def loss(namespace, code, severity="warning"):
    return {"severity": severity, "code": {"value": {"namespace": namespace, "code": code}}}


class ConversionTests(unittest.TestCase):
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
        self.model.update(loops=6, edges=12, coedges=24, vertices=8)
        self.step = dict(PRODUCT=1, MANIFOLD_SOLID_BREP=1, CLOSED_SHELL=1, ADVANCED_FACE=6,
                         EDGE_LOOP=6, EDGE_CURVE=12, ORIENTED_EDGE=24, VERTEX_POINT=8)
        self.report = {
            "generator": "cadmpeg 0.7.11+test", "status": "ok", "refusal": None,
            "decode_report": self.source,
            "check_report": {"findings": [], "entity_counts": self.model},
            "export": {"identity": {"target": "step:ap214"}, "losses": [],
                       "census": {"counts": self.step}},
        }

    def test_part(self):
        self.assertTrue(supported(self.report))
        self.assertFalse(supported(self.report, "ipt"))
        self.assertFalse(supported(self.report, "sc", "0.61.0"))

    def test_solidcraft_only_known_cache_versions_and_final_body(self):
        manifest = dict(format="solidcraft-model-cache/10", kernel="solidcore",
                        bodies=[[0, 1], [2]], app="0.61.0")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "design.sc"
            for change in [{}, {"format": "solidcraft-model-cache/11"},
                           {"bodies": [[0], [1, 2]]}, {"bodies": []}]:
                with zipfile.ZipFile(path, "w") as archive:
                    archive.writestr("cache/model.json", json.dumps(manifest | change))
                self.assertEqual(helper["solidcraft_cache"](path), None if change else "0.61.0")

    def test_solidcraft_residual_is_not_a_general_fallback(self):
        primary = self.source["identity"]["dialects"]["primary"]
        primary.update(dialect="solidcraft:unknown", admission={"kind": "residual"}, declared={
            "container_format": "solidcraft-container/1", "document_format": "solidcraft/88",
        })
        self.source["losses"] = [loss("solidcraft", "source.dialect-unverified")]
        self.assertTrue(supported(self.report, "sc", "0.61.0"))
        self.assertFalse(supported(self.report, "sc", "0.62.0"))
        primary["declared"]["format_pending"] = "untested"
        self.assertFalse(supported(self.report, "sc", "0.61.0"))
        del primary["declared"]["format_pending"]
        primary["declared"]["document_format"] = "solidcraft/89"
        self.assertFalse(supported(self.report, "sc", "0.61.0"))

    def inventor(self):
        self.source["identity"]["dialects"]["primary"]["dialect"] = "inventor:cfb3-rse31-meta8"
        self.source["losses"] = [loss("inventor", "rse.segment-pair-untyped")]
        self.source["coverage"] = dict(
            active_kernel_carriers=1, ufrx_model_states=1, assembly_occurrences=0,
            assembly_placements=0, assembly_record_issues=0, ufrx_occurrences=0,
            design_unproduced_bodies=0, external_references=0, embedded_references=0,
            kernel_unknown_records=0, kernel_unknown_surface_faces=0,
        )

    def test_inventor_is_not_fusion_or_an_assembly(self):
        self.inventor()
        self.assertTrue(supported(self.report, "ipt"))
        self.assertFalse(supported(self.report, "iam"))
        self.assertFalse(supported(self.report, "f3d"))
        coverage = self.source["coverage"]
        for key in coverage:
            with self.subTest(key=key):
                coverage[key] += 1
                self.assertFalse(supported(self.report, "ipt"))
                coverage[key] -= 1
        self.source["losses"] = [loss("inventor", "kernel.unknown")]
        self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_conical_pole_requires_matching_counts(self):
        self.inventor()
        self.step.update(VERTEX_LOOP=2, EDGE_LOOP=4, EDGE_CURVE=10, ORIENTED_EDGE=22)
        self.assertFalse(supported(self.report, "ipt"))
        self.step["CONICAL_SURFACE"] = 2
        self.assertTrue(supported(self.report, "ipt"))
        self.step["ORIENTED_EDGE"] -= 1
        self.assertFalse(supported(self.report, "ipt"))

    def test_multiple_bodies_in_one_product(self):
        self.source["coverage"]["f3d/source.brep-bodies"] = 2
        self.model.update(bodies=2, regions=2, shells=2, faces=12,
                          loops=12, edges=24, coedges=48, vertices=16)
        self.step.update(MANIFOLD_SOLID_BREP=2, CLOSED_SHELL=2, ADVANCED_FACE=12,
                         EDGE_LOOP=12, EDGE_CURVE=24, ORIENTED_EDGE=48, VERTEX_POINT=16)
        self.assertTrue(supported(self.report))
        self.model["occurrences"] = 1
        self.assertFalse(supported(self.report))

    def test_construction_inputs_not_missing_surfaces(self):
        item = loss("step", "geometry.carrier-not-written")
        self.report["export"]["losses"] = [item]
        prefix = "1 geometry carrier(s) were not written: "
        item["message"] = prefix + "'f3d:brep:procedural_surface#20:spine'"
        self.assertTrue(supported(self.report))
        item["message"] = prefix + "'f3d:brep:procedural_surface#20'"
        self.assertFalse(supported(self.report))

    def test_parameter_warning_not_geometry_failure(self):
        finding = dict(check="native_links", rule="f3d/validate.operand-unread", severity="warning")
        self.report["check_report"]["findings"] = [finding]
        item = loss("decode", "record.undecoded")
        item["message"] = "part parameter-frame test dropped=[]"
        self.source["losses"] = [item]
        self.assertTrue(supported(self.report))
        finding["severity"] = "error"
        self.assertFalse(supported(self.report))
        finding["severity"] = "warning"
        item["message"] = "part parameter-frame test dropped=[body]"
        self.assertFalse(supported(self.report))

    def test_assembly_or_incomplete_geometry(self):
        for field, key, value in [
            (self.report, "generator", "cadmpeg 0.7.12"),
            (self.source["transfer"], "geometry_transferred", False),
            (self.source["coverage"], "f3d/source.brep-bodies", 2),
            (self.model, "occurrences", 1),
            (self.step, "NEXT_ASSEMBLY_USAGE_OCCURRENCE", 1),
            (self.step, "ADVANCED_FACE", 5),
            (self.step, "EDGE_CURVE", 11),
            (self.step, "VERTEX_POINT", 7),
            (self.step, "PRODUCT", 2),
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
