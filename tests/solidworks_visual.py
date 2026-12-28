"""Synthetic verification tests; run with python3 -I tests/solidworks_visual.py."""

from copy import deepcopy
import importlib.util
from pathlib import Path
from struct import pack
import unittest
from uuid import UUID

spec = importlib.util.spec_from_file_location(
    "solidworks_visual_verifier", Path(__file__).resolve().parents[1] / "tools/solidworks_visual.py"
)
verifier = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verifier)


def words(*values):
    return pack(f"<{len(values)}I", *values)


def tag(name):
    return pack("<3H", 65535, 1, len(name)) + name.encode("ascii")


def text(value):
    encoded = value.encode("utf-16le")
    return bytes((255, 254, 255, len(encoded) // 2)) + encoded


NAMES = dict(stamps=b"modelstamps", header=b"header2", config=b"contents/config-0",
             local=b"config-0-featurebodies/localbodies", display=b"contents/displaylists",
             resolved=b"contents/config-0-resolvedfeatures", visual=b"thirdptystore/visualstates")


def fixture(variant=0):
    # The second variant changes all instance identifiers and text lengths.
    name = ("Test part", "Test \U00010437 variant")[variant]
    configuration = ("Example", "Second")[variant]
    first_id = 200 + variant
    body = f"test-body@block@300+{first_id}"
    owner, stamp = 500 + variant, 820593 + variant
    created, root = 1100 + variant, 1300 + variant
    small_stamp = words(0x045a6de1 + variant)
    bind = words(123456 + variant, 345569 - variant)
    display_key = lambda i: 6400 + variant * 100 + i
    native_key = lambda i: 8500 + variant * 100 + 2 * i
    seqs = [tuple((i + j) % 35 for j in range(k))
            for i, k in enumerate((15, 6, 6, 6, 5, 3, 2, 2))]
    labels = [str(UUID(int=1000 + variant * 100 + i)) for i in range(len(seqs))]

    def attribute(face, attr, *values):
        return {"name": attr, "target": {"entity": {"kind": "face", "value": face}},
                "values": [{"kind": "integer" if type(x) is int else "string", "value": x}
                           for x in values]}

    doc = {
        "geometry": {"bodies": [{"id": body, "kind": "solid"}], "faces": []},
        "native": {"sldprt": {
            "features": [{"input_class": "moBaseBody_c", "name": name, "ordinal": 23,
                          "suppressed": False, "source_id": str(owner),
                          "properties": {"BaseBodyTrailerName": name}}],
            "configurations": [{"name": configuration, "source_index": 0}],
        }},
        "model": {"product_definitions": [{"bodies": [body]}], "attributes": [], "tessellations": []},
    }
    key_pair = words(owner, stamp)

    header = bytearray(2212)
    marker = tag("moHeader_c")
    header[:len(marker)] = marker
    for i in range(23):
        header[114+4*i:118+4*i] = small_stamp
    header[-138:-104] = words(root, 0, 0, created) + bytes(18)
    for i in range(300, 408, 2):
        header[i:i+2] = b"\x05\x80"
    other = header.copy()
    for i in range(300, 408, 2):
        other[i] += 2

    local_head = words(1) + text(name) + bytes(5)
    local_payload = b"opaque test payload"
    local_data = b"O" * 16 + words(512, len(local_payload)) + local_payload + bytes(8)
    local = local_head + pack("<IBI", len(local_data) + 5, 0, len(local_data)) + local_data

    display = bytearray(4644) + tag("uoTempBodyTessData_c") + pack("<H", 35) + tag("uoTempFaceTessData_c")
    locations = {"native_keys": [], "display_keys": [], "face_key": [], "visual_key": [], "table": []}
    for i in range(35):
        face = f"test-face:{i}"
        doc["geometry"]["faces"].append({"id": face})
        attrs = doc["model"]["attributes"]
        attrs.extend([attribute(face, "FACE_ID_2001.field2", 77, owner, stamp, 0, i),
                      attribute(face, "FACE_ID_2001.field3", first_id+i, 0),
                      attribute(face, "SWEntUnchanged.field0", native_key(i))])
        if i < len(seqs):
            attrs.append(attribute(face, "SW_INTERNAL_BODY_NAME.field0", labels[i]))
        strips = [[{"position": {"x": 1000*i, "y": -1000*j, "z": 0},
                    "normal": {"x": 0, "y": 0, "z": 1}} for j in range(length)]
                  for length in (3, 3 + i % 2)]
        doc["model"]["tessellations"].append({"of": {"body": body, "faces": [face]},
                                             "mesh": {"kind": "shaded_strips", "strips": strips}})
        n = len(strips[1])
        display += words(n-1, 2, 4, 8, 2, 2, 3, n, 12, 100, 2, 3+n)
        if i == 0:
            locations["position"] = len(display)
        for length in (3, n):
            for j in range(length):
                display += pack("<fff", i, -j, 0)
        display += words(12, 100, 2, 3+n) + pack("<fff", 0, 0, 1) * (3+n)
        edges = 2 * (n + 1)
        display += (words(4, 8, 2, edges) + bytes(4 * edges)
                    + words(4, 8, 2, 2, 4, 2*n-2, 1, 8, 2, edges) + bytes(edges))
        display += words(0, 0, 1) + bytes(88)
        locations["native_keys"].append(len(display))
        display += words(native_key(i)) + bytes(102)
        locations["display_keys"].append(len(display))
        display += words(display_key(i), owner, 0, 0)
        if i < 34:
            display += pack("<H", 0x8038)
    display += (words(0, 102, 0, 1, 0xffffffff) + tag("uoBodyPropInfo_c") + bytes(2)
                + words(1, 6, 0, 1, 0) + text(name) + words(1, 0xffffffff))

    state = b"\x02\0\0" + words(created) + text("") * 2 + b"\0T\0r" + bytes(13)
    state += text(configuration) + bytes(8) + b"L\0o\0"
    surface_ref = tag("moSimpleSurfIdRep_c") + bytes(2) + tag("moFR_c")
    face_unit = pack("<H", 0x8005) + bytes(7) + words(102, 102) + bytes(29)
    visual_ref = pack("<4H", 0x801d, 0, 0x801f, 0x22)
    resolved_ref = pack("<4H", 0x80f6, 0, 0x80f8, 0xfa)
    resolved = bytearray(699) + key_pair + tag("moSelectionSetFolder_c") + small_stamp
    face_tag = tag("moFaceRef_c")
    resolved += bytes(5646-len(resolved)-len(face_tag)) + face_tag
    # The resolved and visual sequences have different orders.
    for ordinal, index in enumerate((0, 2, 4, 6, 1, 3, 5, 7)):
        seq = seqs[index]
        if ordinal:
            resolved += pack("<HHI", 0x80f1, 0x806e, 2) + bytes(40) + pack("<H", 0x80f4)
        resolved += words(1, 0, len(seq)+1, 768 if ordinal else 512, 0) + bind * 2 + bytes(2)
        resolved += resolved_ref if ordinal else surface_ref + pack("<3H", 0x8041, 0x44, 0x45) + state
        locations["face_key"].append(len(resolved))
        resolved += resolved_ref.join(key_pair + words(i) for i in seq) + bytes(16) + text(labels[index])
    resolved += bytes(18) + text("") + words(1) + text(name) + words(0)

    visual = bytearray(words(10000, 0) + tag("visStateKeyData_c") + words(5, 0, 1, 0, 1, 1, 1, 1))
    visual += text(f"<{configuration}>_Display State 1") + words(0, 0, 0, 0, 13)
    visual += tag("moCompHolder_c") + tag("moUnitComponent_c") + bytes(43) + words(1, 1, 2)
    visual += (tag("visStateVisualPropertiesAttribute_c") + words(1) + tag("moVisualProperties_c"))
    for i, gap in enumerate((12, 0, 72, 16, 81, 12, 76, 8, 8)):
        visual += bytes(gap) + text(f"opaque text {i}")
    visual += words(0, 1, 0xffffffff, 0) + tag("visStateVisualStateAttribute_c")
    visual += words(1, 1, 6, 1, 0) + tag("moCompFeature_c")
    for ordinal in (5, 4, 3, 2):
        if ordinal != 5:
            visual += pack("<H", 0x800d)
        visual += pack("<H", 0x8005) + bytes(43) + words(ordinal) + small_stamp + words(1, 1, 2)
        if ordinal == 5:
            visual += pack("<HIHH", 0x8007, 1, 0, 12)
        elif ordinal == 4:
            visual += pack("<HH", 16, 0x800b) + words(1, 0, 6, 1, 0)
        else:
            visual += pack("<HH", 16, 19)
    visual += tag("moCompFace_c") + face_unit + face_tag
    table = []
    index = 25
    path_stem = ("synthetic", "synthetic-second")[variant]
    for i, seq in enumerate(seqs):
        if i:
            visual += pack("<H", 0x8018) + face_unit + pack("<H", 0x801b)
        visual += words(1, 0, len(seq)+1, 512)
        locations["visual_key"].append(len(visual))
        visual += words(display_key(seq[0])) + bind * 2 + bytes(2)
        if not i:
            visual += surface_ref + tag("moExtObject_c") + tag("moCStringHandle_c")
            visual += text(f"unavailable\\example\\{path_stem}.sldprt") + pack("<H", 0x8023)
            locations["path_name"] = len(visual) + 4
            visual += text(path_stem) + state
        else:
            visual += visual_ref
        visual += visual_ref.join(key_pair + words(x) for x in seq) + bytes(16)
        visual += pack("<IIIHH", 1, 1, 2, 16, 12)
        table.append(text(labels[i]) + pack("<H", index))
        index += 2 * len(seq) + (3 if i else 11)
    visual += words(0, len(table))
    for row in reversed(table):
        locations["table"].append(len(visual) + len(row) - 2)
        visual += row

    streams = dict(stamps=words(created, created+1, root), header=header,
                   config=tag("moPart_c") + words(4912) + other + words(0, 10000),
                   local=local, display=display, resolved=resolved, visual=visual)
    return doc, {NAMES[k]: bytes(v) for k, v in streams.items()}, locations


class VerificationTest(unittest.TestCase):
    def test_valid_profiles(self):
        for variant in (0, 1):
            with self.subTest(variant=variant):
                doc, streams, _ = fixture(variant)
                self.assertIsNone(verifier.verify(doc, streams))

    def test_stream_mutations(self):
        doc, streams, at = fixture()
        for name, pos in (
            ("stamps", 0), ("header", 300), ("config", 18 + 300),
            ("local", 4), ("local", len(streams[NAMES["local"]]) - 1),
            ("display", at["position"] + 2), ("display", at["native_keys"][34]),
            ("display", at["display_keys"][0]), ("resolved", at["face_key"][2] + 8),
            ("visual", at["visual_key"][2]), ("visual", at["path_name"]),
            ("visual", at["table"][2]),
        ):
            with self.subTest(name=name, pos=pos):
                key = NAMES[name]
                variant = bytearray(streams[key])
                variant[pos] ^= 1
                with self.assertRaises(ValueError):
                    verifier.verify(doc, streams | {key: bytes(variant)})

    def test_missing_and_truncated_streams(self):
        doc, streams, at = fixture()
        for key in streams:
            with self.subTest(key=key):
                missing = streams.copy()
                del missing[key]
                with self.assertRaises(ValueError):
                    verifier.verify(doc, missing)
                pos = at["display_keys"][-1] if key == NAMES["display"] else len(streams[key])-1
                with self.assertRaises(ValueError):
                    verifier.verify(doc, streams | {key: streams[key][:pos]})

    def test_cadir_mutations(self):
        original, streams, _ = fixture()
        for name in ("FACE_ID_2001.field2", "FACE_ID_2001.field3", "SWEntUnchanged.field0",
                     "SW_INTERNAL_BODY_NAME.field0"):
            with self.subTest(duplicate=name):
                doc = deepcopy(original)
                attrs = doc["model"]["attributes"]
                attrs.append(next(a for a in attrs if a["name"] == name))
                with self.assertRaises(ValueError):
                    verifier.verify(doc, streams)
        doc = deepcopy(original)
        doc["model"]["tessellations"][0]["mesh"]["strips"][0][0]["normal"]["z"] = float("nan")
        with self.assertRaises(ValueError):
            verifier.verify(doc, streams)
        doc = deepcopy(original)
        doc["model"]["tessellations"][0]["of"]["body"] = "foreign-body"
        with self.assertRaises(ValueError):
            verifier.verify(doc, streams)


if __name__ == "__main__":
    unittest.main()
