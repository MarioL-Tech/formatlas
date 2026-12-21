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

    def alibre(self):
        dialects = self.source["identity"]["dialects"]
        dialects["primary"]["dialect"] = "alibre:cfb-acis-binary"
        dialects["extra"] = [dict(
            dialect="acis:save-format-binary-other",
            declared=dict(reference_width="4", save_format_major="33", save_format_minor="0"),
            admission=dict(kind="unverified", using="save-format-217"),
        )]
        self.source["coverage"] = dict(unknown_records=0, unknown_surface_faces=0)
        streams = loss("alibre", "source.streams-undecoded")
        streams["message"] = ("streams without a decoder: PROP_DATA, VERSION, HOLE_OPERATIONS_DATA, "
                              "CUSTOM_ITEM_PROP_DATA, GLOBAL_PARAMETER_DATA_CACHE, STANDARD_DESIGN_PROP_DATA, "
                              "LIGHT_CONFIGURATION_DATA, EXTERNAL_THREAD_OPERATIONS_DATA")
        self.source["losses"] = [streams, loss("alibre", "source.kernel-dialect-unverified")]
        self.model.update({"design.configurations": 0, "design.sheet_metal_rules": 0,
                           "native.alibre.body_native_keys": 1, "native.alibre.face_native_keys": 6,
                           "native.alibre.face_sidedness": 6, "native.alibre.edge_ownerships": 12,
                           "native.alibre.edge_continuities": 12})

    def test_alibre_only_tested_saved_solid(self):
        self.alibre()
        self.assertTrue(supported(self.report, "ad_prt"))
        self.assertFalse(supported(self.report, "ad_asm"))
        for key in ["occurrences", "design.sheet_metal_rules", "design.configurations",
                    "native.alibre.face_native_keys", "native.alibre.edge_ownerships"]:
            self.model[key] += 1
            self.assertFalse(supported(self.report, "ad_prt"))
            self.model[key] -= 1
        kernel = self.source["identity"]["dialects"]["extra"][0]
        kernel["declared"]["save_format_major"] = "34"
        self.assertFalse(supported(self.report, "ad_prt"))

    def test_alibre_rejects_unknown_geometry_and_streams(self):
        self.alibre()
        self.source["coverage"]["unknown_records"] = 1
        self.assertFalse(supported(self.report, "ad_prt"))
        self.source["coverage"]["unknown_records"] = 0
        self.source["losses"].append(loss("alibre", "geometry.procedural-surface-untyped"))
        self.assertFalse(supported(self.report, "ad_prt"))
        self.source["losses"].pop()
        self.source["losses"][0]["message"] += ", EXTRA_SHAPE"
        self.assertFalse(supported(self.report, "ad_prt"))

    def solidworks(self):
        dialects = self.source["identity"]["dialects"]
        dialects["primary"].update(dialect="sldprt:sw-version-12000-plus",
                                   declared=dict(storage_version="14000", sw_version="14000"))
        dialects["extra"] = [dict(dialect="parasolid:format-13006", admission={"kind": "admitted"})]
        self.source["coverage"] = dict(object_stream_class_map_configuration_count=1,
                                       object_stream_class_map_reconciled_configuration_count=1)
        self.source["losses"] = [loss("sldprt", "feature.archive-layout-assumed")]
        self.model.update({"design.configurations": 1, "native.sldprt.configurations": 1,
                           "tessellations": 6})
        for i in range(6):
            item = loss("step", "tessellation.requires-ap242")
            item["code"]["value"]["kind"] = "tessellation_omitted"
            item["message"] = f"tessellation 'sldprt:displaylist:record#10:{i}' requires an AP242 target;"
            self.report["export"]["losses"].append(item)

    def test_solidworks_requires_one_configuration_and_only_redundant_display_meshes(self):
        self.solidworks()
        self.assertTrue(supported(self.report, "sldprt"))
        self.assertFalse(supported(self.report, "sldasm"))
        for key in ["native.sldprt.configurations", "design.configurations",
                    "bodies", "tessellations", "faces"]:
            self.model[key] += 1
            self.assertFalse(supported(self.report, "sldprt"))
            self.model[key] -= 1
        self.report["export"]["losses"][0]["message"] = "Missing mesh body"
        self.assertFalse(supported(self.report, "sldprt"))

    def test_solidworks_multibody_requires_each_saved_solid(self):
        self.solidworks()
        self.model.update(bodies=2, regions=2, shells=2)
        self.step.update(MANIFOLD_SOLID_BREP=2, CLOSED_SHELL=2)
        self.assertTrue(supported(self.report, "sldprt"))
        self.model["occurrences"] = 1
        self.assertFalse(supported(self.report, "sldprt"))
        self.model["occurrences"] = 0
        self.step["CLOSED_SHELL"] = 1
        self.assertFalse(supported(self.report, "sldprt"))

        def solid(x):
            return dict(kind="solid", visible=True, status="measured", faces=3,
                        shells=[dict(role="outer", closed=True)], orientation=dict(consistent=True),
                        volume=dict(status="measured", value=10, unit="mm3"),
                        bbox=dict(status="measured", kind="tight", unit="mm",
                                  min=dict(x=x, y=0, z=0), max=dict(x=x+2, y=2, z=4)))

        bodies = [solid(0), solid(3)]
        doc = dict(bodies=2, faces=6, closed_volume=dict(status="measured", value=20, unit="mm3"),
                   orientation={"mixed_faces": []})
        measure = dict(input=dict(format="sldprt", origin="decoded"), bodies=bodies, document=doc)
        data = dict(status="ok", refusal=None, generator=self.report["generator"],
                    decode_report=self.source, measure=measure)
        self.assertEqual(helper["saved_volume"](data, self.report), 20)
        records = helper["body_checks"](bodies)
        self.assertEqual(list(map(float, records.split())), [3, 10, 0, 0, 0, 2, 2, 4,
                                                            3, 10, 3, 0, 0, 5, 2, 4])
        b = bodies[1]
        for record, key, value in [(measure, "bodies", bodies[:1]), (b, "visible", False),
                                   (b, "kind", "sheet"), (b["shells"][0], "closed", False),
                                   (b["bbox"], "kind", "approximate"), (b["bbox"]["max"], "x", float("nan")),
                                   (b["orientation"], "consistent", False), (b["volume"], "value", -10)]:
            old = record[key]
            record[key] = value
            with self.assertRaises(ValueError):
                helper["saved_volume"](data, self.report)
                helper["body_checks"](bodies)
            record[key] = old

    def test_solidworks_must_not_lose_referenced_curves_or_surfaces(self):
        self.solidworks()
        item = loss("sldprt", "geometry.carrier-not-transferred")
        self.source["losses"].append(item)
        item["message"] = ("0 surface carrier(s) and 2 curve carrier(s) that no emitted "
                           "face, edge, or construction references are not transferred.")
        self.assertTrue(supported(self.report, "sldprt"))
        item["message"] = "1" + item["message"][1:]
        self.assertFalse(supported(self.report, "sldprt"))

    def test_solidworks_volume_requires_visible_closed_measured_body(self):
        self.solidworks()
        volume = dict(status="measured", value=1200, unit="mm3")
        doc = dict(bodies=1, faces=6, closed_volume=volume, orientation={"mixed_faces": []})
        shell = dict(closed=True, role="outer")
        body = dict(kind="solid", visible=True, status="measured", shells=[shell])
        measure = dict(input=dict(format="sldprt", origin="decoded"), bodies=[body], document=doc)
        data = dict(status="ok", refusal=None, generator=self.report["generator"],
                    decode_report=self.source, measure=measure)
        self.assertEqual(helper["saved_volume"](data, self.report), 1200)
        with self.assertRaises(ValueError):
            helper["saved_volume"](data, self.report, "alibre")
        measure["input"]["format"] = "alibre"
        self.assertEqual(helper["saved_volume"](data, self.report, "alibre"), 1200)
        measure["input"]["format"] = "sldprt"
        for record, key, value in [(volume, "value", float("nan")), (volume, "unit", "in3"),
                                   (doc, "faces", 5), (body, "visible", False),
                                   (shell, "closed", False), (doc["orientation"], "mixed_faces", [2])]:
            old = record[key]
            record[key] = value
            with self.assertRaises(ValueError):
                helper["saved_volume"](data, self.report)
            record[key] = old

    def inventor(self):
        self.source["identity"]["dialects"]["primary"]["dialect"] = "inventor:cfb3-rse31-meta8"
        self.source["losses"] = [loss("inventor", "rse.segment-pair-untyped")]
        self.source["coverage"] = dict(
            active_kernel_carriers=1, ufrx_model_states=1, assembly_occurrences=0,
            assembly_placements=0, assembly_record_issues=0, ufrx_occurrences=0,
            design_unproduced_bodies=0, external_references=0, embedded_references=0,
            kernel_unknown_records=0, kernel_unknown_surface_faces=0,
        )

    def test_inventor_saved_sheet_metal_is_not_a_feature_rebuild(self):
        self.inventor()
        self.source["losses"].extend([
            loss("inventor", "feature.sheet-metal-attachment-unresolved"),
            loss("inventor", "feature.sheet-metal-relief-native"),
            loss("inventor", "pmi.frame-native"),
        ])
        self.assertTrue(supported(self.report, "ipt"))
        self.source["losses"].append(loss("inventor", "feature.result-body-assumed"))
        self.assertFalse(supported(self.report, "ipt"))
        self.source["losses"].pop()
        self.report["export"]["losses"].append(loss("step", "geometry.analytic-surface-normalized"))
        self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_normalization_needs_individual_ring_face_checks(self):
        self.inventor()
        self.source["losses"].append(loss("inventor", "sketch.spatial-member-native"))
        self.report["export"]["losses"] = [loss("step", "geometry.analytic-surface-normalized")]
        self.assertFalse(supported(self.report, "ipt"))
        self.step["TOROIDAL_SURFACE"] = 1
        self.assertTrue(supported(self.report, "ipt"))
        self.assertTrue(helper["normalized_inventor"](self.report))
        self.report["export"]["losses"].clear()
        self.assertFalse(supported(self.report, "ipt"))
        self.report["export"]["losses"].append(loss("step", "geometry.analytic-surface-normalized"))
        self.source["losses"].append(loss("inventor", "feature.result-body-assumed"))
        self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_rejects_non_ring_or_unmeasured_faces(self):
        self.inventor()
        self.model["faces"] = 1
        self.step["TOROIDAL_SURFACE"] = 1
        radius = dict(status="measured", value=2, unit="mm")
        parameters = dict(form="ring", major_radius=radius, minor_radius=radius | {"value": 1})
        carrier = dict(kind="torus", analytic=True, parameters=parameters)
        area = dict(status="measured", value=14, unit="mm2")
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=-3, y=-3, z=-1), max=dict(x=3, y=3, z=1))
        face = dict(face="A", body="solid", status="measured", orientation=dict(consistent=True),
                    carrier=carrier, measures=dict(bbox=box, area=area), caveats=[])
        original = dict(format="inventor", origin="decoded")
        result = dict(status="ok", refusal=None, generator=self.report["generator"],
                      decode_report=self.source, measure=dict(faces=[face], input=original))

        def checks():
            return helper["ring_face_checks"](result, self.report, "solid")

        self.assertEqual(checks(), "torus 14 -3 -3 -1 3 3 1")
        self.model["faces"] = self.step["TOROIDAL_SURFACE"] = 2
        result["measure"]["faces"].append(face)
        with self.assertRaises(ValueError):
            checks()
        self.model["faces"] = self.step["TOROIDAL_SURFACE"] = 1
        result["measure"]["faces"].pop()
        for record, key, value in [
                (parameters, "form", "spindle"), (radius, "value", 1),
                (radius, "value", float("inf")), (radius, "unit", "in"),
                (box, "kind", "conservative"), (area, "unit", "in2"),
                (area, "value", float("nan")), (face["orientation"], "consistent", False),
                (face, "body", "other"), (face, "caveats", ["partial"]),
                (carrier, "kind", "sphere"), (carrier, "kind", "plane"),
                (self.model, "faces", 2), (self.step, "TOROIDAL_SURFACE", 2),
                (result, "generator", "different"), (result["measure"]["input"], "origin", "mesh")]:
            with self.subTest(key=key):
                old = record[key]
                record[key] = value
                with self.assertRaises(ValueError):
                    checks()
                record[key] = old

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
