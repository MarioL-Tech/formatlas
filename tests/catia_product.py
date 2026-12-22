"""Synthetic flat CATProduct: two references, three placed occurrences."""
import json
import math
from pathlib import Path
import runpy
import struct
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "tools"))
import catia_product as reader

mesh = runpy.run_path(str(ROOT / "tests/catia_mesh.py"))
frame = mesh["visibility"]["frame"]
word = mesh["visibility"]["word"]
catalog = mesh["visibility"]["catalog"]
pack = struct.pack


def properties(path=b"C:\\private\\spring.CATPart", copies=2):
    def file(i, kind, value):
        body = b"\1\4File"+bytes([len(kind)])+kind+pack("<H", len(value))+value
        document = b"\5DocId"+pack("<H", len(body))+body
        return b"\x11\3"+bytes([i])*16+bytes(4)+b"\5CATIA"+word(len(document))+document

    values = [
        (b"\1o"+bytes(64), 0, 0), (b"\1o"+bytes(56), 2, 0), (b"\1o"+bytes(60), 1, 0),
        (file(3, b"feat", b"ProductModel.feat"), 13, 1),
        (file(4, b"CATPart", b"C:\\private\\rail.CATPart"), 3, 1),
        (file(5, b"CATPart", path), 3*copies, copies),
        (file(6, b"feat", b"ObjectSpecsModeler.feat"), 1, 0),
    ]
    data = (b"N"+word(17)+b"DASSAULT-SYSTEMES"+word(5)+b"CATIA"+word(6)+b"041803"+word(80)
            + bytes(81)+b'4\x13CATDocumentProperty\x80'+word(1)+b'\0"'+word(2)+b'"'+word(6)
            + b'\0\x34\x11CATSymbolProperty')
    for i, (value, uses, instances) in enumerate(values):
        data += b'\xe0'+word(2)+b'\0"'+word(2)
        if not i:
            data += b'\0\x34\rCATOctetArray'
        data += b'\xe0'+word(3)+b'\0"'+word(len(value))
        data += b"".join(bytes((59, 1, x)) for x in value)
        data += b'\x9f"'+word(0)+b'"'+word(0)+b'#'+word(uses)+pack("<BHBH", 33, instances, 33, 0)+b'\x9f'
    return data+b"".join(b"$"+word(i) for i in range(1, 7))+b"\x9f6\x08FINJPL  "


def fixture(*, document=5, owner=7, stamp=17, rotation=None, visible=False, prop=None, image=None,
            startup=3, shape_version=1):
    names = ["CATCatalogManager", "catalogManager", "catalogLinks", ""]
    definitions, links = [], []

    def key(name):
        if name not in names:
            names.append(name)
        return bytes([52+names.index(name)])

    def node(flags, kind, name, runtime, content, version=1):
        i = len(definitions)+1
        data = bytes(flags)+key(kind)+key(name)+b"\xea"+word(i)
        if i == 1:
            data += b"\xfe\xf6"+b"a"*16
        else:
            data += b"\x80"+word(i)+b"\0"+(b"\x82" if flags[1] == 9 else b"")
        data += bytes([129+version])+(b"\x80"+word(i))*2+b"\3"+runtime
        definitions.append(frame(5, b"\0"+frame(6, data)+frame(7, content+b"\xfe")+b"\x80"+word(i)+b"\0"))

    def attrs(instance=None):
        empty, refs = bytes.fromhex("e8e01a37fefe"), bytes.fromhex("e8f41a37fefe")
        data = key("_ViewsList")+b"\x81"+empty+key("_Connectors")+b"\x81"+refs
        data += key("_RepresentedBy")+b"\x81"+refs+key("_Component")
        if instance:
            data += b"\x81"+refs+key("_InstanceName")+b"\x83\xe8\xc0\x12\x37"+key(instance)+b"\xfe"
            data += key("_BagRepsList")+bytes.fromhex("81e9e01a2037fefe")
        else:
            data += b"\x94"+refs+key("_PartNumber")+b"\x82\xe8\xc1\x12\x37"+key("Demo")+b"\xfe"
            data += key("_BagRepsList")+b"\x82"+empty+key("_PrdVersion")+bytes.fromhex("82e8c01c3784fe")
        for field in ("_PubConnectors", "_AttrForLiterals"):
            data += key(field)+b"\x81"+empty
        if not instance:
            data += key("_RefProduct")+bytes.fromhex("82e8c11737fefe")
        return data+key("_Disciplines")+b"\x81"+empty

    def link(head, payload=b""):
        links.append(frame(9, head+frame(10, payload+b"\xfe")))

    node((1, 4), "CATCatalogManager", "catalogManager", b"\x80"+word(0xffffffff),
         key("catalogLinks")+bytes.fromhex("81e8e01837838182e8016f8183e8016f81"))
    node((0, 0), "ASMPRODUCT", "Demo", b"\x82", attrs())
    end = key("_Reps")+bytes.fromhex("81e8e01a37fefe")
    node((0, 4), "PRDBAGREP", "3DIC", b"\x83", key("_Version")+bytes.fromhex("d3b3e8c01c3784fe")+end)
    link(b"\1\x34")
    link(b"\4\1\x82", key("_Component")+bytes.fromhex("8481859188928b93")
         +key("_BagRepsList")+bytes.fromhex("82818481")+key("_RefProduct")+b"\x83")
    link(b"\x14\1\x83\x83")
    for j, i in enumerate((4, 7, 10)):
        node((0, 9), "ASMPRODUCT", "Clip" if j else "Rail", b"\x82",
             attrs(f"Item {i}"), stamp if j == 1 else 16+j)
        axes = rotation or bytes.fromhex("e7e8e8e8e7e8e8e8e7")
        placement = axes+b"\xe6"+pack("<d", i*10.)+b"\xe8\xe8"
        node((0, 0), "PRDBAGREP", "3DIC", b"\x83",
             key("_Position")+bytes.fromhex("82e8f407378d81")+placement+b"\xfe"+end)
        node((0, 4), "PRDREP", "Shape 1", b"\x84", b"")
        for k, field in enumerate(("_BagRepsList", "_Reps", None)):
            doc = 5 if j else 4
            parent = (owner if i == 7 else i) + k-1 if k else 2
            token = document if (i, k) == (7, 1) else doc
            head = (bytes.fromhex("1400e52e0000001103")+bytes([token])*16
                    +bytes.fromhex("07000000050009")+word(2+k)+b"\0\x0c"+bytes(10)+b"\4"
                    +word(shape_version if k == 2 else 1)+bytes((129+doc, 129+parent)))
            link(head, key(field)+bytes((130, 129, 130+i+k, 129)) if field else b"")
    groups = b"\x81\x82"+key("IsRoot")+b"\x83\x82"+b"\x81"*10
    if visible:
        groups += b"\x82"+key("VPGlobal")+b"\x83\x82"
    dependencies = b"\x84"
    for role in (2, 22, 23):
        dependencies += (b"\x84\xe5"+word(46)+b"\x11\3"+bytes([startup])*16
                         +bytes.fromhex("07000000050009")+word(role)+b"\0\x0c"+bytes(10)
                         +b"\4"+word(123)+b"\xe6\x81")
    body = (frame(12, dependencies)+b"\x8d"+frame(4, b"".join(definitions)+b"\xde")
            +frame(8, b"".join(links))+frame(11, groups)+b"\xfe")
    stream = reader._R21_HEADER+word(len(reader._R21_HEADER)+4+len(body))+body+catalog(names)
    stream += bytes(-len(stream) % 8)
    root = b"R"*16
    head = (word(1)+word(22+len(stream)//8)+bytes(32)+b"CATProdCont\0CATFeatCont\0"
            +bytes.fromhex("0300f70003000000")+root+bytes(64)+b"CATProdCont"+bytes(5)
            +bytes.fromhex("0500fc3f")+word(1+len(stream)//8))
    data = head+stream
    index = bytearray(136)
    for j, (ident, start) in enumerate(((1, 0), (7, len(data)), (13, len(data)+96))):
        struct.pack_into("<4I", index, 48*j+16, 0x1000001+j, start//8+1, ident, ident)
    data += (word(7)+word(12)+bytes(32)+b"CATCompoundCont\0CATContainer\0").ljust(96, b"\0")
    data += (word(13)+word(13)+bytes(32)+b"CameraStartupContainer\0CATFeatCont\0").ljust(104, b"\0")
    storage = (bytes(185)+b"4\nCATProduct\x9f\xa0"+word(2)+b"\0"
               +b"4\nCATProduct\x9f;\x10"+bytes(16)+b";\x10"+root+reader.END)
    entries = [("Data", data), ("Indexe", index), ("\3CATDocumentProperty", prop or properties()),
               ("\3CATStorageProperty", storage)]
    if image:
        entries.append(("\5CATPreview", bytes(4)+image))
    return mesh["package"](entries)


class Product(unittest.TestCase):
    def test_inventory_preserves_repetitions_without_directories(self):
        data = reader.preview(fixture())
        version, metadata, image = data.split(b"\n", 2)
        self.assertEqual(version, b"formatlas-catproduct-v1")
        self.assertNotIn(b"private", metadata)
        self.assertFalse(image)
        rows = json.loads(metadata)["rows"]
        self.assertEqual([r["instance"] for r in rows], ["Item 4", "Item 7", "Item 10"])
        self.assertEqual([r["file"] for r in rows], ["rail.CATPart", "spring.CATPart", "spring.CATPart"])
        self.assertEqual([r["offset"][0] for r in rows], [40, 70, 100])
        self.assertEqual(reader.preview(fixture(image=b"broken")), data)
        jpeg = b"\xff\xd8test\xff\xd9"
        self.assertEqual(reader.preview(fixture(image=jpeg)), data+jpeg)

    def test_bad_labels_or_root_identity(self):
        data = fixture()
        for old, bad in [(b"Item 7", b"Item 4"), (b"Demo", b"D:/x"),
                         (b"Rail", b"R\nil"), (b"Clip", b"Cl.."),
                         (b"R"*16+reader.END, b"S"*16+reader.END)]:
            self.assertEqual(data.count(old), 1)
            with self.assertRaises(ValueError):
                reader.preview(data.replace(old, bad))

    def test_one_graph_role_cannot_substitute_a_different_reference(self):
        for kwargs in (dict(document=4), dict(owner=4), dict(stamp=16), dict(visible=True),
                       dict(startup=4), dict(shape_version=9), dict(prop=properties(copies=1))):
            with self.assertRaises((ValueError, KeyError)):
                reader.preview(fixture(**kwargs))

    def test_invalid_poses(self):
        for first in (b"\xe9", b"\xe8", b"\xe6"+pack("<d", math.nan), b"\xe6"+pack("<d", 2.)):
            with self.assertRaises(ValueError):
                reader.preview(fixture(rotation=first+bytes.fromhex("e8e8e8e7e8e8e8e7")))

    def test_bad_path_or_symbol_framing(self):
        for path in (b"C:\\..\\bad.CATPart", b"C:\\x\nbad.CATPart", b"C:\\x.CATProduct",
                     b"\\\\host\\share\\x.CATPart", b"C:\\x/other.CATPart"):
            with self.assertRaises(ValueError):
                reader.preview(fixture(prop=properties(path=path)))
        for index in (158, 159, 217, 221, -1):
            bad = bytearray(properties())
            bad[index] ^= 1
            with self.assertRaises((ValueError, IndexError)):
                reader.documents(bytes(bad))


if __name__ == "__main__":
    unittest.main()
