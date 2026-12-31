"""Exercise the CAD preview gates without cadmpeg, user namespaces or a network."""
from contextlib import redirect_stdout
from copy import deepcopy
import io
import json
import math
from pathlib import Path
import resource
import runpy
import struct
import tempfile
import unittest
from unittest.mock import Mock, call, patch
import zipfile

helper = runpy.run_path(str(Path(__file__).parents[1] / "tools/formatlas-cad-preview"))
blends = runpy.run_path(str(Path(__file__).parents[1] / "tools/inventor_blends.py"))
supported = helper["supported"]


def loss(namespace, code, severity="warning"):
    return {"severity": severity, "code": {"value": {"namespace": namespace, "code": code}}}


class BlendTests(unittest.TestCase):
    def setUp(self):
        # S(u,v) = (u+v, 2v, u-v). All three coordinates strictly
        # monotone in V, even though their derivative signs differ.
        net = [[dict(x=(i+j)/3, y=2*j/3, z=(i-j)/3) for j in range(4)] for i in range(4)]
        k = [0]*4 + [1]*4
        self.patch = dict(kind="nurbs", poles=dict(kind="polynomial", rows=net),
                          u_degree=3, v_degree=3, u_knots=k, v_knots=k,
                          u_periodic=False, v_periodic=False, normal_reversed=False)
        self.region = [0, 1, 0, 1]

    def test_derivative_support_includes_spans_crossing_trim(self):
        encode = blends["spline_record"]
        self.assertEqual(encode(self.patch, self.region)[:3], ["blend", 4, 4])
        for bad in (dict(u_periodic=True), dict(normal_reversed=True), dict(v_degree=2),
                    dict(v_knots=[0]*3+[0.01]+[1]*4)):
            with self.assertRaises(ValueError):
                encode(self.patch | bad, self.region)
        # No knot inside this interval, but the changed pole affects it.
        self.patch["poles"]["rows"][1][1]["y"] = -1
        with self.assertRaises(ValueError):
            encode(self.patch, [0, 1, 0.4, 0.6])

    def test_bezier_lift_checks_between_endpoints_and_requires_attained_bounds(self):
        check = blends["check_lift"]
        diag = [(0, 0), (1, 0.5)]
        check(self.patch, [diag], [0, 0, 0, 1.5, 1, 0.5])
        with self.assertRaises(ValueError):
            check(self.patch, [diag], [0, 0, 0, 1.5, 1, 1])
        with self.assertRaises(ValueError):
            check(self.patch, [[(0, 0), (1, 0), (1, 0), (1, 0.5)]], [0, 0, 0, 1.5, 1, 0.5])

    def test_clip_linear_pcurve_but_reject_unverified_cubic_ranges(self):
        trim = blends["trim_points"]
        cv = dict(kind="nurbs", degree=1, knots=[-1, -1, 2, 2], periodic=False,
                  poles=dict(kind="polynomial", points=[dict(u=-1, v=0), dict(u=2, v=0)]))
        pc = dict(geometry=cv, metadata=dict(kind="general", form=dict(uv_offset=[0, 0])))
        self.assertEqual(trim(pc, [1, 0]), [(0, 0), (1, 0)])
        cv.update(degree=3, knots=[0]*4+[1]*4)
        cv["poles"]["points"] = [dict(u=i/3, v=0) for i in range(4)]
        self.assertEqual(len(trim(pc, [0, 1])), 4)
        with self.assertRaises(ValueError):
            trim(pc, [0, 0.5])

    def test_conservative_hull_is_never_the_trim_box(self):
        check = blends["corroborate"]
        low, high = dict(x=0, y=0, z=0), dict(x=2, y=3, z=4)
        box = dict(status="measured", kind="conservative", unit="mm",
                   min=low | {"y": -10}, max=high, boundary=dict(min=low, max=high))
        boxes = [[0, 0, 0, 1, 2, 3], [1, 2, 3, 2, 3, 4]]
        self.assertEqual(check(box, boxes), [0, 0, 0, 2, 3, 4])
        with self.assertRaises(ValueError):
            check(box, boxes[:1])
        with self.assertRaises(ValueError):
            helper["tight_bounds"](box)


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

    def test_legacy_solid_needs_separate_admission_and_no_selection_losses(self):
        self.solidworks()
        self.assertFalse(supported(self.report, "sldprt", legacy=True))
        primary = self.source["identity"]["dialects"]["primary"]
        primary.update(dialect="sldprt:sw-version-pre-12000",
                       declared=dict(storage_version="11000", sw_version="11000"))
        code = self.source["losses"][0]["code"]["value"]
        code["kind"] = "feature_history_retained"
        self.assertFalse(supported(self.report, "sldprt"))
        self.assertTrue(supported(self.report, "sldprt", legacy=True))
        for field in ("history.rollback-unread", "design.configuration-suppression-unread",
                      "geometry.carrier-approximated", "appearance.native-scope-unresolved"):
            with self.subTest(field=field), patch.dict(code, code=field):
                self.assertFalse(supported(self.report, "sldprt", legacy=True))
        for key in ("bodies", "native.sldprt.configurations", "tessellations"):
            with self.subTest(key=key), patch.dict(self.model, {key: self.model[key]+1}):
                self.assertFalse(supported(self.report, "sldprt", legacy=True))

    def test_sketch_solid_diagnostics_require_the_matching_layout_and_scope(self):
        self.solidworks()
        primary = self.source["identity"]["dialects"]["primary"]
        primary["dialect"] = "sldprt:sw-version-pre-12000"
        code = self.source["losses"][0]["code"]["value"]
        code["kind"] = "feature_history_retained"
        for version, diagnostic in [("11000", "sketch.handle-unresolved"),
                                    ("10000", "feature.extrude-cut-assumed")]:
            primary["declared"] = dict(storage_version=version, sw_version=version)
            code["code"] = diagnostic
            self.assertTrue(supported(self.report, "sldprt", legacy=True, sketch=True))
            self.assertFalse(supported(self.report, "sldprt", legacy=True))
            self.assertFalse(supported(self.report, "sldprt"))
            for other in ("sketch.handle-unresolved", "feature.extrude-cut-assumed",
                          "history.rollback-unread", "design.configuration-suppression-unread",
                          "geometry.carrier-assumed", "geometry.pcurve-not-transferred"):
                if other != diagnostic:
                    with patch.dict(code, code=other):
                        self.assertFalse(supported(self.report, "sldprt", legacy=True, sketch=True))
            with patch.dict(code, kind="decode_diagnostic"):
                self.assertFalse(supported(self.report, "sldprt", legacy=True, sketch=True))

    def test_chamfer_diagnostics_need_the_same_feature_and_checked_layout(self):
        self.solidworks()
        primary = self.source["identity"]["dialects"]["primary"]
        primary.update(dialect="sldprt:sw-version-pre-12000",
                       declared=dict(storage_version="11000", sw_version="11000"))
        edge = loss("sldprt", "feature.chamfer-record-edges-assumed")
        edge["code"]["value"]["kind"] = "feature_history_retained"
        edge["message"] = ("1 chamfers hold one edge vector outside their mark records, which repeats "
                           "a reference of the records; the edge references of the records are taken as "
                           "the edges that the chamfer blends, and can name further edges that it does "
                           "not blend: sldprt:model:feature#10:2")
        pick = loss("sldprt", "design.operand-unread")
        pick["code"]["value"]["kind"] = "decode_diagnostic"
        pick["message"] = ("operands of features that the decoder does not read: the reference face "
                           "and the flip of a chamfer: sldprt:model:feature#10:2")
        self.source["losses"] = [edge, pick]
        self.assertTrue(supported(self.report, "sldprt", legacy=True, chamfer=True))
        self.assertFalse(supported(self.report, "sldprt", legacy=True, sketch=True))
        self.assertFalse(supported(self.report, "sldprt", legacy=True))
        for record, change in [(self.source, dict(losses=[pick])), (self.source, dict(losses=[edge])),
                               (self.source, dict(losses=[edge, edge, pick])),
                               (pick, dict(message=pick["message"] + "0")),
                               (edge, dict(message="missing result body")),
                               (pick["code"]["value"], dict(kind="feature_history_retained")),
                               (edge, dict(severity="error")),
                               (primary, dict(declared=dict(storage_version="10000", sw_version="10000")))]:
            with patch.dict(record, change):
                self.assertFalse(supported(self.report, "sldprt", legacy=True, chamfer=True))

    def test_chamfer_trims_share_only_one_cylindrical_support(self):
        step = dict(PLANE=8, CYLINDRICAL_SURFACE=3, CONICAL_SURFACE=2, TOROIDAL_SURFACE=2)
        report = dict(export=dict(census=dict(counts=step)), check_report=dict(entity_counts=dict(surfaces=15)))
        faces = [dict(carrier=dict(kind=kind, surface=f"sldprt:brep:surf#{i}", placement={"class": "identity"}))
                 for i, kind in enumerate(["plane"] * 8 + ["cone"] * 2 + ["torus"] * 2 + ["cylinder"] * 3)]
        faces.append(deepcopy(faces[-1]))
        check = helper["chamfer_carriers"]
        check(faces, report)
        with (patch.dict(report["check_report"]["entity_counts"], surfaces=14),
              patch.dict(faces[0]["carrier"], surface="sldprt:brep:surf#14"),
              self.assertRaises(ValueError)):
            check(faces, report)
        for record, change in [(step, dict(CONICAL_SURFACE=1)), (step, dict(CYLINDRICAL_SURFACE=4)),
                               (faces[-1]["carrier"], dict(surface="sldprt:brep:surf#15")),
                               (faces[0]["carrier"], dict(surface="sldprt:brep:surf#14")),
                               (faces[2]["carrier"], dict(placement={"class": "unknown"}))]:
            with patch.dict(record, change), self.assertRaises(ValueError):
                check(faces, report)

    def test_10000_solid_only_allows_verified_sketch_diagnostics(self):
        self.solidworks()
        primary = self.source["identity"]["dialects"]["primary"]
        primary.update(dialect="sldprt:sw-version-pre-12000",
                       declared=dict(storage_version="10000", sw_version="10000"))
        code = self.source["losses"][0]["code"]["value"]
        code["kind"] = "feature_history_retained"
        self.assertFalse(supported(self.report, "sldprt", legacy=True))
        code.update(kind="decode_diagnostic", code="design.sketch-relation-native")
        self.assertTrue(supported(self.report, "sldprt", legacy=True))
        self.assertFalse(supported(self.report, "sldprt"))
        code.update(code="design.configuration-suppression-unread")
        self.assertFalse(supported(self.report, "sldprt", legacy=True))

    def test_compound_gear_profiles_must_belong_to_the_same_archive(self):
        self.solidworks()
        primary = self.source["identity"]["dialects"]["primary"]
        primary.update(dialect="sldprt:sw-version-pre-12000",
                       declared=dict(storage_version="10000", sw_version="10000"))
        self.model.update(faces=292, tessellations=292, surfaces=292, edges=867, curves=867,
                          vertices=578, points=578, loops=295, coedges=1734, pcurves=1734,
                          procedural_curves=0, procedural_surfaces=0)
        self.model.update({"design.features": 10, "design.sketches": 3, "native.sldprt.features": 29})
        self.step.update(ADVANCED_FACE=292, EDGE_LOOP=295, EDGE_CURVE=867,
                         ORIENTED_EDGE=1734, VERTEX_POINT=578)
        items = self.report["export"]["losses"]
        for i in range(6, 292):
            item = deepcopy(items[0])
            item["message"] = f"tessellation 'sldprt:displaylist:record#10:{i}' requires an AP242 target;"
            items.append(item)
        cut = loss("sldprt", "feature.extrude-cut-assumed")
        profiles = loss("sldprt", "design.extrude-profile-unchecked", "info")
        self.source["losses"] = [cut, profiles, loss("sldprt", "design.sketch-helper-left-out"),
                                 loss("sldprt", "design.sketch-relation-native")]
        for item in self.source["losses"]:
            item["code"]["value"]["kind"] = "feature_history_retained" if item is cut else "decode_diagnostic"
        cut["message"] = ("1 moICE_c extrusion(s) write form code 11 in every lane and state their Boolean "
                          "operation by no type token or trailer: sldprt:model:feature#10:1. Assumed: they "
                          "subtract, as most moICE_c form codes that state an operation do.")
        profiles["message"] = ('2 extrudes pick their whole sketch, whose closed regions the decoder did '
                               'not compare with the stored profile: sldprt:model:feature#10:2 "Boss-Extrude1" '
                               '(no stored profile loop), sldprt:model:feature#10:0 "Boss-Extrude2" '
                               '(no stored profile loop)')
        self.assertTrue(supported(self.report, "sldprt", legacy=True, gear=True))
        self.assertFalse(supported(self.report, "sldprt", legacy=True))
        self.assertFalse(supported(self.report, "sldprt", legacy=True, sketch=True))
        for before, after in [("#10:0", "#11:0"), ("#10:2", "#10:1"), ("no stored", "different")]:
            with patch.dict(profiles, message=profiles["message"].replace(before, after)):
                self.assertFalse(supported(self.report, "sldprt", legacy=True, gear=True))
        for record, change in [(self.model, {"design.sketches": 2}), (profiles, {"severity": "warning"}),
                               (profiles["code"]["value"], {"code": "design.extrude-profile-differs"})]:
            with patch.dict(record, change):
                self.assertFalse(supported(self.report, "sldprt", legacy=True, gear=True))

    def test_block_profile_notes_must_exclude_a_change_to_the_solid(self):
        boss = loss("sldprt", "design.extrude-profile-unchecked", "info")
        cut = loss("sldprt", "design.extrude-profile-differs")
        boss["message"] = ('1 extrudes pick their whole sketch, whose closed regions the decoder did '
                           'not compare with the stored profile: sldprt:model:feature#10:1 '
                           '"Boss-Extrude2" (a curve the check cannot place)')
        cut["message"] = ('1 extrudes pick their whole sketch, whose closed regions differ from the profile '
                          'the decoder read from the stored records: sldprt:model:feature#10:2 "Cut-Extrude1" '
                          '(only internal edges inside the stored profile, the same solid; dangling curves '
                          'or curve ends, which close no region)')
        notes = [boss, cut, loss("sldprt", "design.sketch-helper-left-out"),
                 loss("sldprt", "design.sketch-relation-native")]
        verify = helper["block_history"]
        self.assertTrue(verify(notes))
        for before, after in [("#10:2", "#12:2"), ("#10:2", "#10:1"), ("same", "other"),
                              ("no region", "a region")]:
            with patch.dict(cut, message=cut["message"].replace(before, after)):
                self.assertFalse(verify(notes))
        self.assertFalse(verify(notes[1:]))
        self.assertFalse(verify(notes + [cut]))

    def test_block_requires_four_posts_and_three_closed_blind_holes(self):
        def qty(value, unit):
            return dict(status="measured", unit=unit, value=value)

        def box(x, y, z, u, v, w):
            return dict(status="measured", kind="tight", unit="mm",
                        min=dict(x=x, y=y, z=z), max=dict(x=u, y=v, z=w))

        faces = []

        def plane(bounds, area, normal=(0, 1, 0)):
            params = dict(normal=qty(dict(zip("xyz", normal)), "1"))
            faces.append(dict(sense="forward", measures=dict(bbox=bounds, area=qty(area, "mm2")),
                              carrier=dict(placement={"class": "identity"}, kind="plane", parameters=params)))

        plane(box(-6, 0, -4, 6, 0, 4), 96, (0, -1, 0))
        plane(box(-6, 5, -4, 6, 5, 4), 96-7*math.pi/4)
        for sign in (-1, 1):
            plane(box(6*sign, 0, -4, 6*sign, 5, 4), 40, (sign, 0, 0))
            plane(box(-6, 0, 4*sign, 6, 5, 4*sign), 60, (0, 0, sign))
        for x, z in [(4, 3), (4, -3), (-4, 3), (-4, -3), (-2, 0), (0, 0), (2, 0)]:
            end = 6 if z else 2
            plane(box(x-.5, end, z-.5, x+.5, end, z+.5), math.pi/4)
            params = dict(axis_direction=qty(dict(x=0, y=1, z=0), "1"), radius=qty(.5, "mm"),
                          axis_point=qty(dict(x=x, y=end, z=z), "mm"))
            measures = dict(bbox=box(x-.5, min(5, end), z-.5, x+.5, max(5, end), z+.5),
                            area=qty(math.pi*abs(end-5), "mm2"))
            faces.append(dict(sense="forward" if z else "reversed", measures=measures,
                              carrier=dict(placement={"class": "identity"}, kind="cylinder", parameters=params)))
        body = dict(bbox=box(-6, 0, -4, 6, 6, 4), volume=qty(480-5*math.pi/4, "mm3"))
        verify = helper["block_sections"]
        verify(faces, body)
        for record, change in [(body["volume"], dict(value=480)), (faces[0], dict(sense="reversed")),
                               (faces[-1], dict(sense="forward")), (faces[-2]["measures"], dict(bbox=body["bbox"])),
                               (faces[7]["carrier"]["parameters"]["radius"], dict(value=.4))]:
            with patch.dict(record, change), self.assertRaises(ValueError):
                verify(faces, body)
        with self.assertRaises(ValueError):
            verify(faces[:-2] + [faces[14], faces[-1]], body)

    def test_compound_gear_requires_both_wheels_and_one_coaxial_cut(self):
        def box(a, b):
            return dict(status="measured", kind="tight", unit="mm",
                        min=dict(x=-5, y=-5, z=a), max=dict(x=5, y=5, z=b))

        def face(a, b, radius=None, offset=0):
            axial = a == b or radius is not None
            direction = dict(status="measured", unit="1", value=dict(x=int(not axial), y=0, z=int(axial)))
            if radius is None:
                carrier = dict(kind="plane", parameters=dict(normal=direction))
            else:
                params = dict(axis_direction=direction, radius=dict(status="measured", unit="mm", value=radius),
                              axis_point=dict(status="measured", unit="mm", value=dict(x=offset, y=0)))
                carrier = dict(kind="cylinder", parameters=params)
            measures = dict(bbox=box(a, b))
            if radius and a < 0 < b:
                measures["bbox"]["min"].update(x=-radius, y=-radius)
                measures["bbox"]["max"].update(x=radius, y=radius)
                measures["area"] = dict(status="measured", unit="mm2", value=math.tau*radius*(b-a))
            return dict(carrier=carrier | {"placement": {"class": "identity"}}, measures=measures)

        verify = helper["gear_sections"]
        high = math.nextafter(2, 3)
        body = dict(bbox=box(-3, high))
        faces = [face(z, z) for z in (-3, 0, 2)] + [face(-3, high, .6)]
        faces[2]["measures"]["bbox"]["max"]["z"] = high
        for a, b, n, r in [(-3, 0, 8, 1), (0, 2, 40, 4)]:
            for _ in range(n):
                faces.extend([face(a, b), face(a, b), face(a, b, r, 5e-16), face(a, b, r+.5),
                              face(a, b, .4, r), face(a, b, .4, r)])
        verify(faces, body)
        bore = faces[3]
        direction = bore["carrier"]["parameters"]["axis_direction"]["value"]
        with patch.dict(direction, x=.001), self.assertRaises(ValueError):
            verify(faces, body)
        for field in [bore["carrier"]["parameters"]["radius"], bore["measures"]["area"]]:
            with patch.dict(field, value=field["value"]+.001), self.assertRaises(ValueError):
                verify(faces, body)
        for i, bad in [(0, face(0, 0)), (3, face(-3, 2, .6, .001)), (3, face(-3, 0, .6)),
                       (4, face(0, 2)), (6, face(-3, 0, 1.001)), (7, face(-3, 0, 4)),
                       (8, face(-3, 0, .4)), (2, face(2, 2)), (3, face(-3, 2, .6)),
                       (52, face(0, high))]:
            with self.subTest(i=i), self.assertRaises(ValueError):
                verify(faces[:i] + [bad] + faces[i+1:], body)

    def test_coplanar_faces_require_individual_trim_checks(self):
        area = dict(status="measured", value=12, unit="mm2")
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=0, y=0, z=0), max=dict(x=3, y=4, z=0))
        faces = [dict(face=i, body="solid", status="measured", orientation=dict(consistent=True),
                      carrier=dict(kind="plane", analytic=True), measures=dict(bbox=box, area=area),
                      caveats=[]) for i in range(6)]
        result = dict(measure=dict(faces=faces))
        self.step["PLANE"] = 5

        def checks(shared=True):
            return helper["face_checks"](result, self.report, "solid", {}, False, shared_planes=shared)

        self.assertEqual(checks().count("plane 12 "), 6)
        with self.assertRaises(ValueError):
            checks(False)
        for record, change in [(faces[1], dict(face=0)), (faces[2], dict(body="other")),
                               (faces[4]["carrier"], dict(kind="cone")), (self.step, dict(PLANE=0)),
                               (self.step, dict(PLANE=7)), (box, dict(kind="conservative"))]:
            with self.subTest(change=change), patch.dict(record, change), self.assertRaises(ValueError):
                checks()

    def test_single_cone_trim_is_opt_in_and_counted_separately(self):
        area = dict(status="measured", value=12, unit="mm2")
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=0, y=0, z=0), max=dict(x=3, y=4, z=1))
        angle = dict(status="measured", value=0.5, unit="rad")
        faces = [dict(face=i, body="solid", status="measured", orientation=dict(consistent=True),
                      carrier=dict(kind="plane", analytic=True), measures=dict(bbox=box, area=area),
                      caveats=[]) for i in range(6)]
        faces[0]["carrier"] = dict(kind="cone", analytic=True, parameters=dict(half_angle=angle))
        self.step.update(PLANE=5, CONICAL_SURFACE=1)
        args = (dict(measure=dict(faces=faces)), self.report, "solid", {}, False)
        with self.assertRaises(ValueError):
            helper["face_checks"](*args)
        self.assertTrue(helper["face_checks"](*args, expected_cones=1).startswith("cone 0.5 "))
        with patch.dict(faces[1], carrier=faces[0]["carrier"]), patch.dict(self.step, PLANE=4, CONICAL_SURFACE=2):
            self.assertEqual(helper["face_checks"](*args, expected_cones=2).count("cone 0.5 "), 2)
            with self.assertRaises(ValueError):
                helper["face_checks"](*args, expected_cones=1)
        for target, change in [(self.step, dict(CONICAL_SURFACE=2)), (angle, dict(unit="deg")),
                               (self.step, dict(PLANE=6)), (faces[1], dict(carrier=faces[0]["carrier"]))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                helper["face_checks"](*args, expected_cones=1)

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

    def test_twin_pin_pitch_is_checked_against_independent_offset_and_symmetry(self):
        pitch = runpy.run_path(str(Path(__file__).parents[1] / "tools/inventor_pitch.py"))
        check = pitch["_check_centers"]
        axis = dict(direction=[0, -1], origin=[0, 0])
        line = dict(start=dict(u=0, v=4), end=dict(u=0, v=-4))
        centers = {26: (0, 0), 86: (-1.5, 0), 93: (1.5, 0)}
        check(axis, line, centers, 1.5, 3)
        for offset, recorded in [(1.4, 3), (1.5, 2.9), (1.4, 2.8)]:
            with self.assertRaises(ValueError):
                check(axis, line, centers, offset, recorded)
        # A translated pair has the right pitch but the wrong symmetry axis.
        with patch.dict(centers, {86: (-1, 0), 93: (2, 0)}), self.assertRaises(ValueError):
            check(axis, line, centers, 1.5, 3)
        with patch.dict(axis, origin=[0.1, 0]), self.assertRaises(ValueError):
            check(axis, line, centers, 1.5, 3)

    def test_twin_pin_formula_exception_is_only_a_candidate_for_the_checked_layout(self):
        self.inventor()
        self.step.update(PLANE=4, CYLINDRICAL_SURFACE=3, CIRCLE=6, ADVANCED_FACE=7,
                         EDGE_LOOP=12, EDGE_CURVE=6, ORIENTED_EDGE=12, VERTEX_POINT=6)
        self.model.update(faces=7, edges=6, vertices=6, loops=12, coedges=12, surfaces=7,
                          curves=6, points=6, pcurves=0, procedural_curves=0, procedural_surfaces=0)
        self.model.update({"native.inventor.feature_history_states": 2, "native.inventor.history_states": 2,
                           "design.features": 11, "design.parameters": 8, "design.evaluations": 1,
                           "design.sketch_constraints": 20, "design.sketch_entities": 17, "design.sketches": 2})
        note = loss("inventor", "parameter.formula-value-mismatch")
        note["message"] = ("Transferred 1 Inventor parameter(s) with their stored value as a literal expression: "
                           "the stored formula does not reproduce the stored value within 1e-9 relative.")
        note["code"]["value"]["kind"] = "parametric_record_omitted"
        warnings = [note]
        for namespace, code, severity, kind in helper["INVENTOR_RSE"]:
            item = loss(namespace, code, severity)
            item["code"]["value"]["kind"] = kind
            warnings.append(item)
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(note, dict(message="two unresolved values")),
                               (note["code"]["value"], dict(kind="geometry_not_transferred")),
                               (self.step, dict(CIRCLE=5)), (self.model, dict(procedural_curves=1)),
                               (self.model, {"design.parameters": 9}), (self.source, dict(losses=warnings+[note])),
                               (self.source, dict(losses=[note, warnings[1], warnings[1]]))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_body_link_requires_complete_diagnostics_and_analytic_faces(self):
        self.inventor()
        self.step.update(PLANE=2, CYLINDRICAL_SURFACE=4)
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.append(item)
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        with patch.dict(self.step, CYLINDRICAL_SURFACE=3):
            self.assertFalse(supported(self.report, "ipt"))
        for item in warnings:
            with patch.dict(item["code"]["value"], kind="geometry_not_transferred"):
                self.assertFalse(supported(self.report, "ipt"))
        with patch.dict(self.source, losses=warnings + [warnings[0]]):
            self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_body_link_must_select_the_current_body_and_history(self):
        active = dict(segment_version_major=24, segment_token="kernel", schema=43, selected_key=0x80000005,
                      history_reference=0x80000006, record_ordinal=4, header_state=0, delta_state=9)
        ref = dict(index=4, qualified=False)
        prop = dict(id="inventor:pmdc:feature-property#model-8", segment_token="model", record_ordinal=8,
                    save_version_major=24, type_id="474d8790d011f8d10008cabc0663dc09",
                    kind=dict(form="surface_body", body=ref))
        link = dict(id="inventor:pmdc:kernel-entity-link#kernel-2", segment_token="kernel", record_ordinal=2,
                    save_version_major=24, type_id="21750fccd1112780e38619962259017a", selection_source=2,
                    state=0, entity_type=43, entity_id=82, body=dict(index=5, qualified=True))
        source = dict(id="inventor:pmdc:feature#model-12", segment_token="model", record_ordinal=12,
                      save_version_major=24, state=0, header=dict(source_index=17))
        kind = "InventorClass:" + "0"*32
        history = dict(kind="native:" + kind, status="bound", source_index=17, feature=source["id"],
                       state_before=0, state_after=dict(ordinal=1, state_id=9))
        native = dict(
            pm_dc_model_roots=[dict(segment_token="model", save_version_major=24, brep_segment="PmBRepSegment")],
            segment_meta=[dict(kind="pm_brep", id="inventor:rse:segment-meta#kernel", display_name="PmBRepSegment")],
            active_carrier=[active], body_native_keys=[dict(asm_body_key=82, body_ordinal=0, body="solid")],
            property_set_issues=[], pm_dc_feature_properties=[prop], pm_dc_kernel_entity_links=[link],
            body_wrapper_links=[dict(wrapper=prop["id"], reference=ref, link=link["id"])],
            pm_dc_features=[source], feature_history_states=[history], history_states=[dict(ordinal=1, identifier=9)])
        feature = dict(id="inventor:design:feature#model-12", native_ref=source["id"],
                       suppressed=dict(kind="literal", value=False),
                       definition=dict(operation=dict(kind="native", value=dict(kind="inventor:" + kind))))
        others = [dict(definition=dict(operation=dict(kind=k))) for k in ["datum"]*7 + ["sketch"]]
        doc = dict(native=dict(inventor=native), design=dict(features=[feature, *others]))
        messages = {
            "feature.result-body-assumed": "Feature inventor:design:feature#model-12 result is read as "
                                           "the sole body solid of naming-bound history state 1.",
            "feature.operation-graph-open": "1 typed Inventor feature record(s) have an operation graph that is "
                "not closed: each is retained as a native record, has no history placement, has a chamfer edge "
                "group that is unresolved, or is typed with a native profile or section selection.",
            "feature.native-class-unrecognized": "Retained 1 feature(s) of unrecognized feature-label class "
                                                 + "0"*32 + " as native.",
            "metadata.property-unmapped": "Retained 1 property value(s) without neutral metadata mapping.",
        }
        items = [dict(loss("inventor", k), message=v) for k, v in messages.items()]
        report = dict(decode_report=dict(losses=items), export=dict(census=dict(counts={})))
        verify = blends["verify_wrapper"]
        self.assertEqual(verify(doc, report), 24)
        for record, change in [(active, dict(delta_state=8)), (link, dict(entity_id=81)),
                               (link, dict(body=dict(index=5, qualified=False))),
                               (source, dict(state=1)), (history, dict(status="unknown")),
                               (native, dict(history_states=native["history_states"]*2)),
                               (items[0], dict(message=items[0]["message"] + " The stored result key is absent."))]:
            with patch.dict(record, change), self.assertRaises(ValueError):
                verify(doc, report)

        # A second feature changes the carrier ordinal, its kernel link
        # and both summary diagnostics, not just the final state ID.
        active.update(record_ordinal=5, selected_key=0x80000006, history_reference=0x80000007, delta_state=11)
        link["body"]["index"] = 6
        second = dict(source, id="inventor:pmdc:feature#model-13", record_ordinal=13, header=dict(source_index=35))
        native["pm_dc_features"].append(second)
        native["history_states"].append(dict(ordinal=3, identifier=11))
        native["feature_history_states"].append(dict(history, feature=second["id"], source_index=35,
                                                     state_before=2, state_after=dict(ordinal=3, state_id=11)))
        doc["design"]["features"].insert(1, dict(feature, id="inventor:design:feature#model-13",
                                                 native_ref=second["id"]))
        items[1]["message"] = items[1]["message"].replace("1 typed", "2 typed")
        items[2]["message"] = items[2]["message"].replace("1 feature", "2 feature")
        items.append(dict(items[0], message=items[0]["message"].replace("-12", "-13").replace("state 1", "state 3")))
        self.assertEqual(verify(doc, report, count=2), 24)
        for target, change in [(active, dict(delta_state=9)), (link["body"], dict(index=5)),
                               (items[-1], dict(message=items[0]["message"])),
                               (history, dict(state_after=dict(ordinal=1, state_id=10)))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(doc, report, count=2)

        first, last = native["history_states"]
        for i, binding in enumerate(native["feature_history_states"], 12):
            binding["id"] = f"inventor:pmdc:feature-history-state#model-{i}"
        first.update(id="inventor:history:state#1")
        before, after = [dict(kind="feature", value=f["id"]) for f in doc["design"]["features"][:2]]
        at = dict(kind="after", value=after)
        current = dict(at=at, bodies=["solid"], poses=[], status="current", native_ref="inventor:history:state#4")
        scope = dict(definition="inventor:document:product#root", roots=["root"], current=[current])
        timeline = dict(id="root", kind="timeline", members=[before, after])
        prior = dict(kind="state", value=dict(kind="after", value=before))
        evaluation = dict(native_ref=first["id"], scope=scope["definition"], status="current", of=prior,
                          content=dict(base=dict(kind="current", value=at)))
        doc["design"].update(scopes=[scope], containers=[dict(kind="ordered", value=timeline)],
                             evaluations=[evaluation])
        with patch.dict(last, ordinal=4, identifier=0, id=current["native_ref"]):
            with self.assertRaises(ValueError):
                verify(doc, report, count=2)
            with patch.dict(report["export"]["census"]["counts"], CONICAL_SURFACE=2):
                self.assertEqual(verify(doc, report, count=2), 24)
                for target, change in [(active, dict(delta_state=10)), (current, dict(bodies=[])),
                                       (last, dict(identifier=11)), (current, dict(native_ref=first["id"])),
                                       (timeline, dict(members=[after, before])), (evaluation, dict(status="stale"))]:
                    with patch.dict(target, change), self.assertRaises(ValueError):
                        verify(doc, report, count=2)

        active.update(record_ordinal=6, selected_key=0x80000007, history_reference=0x80000008, delta_state=14)
        link["body"]["index"] = 7
        third = dict(source, id="inventor:pmdc:feature#model-14", record_ordinal=14, header=dict(source_index=52))
        native["pm_dc_features"].append(third)
        native["history_states"].append(dict(ordinal=5, identifier=14))
        native["feature_history_states"].append(dict(history, feature=third["id"], source_index=52,
                                                     state_before=4, state_after=dict(ordinal=5, state_id=14)))
        features = doc["design"]["features"]
        features.insert(2, dict(feature, id="inventor:design:feature#model-14", native_ref=third["id"]))
        features.extend([others[-1]]*2)
        items[1]["message"] = items[1]["message"].replace("2 typed", "3 typed")
        items[2]["message"] = items[2]["message"].replace("2 feature", "3 feature")
        items.append(dict(items[0], message=items[0]["message"].replace("-12", "-14").replace("state 1", "state 5")))
        self.assertEqual(verify(doc, report, count=3), 24)
        for target, change in [(active, dict(delta_state=11)), (link["body"], dict(index=6)),
                               (items[-1], dict(message=items[-2]["message"])),
                               (native["history_states"][1], dict(identifier=14))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(doc, report, count=3)

    def test_cone_slot_checks_the_whole_curve_not_only_its_endpoints(self):
        # Rational section of x² + y² = (5-z)² by x=3, with t from 1/2 to 1/3.
        poles = [dict(point=dict(x=3, y=y, z=z), weight=w)
                 for y, z, w in [(-4, 0, 1.5), (-3, .8, 5/3), (-2.25, 1.25, 16/9)]]
        curve = dict(kind="nurbs", degree=2, periodic=False, knots=[0]*3+[1]*3,
                     poles=dict(kind="rational", points=poles))
        ends = [p["point"].copy() for p in poles[::2]]

        def verify():
            blends["cone_trim"](curve, [0, 1], ends, 3, 5, 1, 1.25)

        verify()
        for target, change in [(poles[1], dict(weight=1.6)), (poles[1]["point"], dict(y=-3.01)),
                               (poles[1]["point"], dict(x=3.01)), (ends[1], dict(z=1)),
                               (curve, dict(periodic=True)), (curve, dict(knots=[0]*3+[2]*3))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify()

    def test_inclined_cone_trim_requires_the_entire_bottom_intersection(self):
        # At z=0 this cone gives x² = 1.2y + 2.6. The middle control
        # point lies off the cone even though the entire curve lies on it.
        cone = dict(origin=dict(x=0, y=0, z=1), axis=dict(x=0, y=.8, z=.6),
                    radius=2.25, half_angle=math.atan(.75))
        poles = [dict(point=dict(x=x, y=y, z=0), weight=1)
                 for x, y in [(-.5, -47/24), (0, -57/24), (.5, -47/24)]]
        curve = dict(kind="nurbs", degree=2, periodic=False, knots=[.1]*3+[.9]*3,
                     poles=dict(kind="rational", points=poles))
        ends = [p["point"].copy() for p in poles[::2]]

        def verify():
            blends["intake_trim"](curve, [.1, .9], ends, cone)

        verify()
        for target, change in [(poles[1], dict(weight=.99)), (poles[1]["point"], dict(y=-3.01)),
                               (poles[1]["point"], dict(z=.01)), (cone, dict(radius=2.24)),
                               (ends[0], dict(x=1)), (curve, dict(knots=[0]*3+[1]*3))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify()

    def test_untrimmed_ring_distinguishes_generated_seams_from_source_edges(self):
        self.inventor()
        self.model.update(faces=1, surfaces=1, loops=0, edges=0, coedges=0, points=0, vertices=0,
                          curves=0, pcurves=0, procedural_curves=0, procedural_surfaces=0, subds=0)
        self.step.pop("ORIENTED_EDGE")
        self.step.update(ADVANCED_FACE=1, TOROIDAL_SURFACE=1, VERTEX_POINT=1, EDGE_CURVE=2, EDGE_LOOP=1,
                         FACE_OUTER_BOUND=1, CIRCLE=2, SEAM_CURVE=2, SEAM_EDGE=4, PCURVE=4)
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_RING"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.append(item)
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings[:-1])), (self.model, dict(edges=2)),
                               (self.model, dict(coedges=4)), (self.model, dict(pcurves=1)),
                               (self.step, dict(SEAM_EDGE=3)), (self.step, dict(ORIENTED_EDGE=4)),
                               (self.step, dict(VERTEX_LOOP=1)), (self.step, dict(TOROIDAL_SURFACE=0))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_ring_closes_both_periods_with_shared_vertices(self):
        mesh = blends["ring_mesh"]
        _, header, data = mesh(4, 1).split(b"\n", 2)
        triangles, count, _, unit, scale = header.split()
        self.assertEqual(unit, b"mm")
        self.assertEqual(int(triangles), 2*int(count))
        end = 24*int(count)
        for x, y, z, nx, ny, nz in struct.iter_unpack("<6f", data[:end]):
            radial = math.hypot(x, z)
            self.assertAlmostEqual(math.hypot(radial*float(scale)-4, y*float(scale)), 1, places=6)
            self.assertAlmostEqual(nx*x/radial+nz*z/radial, radial*float(scale)-4, places=6)
            self.assertAlmostEqual(ny, y*float(scale), places=6)
        edges = set()
        for a, b, c in struct.iter_unpack("<3I", data[end:]):
            self.assertLess(max(a, b, c), int(count))
            edges.update(((a, b), (b, c), (c, a)))
        self.assertEqual(len(edges), 3*int(triangles))
        self.assertTrue(all(a != b and (b, a) in edges for a, b in edges))
        for radii in [(1, 1), (2, 0), (101, 1), (math.inf, 1)]:
            with self.assertRaises(ValueError):
                mesh(*radii)

    def test_incomplete_inventor_sector_stops_before_conversion(self):
        with patch.object(Path, "stat", return_value=Mock(st_size=4095)), patch("subprocess.run") as run:
            with self.assertRaises(SystemExit):
                helper["preview"]("ipt")
            run.assert_not_called()

    def test_inventor_two_state_washer_requires_both_history_diagnostics(self):
        self.inventor()
        self.step.update(PLANE=2, CYLINDRICAL_SURFACE=2, TOROIDAL_SURFACE=2,
                         EDGE_LOOP=12, EDGE_CURVE=6, ORIENTED_EDGE=12, VERTEX_POINT=6)
        self.model.update(procedural_curves=0, procedural_surfaces=0, loops=12, edges=6, coedges=12, vertices=6)
        for key in ("feature_history_states", "history_states"):
            self.model["native.inventor." + key] = 2
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.append(item)
            if name == "feature.result-body-assumed":
                second = deepcopy(item)
        self.source["losses"] = warnings + [second]
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings)),
                               (self.model, {"native.inventor.history_states": 1}),
                               (self.step, dict(TOROIDAL_SURFACE=1)),
                               (self.model, dict(procedural_curves=1))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

        extra = loss("inventor", "feature.edge-inventory-unavailable")
        extra["code"]["value"]["kind"] = "feature_history_retained"
        self.source["losses"].append(extra)
        self.step["CIRCLE"] = 6
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.step, dict(CIRCLE=5)), (extra, dict(severity="error")),
                               (extra["code"]["value"], dict(kind="geometry_not_transferred")),
                               (self.source, dict(losses=self.source["losses"] + [extra]))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_coupling_edge_inventory_requires_a_local_boolean(self):
        refs = [None]*12 + [dict(index=80, qualified=True)]
        empty = [None]*12 + [dict(index=0, qualified=False)]
        prop = dict(segment_token="a", id="inventor:pmdc:feature-property#a-79",
                    record_ordinal=79, save_version_major=24, type_id="284d8790d011f8d10008cabc0663dc09",
                    kind=dict(form="boolean", name="", name_value=0, value=False))
        native = dict(pm_dc_features=[dict(segment_token="a", properties=dict(references=r))
                                      for r in (refs, empty)], pm_dc_feature_properties=[prop])
        note = dict(message="The edge-naming and stored-edge joins have no archive records: archive.")
        verify = blends["coupling_history"]
        verify(native, note)
        for target, change in [(refs[12], dict(index=79)), (empty[12], dict(index=80)),
                               (prop, dict(segment_token="b")), (prop["kind"], dict(value=True)),
                               (prop["kind"], dict(form="edge")), (prop["kind"], dict(value=0)),
                               (note, dict(message="unknown")),
                               (native, dict(pm_dc_feature_properties=[prop, prop]))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(native, note)

    def test_elbow_has_two_distinct_version_23_inventory_flags(self):
        props = [dict(segment_token="s", id=f"inventor:pmdc:feature-property#s-{i}",
                      record_ordinal=i, save_version_major=23, type_id="284d8790d011f8d10008cabc0663dc09",
                      kind=dict(form="boolean", name="", name_value=0, value=False)) for i in (10, 12)]
        refs = [dict(index=i, qualified=bool(i)) for i in (11, 13, 0, 0)]
        native = dict(pm_dc_features=[dict(segment_token="s", properties=dict(references=[None]*12+[r]))
                                      for r in refs], pm_dc_feature_properties=props)
        note = dict(message="The edge-naming and stored-edge joins have no archive records: archive.")
        verify = blends["coupling_history"]
        verify(native, note, elbow=True)
        for obj, change in [(props[1], dict(save_version_major=24)), (refs[1], dict(index=11)),
                            (refs[0], dict(qualified=False)), (refs[2], dict(index=13))]:
            with patch.dict(obj, change), self.assertRaises(ValueError):
                verify(native, note, elbow=True)

    def test_elbow_requires_two_tangent_legs_and_matching_bend_radii(self):
        c = .5**.5

        def point(x, y, z=0):
            return dict(x=x, y=y, z=z)

        def cylinder(origin, axis, radius):
            return dict(kind="cylinder", origin=origin, axis=axis, radius=radius)

        def torus(center, axis, major, minor):
            return dict(kind="torus", center=center, axis=axis, major_radius=major, minor_radius=minor)

        x, diag, z = point(1, 0), point(c, c), point(0, 0, 1)
        a, b = point(0, 0), point(20.32*c, 20.32*(1-c))
        end = point(25.4*c, 20.32-15.24*c)
        values = [
            dict(kind="plane", origin=end, normal=point(-c, -c)),
            torus(point(-13.97, 0), x, 6.096, 1.27),
            dict(kind="plane", origin=point(-15.24, 0), normal=point(-1, 0)),
            torus(point(24.13*c, 20.32-16.51*c), point(-c, -c), 6.096, 1.27),
            cylinder(a, x, 7.366), cylinder(b, diag, 5.2705), cylinder(b, diag, 7.366),
            torus(point(0, 20.32), z, 20.32, 7.366), torus(point(0, 20.32), z, 20.32, 5.2705),
            cylinder(a, x, 5.2705),
        ]
        surfaces = {i: dict(geometry=dict(value=s)) for i, s in enumerate(values)}
        geometry = dict(faces=[dict(surface=i, sense="reversed" if i in (0, 5, 8, 9) else "forward")
                               for i in range(10)])
        body = dict(area=dict(value=2994.970889168425), volume=dict(value=2987.2216707863))
        verify = blends["check_elbow"]
        with patch.dict(verify.__globals__, check_rings=Mock()):
            verify(geometry, surfaces, body)
            for target, change in [(end, dict(z=0, x=10)), (b, dict(y=0)), (values[7], dict(major_radius=21)),
                                   (values[8], dict(minor_radius=5)), (values[3]["center"], dict(z=1)),
                                   (diag, dict(x=1)), (body["area"], dict(value=2994))]:
                with patch.dict(target, change), self.assertRaises(ValueError):
                    verify(geometry, surfaces, body)

    def test_coupling_requires_opposite_outer_rounds_and_matching_integrals(self):
        axis = dict(x=1, y=0, z=0)
        values = []
        for i, radius in enumerate((5.2705, 7.366)):
            values.extend([
                dict(kind="plane", origin=dict(x=i*28.575), normal=dict(axis, x=2*i-1)),
                dict(kind="cylinder", origin=dict(x=14.2875, y=0, z=0), axis=axis, radius=radius),
                dict(kind="torus", center=dict(x=(1.27, 27.305)[i], y=0, z=0), axis=axis,
                     major_radius=6.096, minor_radius=1.27),
            ])
        surfaces = {i: dict(geometry=dict(value=s)) for i, s in enumerate(values)}
        body = dict(area=dict(value=2383.269692275083), volume=dict(value=2346.3117417413))
        verify = blends["check_coupling"]
        verify(surfaces, body)
        for target, change in [(values[2]["center"], dict(x=27.305)), (values[5]["center"], dict(z=1)),
                               (values[2], dict(major_radius=6)), (values[5], dict(minor_radius=1)),
                               (values[1], dict(radius=5.28)), (axis, dict(y=1)),
                               (body["area"], dict(value=2383)), (body["volume"], dict(value=2346))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(surfaces, body)

    def test_shared_boundary_check_keeps_the_intake_cone_apex(self):
        apex = dict(x=1, y=2, z=3)
        cone = dict(origin=dict(x=1, y=2.8, z=3.6), axis=dict(x=0, y=.8, z=.6),
                    half_angle=math.pi/4, radius=1)
        geometry = dict(points=[dict(id=1, position=apex)], vertices=[dict(id=2, point=1)],
                        edges=[dict(id=3, carrier=dict(curve=4), ends=dict(start=2, end=2))],
                        loops=[dict(id=5, face=6, boundary=dict(kind="ring", coedges=[7]))],
                        coedges=[dict(id=7, owner_loop=5, edge=3, sense="reversed", radial_next=7, pcurves=[])])
        faces = {6: dict(id=6, surface=8, loops=dict(loops=[5]))}
        curves = {4: dict(geometry=dict(value=dict(kind="degenerate", point=apex.copy())))}
        args = (geometry, faces, {8: cone}, curves, {"degenerate": 4}, cone)
        blends["check_boundaries"](*args)
        with patch.dict(apex, z=3.1), self.assertRaises(ValueError):
            blends["check_boundaries"](*args)

    def test_rod_ellipse_checks_both_supports_beyond_short_trim(self):
        plane = dict(kind="plane", origin=dict(x=0, y=0, z=0),
                     normal=dict(x=-math.sqrt(.5), y=0, z=math.sqrt(.5)))
        cylinder = dict(kind="cylinder", origin=plane["origin"], axis=dict(x=0, y=0, z=1), radius=1)
        def point(t):
            return (math.cos(t), math.sin(t), math.cos(t))
        verify = blends["rod_incidence"]
        verify("ellipse", point, [plane, cylinder])
        for target, change in [(cylinder, dict(radius=2)), (plane["normal"], dict(x=math.sqrt(.5)))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify("ellipse", point, [plane, cylinder])
        # A wrong minor radius agrees at t=0 and nearly agrees at t=1e-6.
        with self.assertRaises(ValueError):
            verify("ellipse", lambda t: (math.cos(t), 1.01*math.sin(t), math.cos(t)), [plane, cylinder])

    def test_rod_requires_one_retained_relation_and_four_cones(self):
        self.inventor()
        self.step.update(PLANE=18, CYLINDRICAL_SURFACE=6, CONICAL_SURFACE=4, CIRCLE=20,
                         LINE=32, ELLIPSE=8, ADVANCED_FACE=28, EDGE_LOOP=38, EDGE_CURVE=60,
                         ORIENTED_EDGE=120, VERTEX_POINT=40)
        self.model.update(faces=28, edges=60, vertices=40, loops=38, coedges=120,
                          surfaces=28, curves=60, points=40, pcurves=0,
                          procedural_curves=0, procedural_surfaces=0)
        for key in ("feature_history_states", "history_states"):
            self.model["native.inventor." + key] = 5
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_ROD"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(5 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        relation, = helper["native_relations"](self.report)
        for target, change in [(self.source, dict(losses=warnings+[relation])),
                               (self.source, dict(losses=[w for w in warnings if w != relation])),
                               (self.step, dict(CONICAL_SURFACE=3)), (self.step, dict(ELLIPSE=7)),
                               (self.model, dict(procedural_curves=1))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_bell_candidate_requires_six_exact_curve_slots_and_eight_bound_states(self):
        self.inventor()
        self.step.update(PLANE=12, CYLINDRICAL_SURFACE=6, CONICAL_SURFACE=8, CIRCLE=25, LINE=15,
                         B_SPLINE_CURVE_WITH_KNOTS=6, ADVANCED_FACE=26, EDGE_LOOP=43, EDGE_CURVE=54,
                         ORIENTED_EDGE=108, VERTEX_POINT=39)
        self.model.update(faces=26, edges=54, vertices=39, loops=43, coedges=108, surfaces=26,
                          curves=46, points=39, pcurves=0, procedural_curves=6, procedural_surfaces=0)
        self.model.update({"native.inventor.feature_history_states": 8, "native.inventor.history_states": 8,
                           "native.inventor.pm_dc_pattern_features": 1, "native.inventor.pm_graphics_faces": 80})
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_ROD"] | {
                ("inventor", "feature.circular-pattern-operands-native", "warning", "feature_history_retained")}:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(8 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings[:-1])),
                               (self.step, dict(CONICAL_SURFACE=7)), (self.step, dict(VERTEX_LOOP=1)),
                               (self.model, dict(procedural_curves=5)),
                               (self.model, {"native.inventor.history_states": 9}),
                               (self.model, {"native.inventor.pm_dc_pattern_features": 0})]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_cover_round_uses_the_concave_quarter_not_a_full_torus(self):
        support = dict(center=dict(x=1, y=2, z=3), axis=dict(x=0, y=0, z=-1),
                       ref_direction=dict(x=-1, y=0, z=0), major_radius=5, minor_radius=-1)
        circles = [dict(kind="circle", center=dict(x=1, y=2, z=z), radius=r, axis=dict(x=0, y=0, z=sign))
                   for z, r, sign in ((3, 6, -1), (4, 5, 1))]
        area = 5*math.pi**2 + math.tau
        verify = blends["cover_round"]
        verify(support, circles, area)
        for target, change in [(support, dict(minor_radius=1)), (support["axis"], dict(z=1)),
                               (circles[1], dict(radius=6)), (circles[0]["center"], dict(z=2))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(support, circles, area)
        with self.assertRaises(ValueError):
            verify(support, circles, 5*math.tau**2)

    def test_clutch_shoe_candidate_requires_all_four_fits_and_seven_states(self):
        self.inventor()
        self.step.update(PLANE=7, CYLINDRICAL_SURFACE=21, TOROIDAL_SURFACE=20, CIRCLE=82, LINE=34,
                         B_SPLINE_CURVE_WITH_KNOTS=4, ADVANCED_FACE=54, EDGE_LOOP=60, EDGE_CURVE=126,
                         ORIENTED_EDGE=252, VERTEX_POINT=76)
        self.model.update(faces=54, edges=126, vertices=76, loops=60, coedges=252, surfaces=52,
                          curves=120, points=76, pcurves=0, procedural_curves=4, procedural_surfaces=0)
        self.model.update({"native.inventor.feature_history_states": 7, "native.inventor.history_states": 7,
                           "native.inventor.pm_graphics_faces": 180})
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(7 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings[:-1])), (self.step, dict(CIRCLE=81)),
                               (self.step, dict(B_SPLINE_CURVE_WITH_KNOTS=3)),
                               (self.model, dict(procedural_curves=5)), (self.model, dict(surfaces=48)),
                               (self.model, {"native.inventor.history_states": 6}),
                               (self.model, {"native.inventor.pm_graphics_faces": 179})]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_meridian_needs_two_historical_results_and_six_signed_rounds(self):
        self.inventor()
        self.step.update(CYLINDRICAL_SURFACE=1, CONICAL_SURFACE=22, TOROIDAL_SURFACE=13, CIRCLE=36,
                         EDGE_LOOP=72, EDGE_CURVE=36, ORIENTED_EDGE=72, ADVANCED_FACE=36, VERTEX_POINT=36)
        self.model.update(faces=36, edges=36, vertices=36, loops=72, coedges=72, surfaces=36,
                          curves=36, points=36, pcurves=0, procedural_curves=0, procedural_surfaces=0, subds=0)
        self.model.update({"native.inventor.feature_history_states": 3, "native.inventor.history_states": 3,
                           "design.features": 13, "design.parameters": 4,
                           "design.evaluations": 2, "design.sketches": 2})
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_COUPLING"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(2 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        note = loss("step", "geometry.analytic-surface-normalized")
        note["message"] = "6 signed or self-intersecting analytic surface(s) were normalized to positive STEP radii"
        self.report["export"]["losses"] = [note]
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(note, dict(message="unknown")), (self.report["export"], dict(losses=[note]*2)),
                               (self.source, dict(losses=warnings[:-1])), (self.step, dict(CIRCLE=35)),
                               (self.model, dict(procedural_curves=1)), (self.model, {"design.evaluations": 1})]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_rear_cover_requires_exactly_one_normalized_surface(self):
        self.inventor()
        self.step.update(PLANE=4, CYLINDRICAL_SURFACE=22, TOROIDAL_SURFACE=18, CIRCLE=78,
                         LINE=16, ADVANCED_FACE=44, EDGE_LOOP=62, EDGE_CURVE=96,
                         ORIENTED_EDGE=192, VERTEX_POINT=64)
        self.model.update(faces=44, edges=96, vertices=64, loops=62, coedges=192,
                          surfaces=44, curves=94, points=64, pcurves=0,
                          procedural_curves=0, procedural_surfaces=0)
        for key in ("feature_history_states", "history_states"):
            self.model["native.inventor." + key] = 5
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(5 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        note = loss("step", "geometry.analytic-surface-normalized")
        note["message"] = "1 signed or self-intersecting analytic surface(s) were normalized to positive STEP radii"
        self.report["export"]["losses"] = [note]
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(note, dict(message="unknown")), (self.report["export"], dict(losses=[note]*2)),
                               (self.step, dict(TOROIDAL_SURFACE=17)), (self.model, dict(procedural_curves=1)),
                               (self.model, {"native.inventor.history_states": 4})]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_intake_plate_requires_one_pole_and_five_history_bindings(self):
        self.inventor()
        self.step.update(PLANE=10, CYLINDRICAL_SURFACE=10, CONICAL_SURFACE=1, CIRCLE=18, ELLIPSE=4,
                         LINE=25, B_SPLINE_CURVE_WITH_KNOTS=1, VERTEX_LOOP=1, ADVANCED_FACE=22,
                         EDGE_LOOP=37, EDGE_CURVE=51, ORIENTED_EDGE=102, VERTEX_POINT=37)
        self.model.update(faces=22, edges=52, vertices=37, loops=38, coedges=103,
                          surfaces=21, curves=49, points=37, pcurves=0,
                          procedural_curves=1, procedural_surfaces=0)
        for key in ("feature_history_states", "history_states"):
            self.model["native.inventor." + key] = 5
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(5 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings[:-1])),
                               (self.model, {"native.inventor.history_states": 4}),
                               (self.step, dict(VERTEX_LOOP=0)), (self.step, dict(PLANE=11)),
                               (self.model, dict(procedural_curves=0)), (self.step, dict(ELLIPSE=3))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_three_state_collar_requires_two_solved_trims_and_complete_history(self):
        self.inventor()
        self.step.update(PLANE=4, CYLINDRICAL_SURFACE=1, CONICAL_SURFACE=1,
                         CIRCLE=4, LINE=6, B_SPLINE_CURVE_WITH_KNOTS=2)
        self.model.update(procedural_curves=2, procedural_surfaces=0)
        for key in ("feature_history_states", "history_states"):
            self.model["native.inventor." + key] = 3
        warnings = []
        for namespace, name, severity, kind in helper["INVENTOR_WRAPPER"]:
            item = loss(namespace, name, severity)
            item["code"]["value"]["kind"] = kind
            warnings.extend([item]*(3 if name == "feature.result-body-assumed" else 1))
        self.source["losses"] = warnings
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=warnings[:-1])),
                               (self.model, {"native.inventor.feature_history_states": 2}),
                               (self.step, dict(B_SPLINE_CURVE_WITH_KNOTS=1)),
                               (self.model, dict(procedural_surfaces=1))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_rounded_annulus_requires_matching_rims_and_mass(self):
        surfaces = {}
        axis = dict(x=0, y=0, z=1)
        for i, radius in enumerate((2, 6)):
            p = dict(x=1, y=3, z=2*i)
            surfaces[i] = dict(kind="plane", origin=p, normal=axis)
            surfaces[i+2] = dict(kind="cylinder", origin=p, axis=axis, radius=radius)
            surfaces[i+4] = dict(kind="torus", center=dict(x=1, y=3, z=1.5), axis=axis,
                                 major_radius=radius + (.5 if not i else -.5), minor_radius=.5)
        body = dict(area=dict(value=290.8058298915409), volume=dict(value=198.36516361647696))

        def verify():
            blends["check_washer"]({k: dict(geometry=dict(value=s)) for k, s in surfaces.items()}, body)

        verify()
        for target, change in [(surfaces[4], dict(major_radius=2.4)),
                               (surfaces[5], dict(minor_radius=.6)),
                               (surfaces[4]["center"], dict(y=4)),
                               (body["volume"], dict(value=200)), (body["area"], dict(value=291))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify()

    def test_thread_annotation_requires_one_note_and_one_cone(self):
        self.inventor()
        self.model["native.inventor.pm_dc_thread_definitions"] = 1
        self.step.update(PLANE=2, CYLINDRICAL_SURFACE=2, CONICAL_SURFACE=1)
        item = loss("inventor", "feature.thread-definition-partial")
        item["code"]["value"]["kind"] = "feature_history_retained"
        item["message"] = ("Transferred 1 Inventor thread annotation(s) with face selections that are native "
                           "or historical; class, unresolved sizing, handedness, and termination operands "
                           "remain native.")
        self.source["losses"] = [item]
        self.assertTrue(supported(self.report, "ipt"))
        for target, change in [(self.source, dict(losses=[item, item])),
                               (self.step, dict(CONICAL_SURFACE=2)), (self.step, dict(VERTEX_LOOP=1)),
                               (item, dict(message=item["message"] + " Missing faces.")),
                               (item["code"]["value"], dict(kind="geometry_not_transferred"))]:
            with patch.dict(target, change):
                self.assertFalse(supported(self.report, "ipt"))

    def test_thread_note_owner_and_input_collection_must_match(self):
        note = dict(save_version_major=23, segment_token="a", standard="Metric", designation="M8",
                    header=dict(owner=dict(index=4, qualified=True)))
        prop = dict(id="p", segment_token="a", save_version_major=23, record_ordinal=10,
                    kind=dict(family="face_collection"))
        source = dict(id="inventor:pmdc:feature#a-3", segment_token="a", save_version_major=23, record_ordinal=3,
                      properties=dict(references=[dict(index=11, qualified=True)]))
        face = dict(picks=dict(kind="unread"), at=dict(kind="input"), native=["p"])
        spec = dict(standard=dict(standard="Metric", size=dict(kind="literal", value="M8")))
        feature = dict(id="inventor:design:feature#a-3", native_ref=source["id"],
                       suppressed=dict(kind="literal", value=False),
                       definition=dict(operation=dict(kind="thread", value=dict(face=face, spec=spec))))
        features = [dict(definition=dict(operation=dict(kind="revolve"))), feature,
                    dict(definition=dict(operation=dict(kind="chamfer")))]
        native = dict(pm_dc_thread_definitions=[note], pm_dc_feature_properties=[prop], pm_dc_features=[source])
        doc = dict(native=dict(inventor=native), design=dict(features=features))
        verify = blends["verify_thread"]
        verify(doc)
        for target, change in [(note, dict(designation="M6")), (note["header"]["owner"], dict(index=2)),
                               (prop, dict(record_ordinal=3)), (source, dict(segment_token="b")),
                               (face, dict(at=dict(kind="output"))), (feature["suppressed"], dict(value=True))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(doc)

    def test_native_constraints_need_both_warnings_and_no_geometry_loss(self):
        self.inventor()
        self.model["design.sketch_constraints"] = 2
        self.step.update(PLANE=3, CYLINDRICAL_SURFACE=2)
        summary, detail = [loss("inventor", "sketch." + name + "-native")
                           for name in ("constraint-map", "design-constraint")]
        assumed = loss("inventor", "feature.result-body-assumed")
        for item in (summary, detail, assumed):
            item["code"]["value"]["kind"] = "feature_history_retained"
        self.source["losses"] = [summary, detail]
        self.assertTrue(supported(self.report, "ipt"))
        for extra in ([summary], [detail], [detail, detail], [summary, summary],
                      [summary, detail, assumed]):
            with patch.dict(self.source, losses=extra):
                self.assertFalse(supported(self.report, "ipt"))
        with patch.dict(detail["code"]["value"], kind="geometry_not_transferred"):
            self.assertFalse(supported(self.report, "ipt"))

    def test_symmetry_warning_matches_native_operands_and_sketch(self):
        self.model["design.sketch_constraints"] = 1
        name = "inventor:design:sketch-constraint#seg-9"
        ref = "inventor:pmdc:sketch-constraint#seg-9"
        entities = [dict(id=f"inventor:design:sketch-entity#seg-{i}", sketch="profile") for i in range(3)]
        kind = {k: dict(index=i, qualified=True) for i, k in enumerate(("first", "second", "axis"), 1)}
        kind["form"] = "symmetric"
        record = dict(id=ref, segment_token="seg", record_ordinal=9, save_version_major=22, kind=kind)
        value = dict(kind="inventor:symmetric", operands=[dict(kind="entity", value=e["id"]) for e in entities],
                     values=[])
        c = dict(id=name, native_ref=ref, sketch="profile", relation=dict(kind="native", value=value))
        doc = dict(design=dict(sketch_constraints=[c], sketch_entities=entities),
                   native=dict(inventor=dict(pm_dc_sketch_constraints=[record])))
        summary = loss("inventor", "sketch.constraint-map-native")
        summary["message"] = ("Transferred 1 Inventor sketch relation(s) as native relations with their "
                              "operands: the constraint maps stay native, their locus semantics outside "
                              "the solved solver hints unresolved.")
        detail = loss("inventor", "sketch.design-constraint-native")
        detail["message"] = (f"Sketch constraint {name} (inventor:symmetric): Native relation semantics "
                             "and source details without a typed home are not stated.")
        verify = blends["verify_symmetry"]
        verify(doc, self.report, [detail, summary])
        for target, change in [(kind["first"], dict(index=2)), (kind["axis"], dict(qualified=False)),
                               (record, dict(save_version_major=24)), (entities[2], dict(sketch="other")),
                               (value, dict(kind="inventor:parallel")), (summary, dict(message="unresolved")),
                               (detail, dict(message=detail["message"] + " Missing body."))]:
            with patch.dict(target, change), self.assertRaises(ValueError):
                verify(doc, self.report, [summary, detail])

    def test_only_parameter_display_units_can_request_extra_scale_checks(self):
        self.inventor()
        self.model["design.parameters"] = 12
        self.step.update(PLANE=4, CYLINDRICAL_SURFACE=2)
        item = loss("inventor", "parameter.display-unit-assumed")
        code = item["code"]["value"]
        code["kind"] = "parametric_record_omitted"
        message = ("Transferred 10 Inventor parameter(s) and 0 expression literal(s) "
                   "in an assumed display unit: the model-information property set states no unit code "
                   "for the dimension, a code no rule maps, or a code whose unit is not settled.")
        item["message"] = message
        self.source["losses"] = [item]
        self.assertTrue(supported(self.report, "ipt"))
        assumption = loss("inventor", "feature.result-body-assumed")
        assumption["code"]["value"]["kind"] = "feature_history_retained"
        for record, changes in [(item, dict(message=message.replace("0 expression", "1 expression"))),
                                (item, dict(message=message + " Extra assumption.")),
                                (code, dict(kind="geometry_not_transferred")),
                                (code, dict(code="parameter.display-unit-conflict")),
                                (self.model, {"design.parameters": 9}),
                                (self.source, dict(losses=[item, item])),
                                (self.source, dict(losses=[item, assumption]))]:
            with self.subTest(changes=changes), patch.dict(record, changes):
                self.assertFalse(supported(self.report, "ipt"))

    def test_inventor_scale_needs_unique_face_keys_and_centimetre_bounds(self):
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=0, y=0, z=0), max=dict(x=10, y=20, z=30))
        shell = dict(shell="outer", open_edges=[], open_edge_count=0, natural_edge_faces=[])
        body = dict(body="part", faces=2, bbox=box, shells=[shell], placement=dict(space="model"), caveats=[])
        measured = dict(bodies=[body], caveats=[], document=dict(bbox=box, work=dict(exhausted=False),
                                                                unavailable={}))
        active = dict(enabled=True, family="asm", state="selected", segment_version_major=24,
                      schema=43, segment_token="one", record_ordinal=6, selected_key=0x80000007)
        graphics = [dict(key=i, segment_token="graphics", parent_reference=3, surface_reference=10+i,
                         parent_reference_qualified=True, segment_version_major=24, flags=1178599424,
                         state=0, visibility_state=0, bounds=[0, 0, 0, 1, 2, 3]) for i in (1, 2)]
        native = dict(active_carrier=[active], body_native_keys=[dict(body="part", source_brep="Bone:record:6")],
                      face_native_keys=[dict(face=i, asm_face_key=i) for i in (1, 2)], pm_graphics_faces=graphics)
        carrier = dict(kind="cylinder", surface="shaft", placement={"class": "identity"}, analytic=True)
        entities = dict(faces=[dict(face=i, carrier=carrier, body="part", status="measured", caveats=[],
                                    orientation=dict(consistent=True), measures=dict(
                                        bbox=box, area=dict(status="measured", unit="mm2", value=15)))
                               for i in (1, 2)])
        geometry = dict(bodies=[dict(id="part", kind="solid")],
                        surfaces=[dict(id="shaft", geometry=dict(kind="solved", value=dict(kind="cylinder")))],
                        faces=[dict(id=i, shell="outer", surface="shaft") for i in (1, 2)])
        doc = dict(ir_version="11", fragment=False, source=dict(identity=self.source["identity"]),
                   units=dict(length="millimeter"), native=dict(inventor=native), geometry=geometry,
                   model=dict(product_definitions=[dict(kind="part", bodies=["part"])]))
        self.model["faces"] = 2
        self.step.update(PLANE=0, CYLINDRICAL_SURFACE=1)

        def verify():
            blends["verify_scale"](doc, self.report, measured, entities, helper["tight_bounds"])

        verify()
        args = (dict(measure=entities), self.report, "part", {}, False)
        with self.assertRaises(ValueError):
            helper["face_checks"](*args)
        self.assertEqual(helper["face_checks"](*args, shared_cylinders=True).count("cylinder"), 2)
        for record, change in [(active, dict(selected_key=0)), (doc["units"], dict(length="inch")),
                               (graphics[1], dict(bounds=[0, 0, 0, 10, 20, 30])),
                               (graphics[1], dict(parent_reference=4)), (graphics[1], dict(visibility_state=1)),
                               (graphics[1], dict(key=1)), (graphics[1], dict(surface_reference=11)),
                               (native, dict(pm_graphics_faces=graphics[:1])),
                               (native, dict(pm_graphics_faces=graphics + [graphics[0]])),
                               (self.step, dict(CYLINDRICAL_SURFACE=2))]:
            with self.subTest(change=change), patch.dict(record, change), self.assertRaises(ValueError):
                verify()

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

    def test_retained_sketch_requires_known_history_and_checked_faces(self):
        self.inventor()
        self.step.update(PLANE=5, CYLINDRICAL_SURFACE=1)

        def warning(code, message, kind="feature_history_retained"):
            item = loss("inventor", code)
            item["code"]["value"]["kind"] = kind
            item["message"] = message
            self.source["losses"].append(item)
            return item

        graph = warning("sketch.graph-open", "Sketch graph not closed")
        member = warning("sketch.member-native", "Retained 2 Inventor sketch member record(s) "
                         f"of type {'a'*32}: byte grammar and curve operands remain unresolved.")
        operation = warning("feature.design-operation-native",
                            "Feature inventor:design:feature#example-42 has sketch members that are not stated.")
        warning("appearance.face-override-unresolved", "Missing style", "material_not_transferred")
        self.assertTrue(supported(self.report, "ipt"))
        for record, key, value in [
                (graph["code"]["value"], "kind", "geometry_not_transferred"),
                (member, "message", "Retained 1 Inventor sketch member reference(s) whose source record is absent."),
                (operation, "message", "Feature inventor:design:feature#example-42 has an incomplete operation."),
                (operation, "severity", "error"), (self.step, "PLANE", 4),
                (self.source["coverage"], "kernel_unknown_records", 1)]:
            with self.subTest(key=key):
                old = record[key]
                record[key] = value
                self.assertFalse(supported(self.report, "ipt"))
                record[key] = old
        self.source["losses"].append(loss("inventor", "feature.result-body-assumed"))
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

    def test_large_analytic_inventor_parts_only_skip_identified_pmi(self):
        self.inventor()
        self.model["faces"] = self.step["ADVANCED_FACE"] = 368
        self.step["TOROIDAL_SURFACE"] = 27
        self.report["export"]["losses"] = [loss("step", "geometry.analytic-surface-normalized")]
        stream = "RSeStorage/Blksample:expanded"
        note = loss("decode", "record.undecoded")
        note["code"]["value"]["kind"] = "decode_diagnostic"
        note["provenance"] = dict(format="inventor", stream=stream, offset=123, tag="rse-record")
        message = (f'part rse-record stream="{stream}" offset=123 length=81 '
                   f'record=inventor:source:part#{"a"*64}: malformed container: '
                   'an annotation record is outside the established grammar: '
                   'dimension value is outside the established grammar; '
                   'dropped=[inventor:annotation:pmi#sample-42]')
        note["message"] = message
        self.source["losses"].extend([loss("inventor", "pmi.record-malformed"), note])
        self.assertTrue(supported(self.report, "ipt"))
        for bad in (message.replace("annotation:pmi", "brep:face"),
                    message.replace("123", "124"), message.replace("dimension", "surface"),
                    message + " dropped=[unknown]"):
            note["message"] = bad
            self.assertFalse(supported(self.report, "ipt"))
        note["message"] = message
        self.model["faces"] = self.step["ADVANCED_FACE"] = 513
        self.assertFalse(supported(self.report, "ipt"))
        self.model["faces"] = self.step["ADVANCED_FACE"] = 368
        self.report["export"]["losses"].clear()
        self.assertFalse(supported(self.report, "ipt"))

    def test_blend_history_exceptions_need_solved_surfaces_and_selected_result(self):
        self.inventor()
        self.step.update(TOROIDAL_SURFACE=1, B_SPLINE_SURFACE_WITH_KNOTS=1)
        self.model["procedural_surfaces"] = 1
        self.report["export"]["losses"] = [loss("step", "geometry.analytic-surface-normalized"),
                                            loss("step", "geometry.carrier-not-written")]
        note = loss("inventor", "feature.edge-sample-fitted")
        code = note["code"]["value"]
        code["kind"] = "feature_history_retained"
        self.source["losses"].append(note)
        self.assertTrue(supported(self.report, "ipt"))
        for item, name, wrong in [
                (self.model, "procedural_surfaces", 2), (self.model, "edges", 1025),
                (self.step, "B_SPLINE_SURFACE_WITH_KNOTS", 0), (self.step, "TOROIDAL_SURFACE", 0),
                (code, "kind", "geometry_not_transferred"), (code, "code", "feature.result-body-assumed")]:
            before = item[name]
            item[name] = wrong
            self.assertFalse(supported(self.report, "ipt"))
            item[name] = before

    def test_inventor_rejects_non_ring_or_unmeasured_faces(self):
        self.inventor()
        self.report["export"]["losses"] = [loss("step", "geometry.analytic-surface-normalized")]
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
            return helper["inventor_face_checks"](result, self.report, "solid")

        self.assertEqual(checks(), "torus 14 -3 -3 -1 3 3 1")
        self.model["faces"] = 3
        angle = dict(status="measured", value=0.5, unit="rad")
        sphere = dict(kind="sphere", analytic=True, parameters={"radius": radius})
        cone = dict(kind="cone", analytic=True, parameters={"half_angle": angle})
        result["measure"]["faces"].extend([face | dict(face="B", carrier=sphere),
                                          face | dict(face="C", carrier=cone)])
        self.assertTrue(checks().endswith("sphere 2 14 -3 -3 -1 3 3 1 cone 0.5 14 -3 -3 -1 3 3 1"))
        for info, key, wrong in [(angle, "unit", "deg"), (angle, "value", 1.6),
                                 (angle, "value", 0), (radius, "status", "estimated"),
                                 (radius, "value", float("nan"))]:
            original_value = info[key]
            info[key] = wrong
            with self.assertRaises(ValueError):
                checks()
            info[key] = original_value
        del result["measure"]["faces"][1:]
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
                (carrier, "kind", "spline"), (carrier, "kind", "plane"),
                (self.model, "faces", 2), (self.step, "TOROIDAL_SURFACE", 2),
                (result, "generator", "different"), (result["measure"]["input"], "origin", "mesh")]:
            with self.subTest(key=key):
                old = record[key]
                record[key] = value
                with self.assertRaises(ValueError):
                    checks()
                record[key] = old

    def test_inventor_unreconstructed_sketch_checks_every_trim(self):
        self.inventor()
        self.model["faces"] = 2
        self.step.update(PLANE=1, CYLINDRICAL_SURFACE=1)
        area = dict(status="measured", value=12, unit="mm2")
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=-2, y=-2, z=0), max=dict(x=2, y=2, z=1))
        face = dict(face="A", body="solid", status="measured", orientation=dict(consistent=True),
                    carrier=dict(kind="plane", analytic=True), measures=dict(bbox=box, area=area), caveats=[])
        side = face | dict(face="B", carrier=dict(kind="cylinder", analytic=True))
        original = dict(format="inventor", origin="decoded")
        result = dict(status="ok", refusal=None, generator=self.report["generator"],
                      decode_report=self.source, measure=dict(faces=[face, side], input=original))
        checks = helper["inventor_face_checks"]
        self.assertEqual(checks(result, self.report, "solid"),
                         "plane 12 -2 -2 0 2 2 1 cylinder 12 -2 -2 0 2 2 1")
        for bad in (side | {"body": "other"}, side | {"caveats": ["partial"]},
                    side | {"carrier": dict(kind="plane", analytic=True)},
                    side | {"carrier": dict(kind="cone", analytic=True)}):
            result["measure"]["faces"] = [face, bad]
            with self.assertRaises(ValueError):
                checks(result, self.report, "solid")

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


class DisplayCheckTests(unittest.TestCase):
    expected = "formatlas-display-check-v3 11000 6 24 52 -1 -2 -3 1 1 1"
    reply = (expected + "\n1 -2 -3 1 1 1\n-1 1 -3 1 1 1\n-1 -2 1 1 1 1\n"
             "-1 -2 -3 -1 1 1\n-1 -2 -3 1 -2 1\n-1 -2 -3 1 1 -3\n")

    def setUp(self):
        volume = dict(status="measured", unit="mm3", value=24)
        area = dict(status="measured", unit="mm2", value=52)
        box = dict(status="measured", unit="mm", kind="tight",
                   min=dict(x=-1, y=-2, z=-3), max=dict(x=1, y=1, z=1))
        orient = dict(inconsistent_faces=[], mixed_faces=[], unconfirmed_faces=[], conflict_faces=[])
        self.shell = dict(shell="outer1", role="outer", closed=True, open_edge_count=0, open_edges=[],
                          natural_edge_faces=[], volume=deepcopy(volume))
        self.body = dict(body="one", kind="solid", visible=True, status="measured", faces=6, surface_kinds=dict(plane=6),
                         shells=[self.shell], orientation=deepcopy(orient) | {"consistent": True},
                         placement={"space": "model"}, caveats=[], volume=volume, area=area, bbox=box)
        self.doc = dict(bodies=1, faces=6, surfaces=0, orientation=orient | {"ring_order_faces": []},
                        closed_volume=deepcopy(volume), area=deepcopy(area), bbox=deepcopy(box),
                        unavailable={}, work=dict(exhausted=False))
        self.primary = dict(dialect="sldprt:sw-version-pre-12000", admission=dict(kind="admitted"),
                            declared=dict(storage_version="11000", sw_version="11000"))
        self.kernel = dict(dialect="parasolid:format-13006", admission=dict(kind="admitted"))
        self.diagnostic = loss("sldprt", "feature.input-archive-walk-stopped")
        self.diagnostic["code"]["value"]["kind"] = "feature_history_retained"
        self.source = dict(
            identity=dict(kind="classified", dialects=dict(primary=self.primary, extra=[self.kernel])),
            transfer=dict(kind="geometry", geometry_transferred=True), losses=[self.diagnostic],
            coverage=dict(object_stream_class_map_configuration_count=1,
                          object_stream_class_map_reconciled_configuration_count=1),
        )
        self.faces = []
        for side, other in [("min", "max"), ("max", "min")]:
            for axis in "xyz":
                bounds = deepcopy(box)
                bounds[side][axis] = bounds[other][axis]
                self.faces.append(dict(face=f"{side}-{axis}", body="one", shell="outer1", status="measured",
                                       orientation=dict(consistent=True), placement=dict(space="model"),
                                       caveats=[], measures=dict(bbox=bounds)))
        self.measure = dict(input=dict(format="sldprt", origin="decoded", decode_depth="geometry"),
                            document=self.doc, bodies=[self.body], faces=self.faces, caveats=[])
        self.report = dict(command="measure", ir_version="11", generator="cadmpeg 0.7.11+test",
                           status="ok", refusal=None, decode_report=self.source, measure=self.measure)

    def reject_changes(self, *changes):
        for record, key, value in changes:
            with self.subTest(key=key, value=value), patch.dict(record, {key: value}):
                with self.assertRaises(ValueError):
                    helper["display_properties"](self.report)

    def test_only_original_admitted_legacy_configuration(self):
        self.assertEqual(helper["display_properties"](self.report), self.expected)
        self.reject_changes(
            (self.report, "generator", "cadmpeg 0.7.12"), (self.report, "command", "convert"),
            (self.report, "status", "error"), (self.report, "refusal", "partial"),
            (self.measure["input"], "origin", "mesh"), (self.measure["input"], "format", "sldasm"),
            (self.source["transfer"], "geometry_transferred", False),
            (self.source["coverage"], "object_stream_class_map_configuration_count", 2),
            (self.source["coverage"], "object_stream_class_map_reconciled_configuration_count", 0),
            (self.primary["declared"], "sw_version", "10900"),
            (self.primary["declared"], "storage_version", "12000"),
            (self.primary["admission"], "kind", "unverified"), (self.kernel["admission"], "kind", "residual"),
            (self.kernel, "dialect", "parasolid:unknown"), (self.source["identity"]["dialects"], "extra", []),
        )

    def test_9000_retained_metadata_does_not_excuse_geometry_or_selection_losses(self):
        manager = loss("sldprt", "metadata.configuration-manager-opaque")
        manager["code"]["value"]["kind"] = "attributes_not_transferred"
        manager["message"] = ("Configuration-manager fields and serializer bounds are unresolved; "
                              "retained bytes are preserved without editable scalar metadata.")
        self.source["losses"].append(manager)
        with self.assertRaises(ValueError):
            helper["display_properties"](self.report)
        self.primary["declared"] = dict(storage_version="9000", sw_version="9000")
        self.assertEqual(helper["display_properties"](self.report), self.expected.replace("11000", "9000"))
        self.reject_changes(
            (manager, "message", "The active configuration is unknown."),
            (manager["code"]["value"], "code", "geometry.carrier-not-transferred"),
            (self.body, "visible", False), (self.body, "surface_kinds", {"procedural": 6}),
            (self.source["coverage"], "object_stream_class_map_configuration_count", 2),
            (self.primary["declared"], "storage_version", "11000"),
        )

    def test_no_geometry_visibility_or_unknown_diagnostics(self):
        code = self.diagnostic["code"]["value"]
        self.reject_changes(
            (code, "code", "geometry.carrier-approximated"), (code, "code", "topology.shell-edge-unpaired"),
            (code, "code", "appearance.native-scope-unresolved"), (code, "namespace", "step"),
            (code, "kind", "geometry_not_transferred"), (self.diagnostic, "severity", "error"),
        )

    def test_requires_consistent_complete_measured_solid_and_properties(self):
        body, doc, shell = self.body, self.doc, self.shell
        self.reject_changes(
            (self.measure, "bodies", [body, body]), (self.measure, "caveats", ["partial"]),
            (doc["work"], "exhausted", True), (doc, "unavailable", {"budget": {}}),
            (doc, "faces", 5), (body, "faces", 5), (body, "surface_kinds", {"procedural": 6}),
            (body, "kind", "sheet"), (body, "visible", False), (body, "status", "partial"),
            (body, "placement", {"space": "occurrence"}), (body, "shells", [shell, shell]),
            (shell, "role", "inner"), (shell, "closed", False), (shell, "open_edge_count", 1),
            (shell, "natural_edge_faces", ["face"]), (body["orientation"], "consistent", False),
            (doc["orientation"], "ring_order_faces", ["face"]),
            (body["orientation"], "conflict_faces", ["face"]),
            (doc["closed_volume"], "value", -1), (doc["area"], "value", float("nan")),
            (doc["area"], "unit", "in2"), (shell["volume"], "value", 20), (body["area"], "value", 51),
            (body["bbox"], "kind", "conservative"), (doc["bbox"]["max"], "x", float("inf")),
            (doc["bbox"]["max"], "x", -1), (doc["bbox"]["max"], "x", 2),
        )

    def test_only_two_undefined_axes_at_equal_moments_can_request_solid_checks(self):
        reason = "mass.principal-axes-degenerate"
        self.doc["unavailable"] = {"undefined": {reason: 2}}
        axis = dict(status="unavailable", reason=reason, entity="one", category="undefined")
        moments = [dict(value=v, unit="mm5", status="measured") for v in (1, 3, 3)]
        self.body.update(body="one", principal_axes=[dict(status="measured"), axis, axis.copy()],
                         principal_moments=moments)
        properties = helper["display_properties"]
        with self.assertRaises(ValueError):
            properties(self.report)
        self.assertEqual(properties(self.report, legacy_solid=True), self.expected)
        with patch.dict(self.primary, declared=dict(storage_version="10000", sw_version="10000")):
            with self.assertRaises(ValueError):
                properties(self.report, legacy_solid=True)
            with patch.dict(self.source, losses=[]):
                self.assertEqual(properties(self.report, legacy_solid=True), self.expected.replace("11000", "10000"))
                with patch.dict(self.doc, unavailable={}), self.assertRaises(ValueError):
                    properties(self.report)
        for record, change in [
                (axis, dict(entity="other")), (axis, dict(reason="unknown")),
                (axis, dict(status="measured")), (moments[2], dict(value=4)),
                (moments[1], dict(unit="m5")), (self.body, dict(visible=False)),
                (self.doc["unavailable"], dict(budget={})),
                (self.primary, dict(declared=dict(storage_version="9000", sw_version="9000")))]:
            with self.subTest(change=change), patch.dict(record, change), self.assertRaises(ValueError):
                properties(self.report, legacy_solid=True)
        main = helper["main"]
        preview = Mock()
        with patch.dict(main.__globals__, {"__file__": "/preview.py", "preview": preview,
                                           "measure": Mock(return_value=self.report)}):
            main(["--legacy-part", "sldprt"])
            preview.assert_called_once_with("sldprt", legacy_body=self.report)
            preview.reset_mock()
            main(["--sketch-part=11000", "sldprt"])
            preview.assert_called_once_with("sldprt", legacy_body=self.report)
            with self.assertRaises(SystemExit):
                main(["--legacy-part=10000", "sldprt"])
            with (patch.dict(self.primary, declared=dict(storage_version="10000", sw_version="10000")),
                  patch.dict(self.source, losses=[])):
                with self.assertRaises(SystemExit):
                    main(["--legacy-part", "sldprt"])
                preview.reset_mock()
                main(["--legacy-part=10000", "sldprt"])
                preview.assert_called_once_with("sldprt", legacy_body=self.report)
                preview.reset_mock()
                main(["--gear-part=10000", "sldprt"])
                preview.assert_called_once_with("sldprt", legacy_body=self.report, gear=True)
            with self.assertRaises(SystemExit):
                main(["--legacy-part", "ipt"])

    def test_checked_sketch_worker_requires_complete_properties_and_matching_version(self):
        axes = [dict(status="measured") for _ in range(3)]
        moments = [dict(status="measured", value=v, unit="mm5") for v in (1, 2, 3)]
        self.body.update(principal_axes=axes, principal_moments=moments)
        self.source["losses"] = []
        main = helper["main"]
        for version, wrong in [("11000", "10000"), ("10000", "11000")]:
            self.primary["declared"] = dict(storage_version=version, sw_version=version)
            preview = Mock()
            with patch.dict(main.__globals__, {"__file__": "/preview.py", "preview": preview,
                                               "measure": Mock(return_value=self.report)}):
                args = ["--sketch-part=" + version, "sldprt"]
                main(args)
                preview.assert_called_once_with("sldprt", legacy_body=self.report, sketch=True)
                preview.reset_mock()
                if version == "10000":
                    main(["--block-part=10000", "sldprt"])
                    preview.assert_called_once_with("sldprt", legacy_body=self.report, block=True)
                    preview.reset_mock()
                else:
                    with self.assertRaises(SystemExit):
                        main(["--block-part=10000", "sldprt"])
                with self.assertRaises(SystemExit):
                    main(["--sketch-part=" + wrong, "sldprt"])
                for record, change in [(self.doc, dict(unavailable={"budget": {}})),
                                       (axes[0], dict(status="unavailable")),
                                       (moments[2], dict(value=float("nan"))),
                                       (self.body, dict(surface_kinds=dict(cone=6))),
                                       (self.body, dict(visible=False))]:
                    with patch.dict(record, change), self.assertRaises(ValueError):
                        helper["display_properties"](self.report, legacy_solid=True, sketch=True)
                preview.assert_not_called()
                preview.side_effect = SystemExit(helper["UNSUPPORTED"])
                with redirect_stdout(io.StringIO()) as out:
                    if version == "11000":
                        main(args)
                        self.assertEqual(out.getvalue(), self.reply)
                    else:
                        with self.assertRaises(SystemExit):
                            main(args)
                        self.assertEqual(out.getvalue(), "")
                with patch.dict(self.body, visible=False), self.assertRaises(ValueError):
                    main(args)

    def test_display_worker_refuses_incomplete_or_unrelated_face_bounds(self):
        main = helper["main"]
        second = deepcopy(self.report)
        faces = second["measure"]["faces"]
        for obj, key, value in [
                (second, "generator", "cadmpeg 0.7.12"), (second["decode_report"], "losses", []),
                (second["measure"], "faces", faces[:-1]), (faces[0], "face", faces[1]["face"]),
                (faces[0], "body", "other"), (faces[0], "shell", "another"),
                (faces[0], "placement", {"space": "occurrence"}), (faces[0], "caveats", ["partial"]),
                (faces[0]["orientation"], "consistent", False),
                (faces[0]["measures"]["bbox"], "kind", "conservative"),
                (faces[0]["measures"]["bbox"]["max"], "x", float("nan")),
                (faces[0]["measures"]["bbox"]["max"], "x", -2)]:
            with (self.subTest(key=key), patch.dict(obj, {key: value}), redirect_stdout(io.StringIO()) as out,
                  patch.dict(main.__globals__, {"__file__": "/preview.py",
                                               "measure": Mock(side_effect=[self.report, second])})):
                with self.assertRaises(ValueError):
                    main(["--check-display", "sldprt"])
                self.assertEqual(out.getvalue(), "")

    def test_display_worker_runs_only_measure_and_outputs_each_face(self):
        main = helper["main"]
        with tempfile.TemporaryDirectory() as folder:
            report_path = Path(folder) / "report.json"

            def recorded_report(*args, stdout, **kwargs):
                stdout.write(json.dumps(self.report).encode("ascii"))

            for flags in (["--check-display"], ["--watch", "--check-display"], ["--watch", "--legacy-part"]):
                with (self.subTest(flags=flags), redirect_stdout(io.StringIO()) as out,
                      patch.dict(main.__globals__, {"__file__": "/preview.py", "Path": Mock(return_value=report_path),
                                                    "preview": Mock(side_effect=AssertionError)}),
                      patch("subprocess.run", side_effect=recorded_report) as run,
                      patch("threading.Thread") as thread):
                    main([*flags, "sldprt"])
                    self.assertEqual(out.getvalue().encode("ascii"), self.reply.encode("ascii"))
                    self.assertEqual([call.args[0] for call in run.call_args_list], [
                        ["/cadmpeg", "measure", "--json", "/input.sldprt"],
                        ["/cadmpeg", "measure", "--json", "--faces", "/input.sldprt"],
                    ])
                    self.assertEqual(thread.call_count, int("--watch" in flags))
                    self.report["status"] = "error"
                    out.truncate(0)
                    out.seek(0)
                    with self.assertRaises(ValueError):
                        main([*flags, "sldprt"])
                    self.assertEqual(out.getvalue(), "")
                    self.report["status"] = "ok"

    def test_sandbox_caps_each_limit_without_raising_inherited_limits(self):
        mib = 1024 * 1024
        unlimited = resource.RLIM_INFINITY
        with (tempfile.TemporaryDirectory() as folder,
              patch("shutil.which", return_value="/bin/bwrap"),
              patch("resource.getrlimit") as limits, patch("resource.setrlimit") as set_limit,
              patch("os.execvp") as execute):
            source = Path(folder) / "assembly.CATProduct"
            source.touch()
            for inherited, expected in [
                ([(unlimited, unlimited)] * 3,
                 [(4096 * mib, 4096 * mib), (160 * mib, 160 * mib), (60, 60)]),
                ([(2048 * mib, 3072 * mib), (0, unlimited), (30, 90)],
                 [(2048 * mib, 3072 * mib), (0, 160 * mib), (30, 60)]),
            ]:
                kinds = [resource.RLIMIT_AS, resource.RLIMIT_FSIZE, resource.RLIMIT_CPU]
                limits.side_effect = dict(zip(kinds, inherited)).__getitem__
                helper["main"]([str(source)])
                self.assertCountEqual(set_limit.call_args_list,
                                      [call(k, pair) for k, pair in zip(kinds, expected)])
                set_limit.reset_mock()
            set_limit.side_effect = PermissionError
            with self.assertRaises(PermissionError):
                helper["main"]([str(source)])
            self.assertEqual(execute.call_count, 2)

    def test_display_sandbox_only_mounts_measure_helper_and_sldprt(self):
        main = helper["main"]
        with (tempfile.TemporaryDirectory() as folder,
              patch("shutil.which", side_effect={"bwrap": "/bin/bwrap", "cadmpeg": "/bin/cadmpeg"}.__getitem__),
              patch("resource.setrlimit"), patch("os.execvp") as execute):
            source = Path(folder) / "part.SLDPRT"
            source.touch()
            main(["--watch", "--check-display", str(source)])
            cmd, argv = execute.call_args.args
            self.assertEqual(cmd, "bwrap")
            self.assertIn("--unshare-all", argv)
            self.assertIn("/input.sldprt", argv)
            self.assertIn("/cadmpeg", argv)
            self.assertNotIn("/mesh", argv)
            self.assertEqual(argv[-3:], ["--watch", "--check-display", "sldprt"])
            alias = source.with_suffix(".ipt")
            alias.symlink_to(source)
            for args in (["--check-display", str(alias)], ["--unknown", "--check-display", str(source)]):
                with self.assertRaises(SystemExit):
                    main(args)
            execute.assert_called_once()


if __name__ == "__main__":
    unittest.main()
