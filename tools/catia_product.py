"""Read a flat V5R21 product inventory. Never resolve a saved file location."""
from collections import Counter
import json
import math
import re
import struct

from catia_mesh import MAGIC, le, one, require, streams
from catia_visibility import _R21_HEADER, _Reader, _catalog


ERROR = "Could not verify the saved CATProduct structure. Export a self-contained STEP for 3D viewing."
LIMIT = 1024 * 1024
END = b"\x9f\x36\x08FINJPL  "
COMPONENTS = (4, 7, 10)


def take(reader, size):
    return reader.data[reader.skip(size):reader.at]


def expect(reader, value):
    require(take(reader, len(value)) == value)


def finish(reader, suffix=b""):
    expect(reader, suffix)
    require(reader.at == reader.end)


def label(text):
    require(re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_ .()+-]{0,127}", text)
            and not text.endswith((" ", ".")) and ".." not in text)
    return text


def documents(data):
    """Read counted CATOctetArray values. Keep only the basename of a part."""
    reader = _Reader(data)
    expect(reader, b"N\x11\0\0\0DASSAULT-SYSTEMES\5\0\0\0CATIA\6\0\0\0" b"041803P"+bytes(84))
    expect(reader, b'4\x13CATDocumentProperty\x80\1\0\0\0\0"\2\0\0\0"')
    count = reader.word()
    require(count in (6, 8))
    expect(reader, b'\0\x34\x11CATSymbolProperty\xe0\2\0\0\0\0"\2\0\0\0\0\x34\rCATOctetArray')
    parts = {}
    seen = set()
    for index in range(count+1):
        if index:
            expect(reader, b'\x9f\xe0\2\0\0\0\0"\2\0\0\0')
        expect(reader, b'\xe0\3\0\0\0\0"')
        size = reader.word()
        require(48 <= size <= 1024)
        triplets = take(reader, 3*size)
        require(triplets[::3] == b";"*size and triplets[1::3] == b"\1"*size)
        blob = triplets[2::3]
        expect(reader, b'\x9f"\0\0\0\0"\0\0\0\0#')
        uses = reader.word()
        expect(reader, b"!")
        copies, = struct.unpack("<H", take(reader, 2))
        expect(reader, b"!\0\0")
        if index < 3 or index == 8:
            require(blob.startswith(b"\1o\0\0") and copies == 0
                    and uses == {0: 0, 1: 2, 2: 1, 8: 1}[index])
            continue
        require(blob[:2] == b"\x11\3" and blob[18:28] == bytes(4)+b"\5CATIA"
                and le(blob, 28) == size-32 and blob[32:38] == b"\5DocId"
                and blob[38:46] == struct.pack("<H", size-40)+b"\1\4File")
        key = blob[2:18]
        require(key != bytes(16) and key not in seen)
        seen.add(key)
        if index in (3, 6 if count == 6 else 4):
            if index == 3:
                model = key
            name = b"ProductModel.feat" if index == 3 else b"ObjectSpecsModeler.feat"
            require(blob[46:] == b"\4feat"+struct.pack("<H", len(name))+name
                    and (uses, copies) == ((13, 1) if index == 3 else (1, 0)))
            continue
        require(copies in (1, 2) and uses == 3*copies
                and blob[46:56] == b"\7CATPart"+struct.pack("<H", size-56))
        path = blob[56:]
        require(re.fullmatch(rb"[A-Za-z]:\\[\x20-\x7e]+", path)
                and path.lower().endswith(b".catpart") and b"/" not in path
                and b":" not in path[2:] and not {b"", b".", b".."} & set(path.split(b"\\")))
        parts[key] = index, copies, label(path.rsplit(b"\\", 1)[-1].decode("ascii"))
    finish(reader, b"\x9f"+b"".join(struct.pack("<BI", 36, i) for i in range(1, count+1))+END)
    require(sum(copies for _, copies, _ in parts.values()) == len(COMPONENTS)
            and len({name.lower() for _, _, name in parts.values()}) == len(parts))
    return model, parts


def product_data(outer):
    """The one-based index counts eight-byte blocks, not stream offsets."""
    data = one(b for k, b in outer if k == "Data")
    index = one(b for k, b in outer if k == "Indexe")
    require(len(index) == 136 and 200 < len(data) <= 64*1024 and len(data) % 8 == 0)
    sizes = ((1, len(data)-200, b"CATProdCont\0CATFeatCont\0"),
             (7, 96, b"CATCompoundCont\0CATContainer\0"),
             (13, 104, b"CameraStartupContainer\0CATFeatCont\0"))
    ranges = []
    for i, (ident, size, name) in enumerate(sizes):
        at = i*48
        start = (le(index, at+20)-1)*8
        require(0 <= start <= len(data)-size and le(index, at+16) == 0x1000001+i
                and le(index, at+24) == le(index, at+28) == le(data, start) == ident
                and 8*le(data, start+4) == size and data.startswith(name, start+40))
        ranges.append((start, start+size))
    ends = sorted(ranges)
    require(ends[0][0] == 0 and ends[-1][1] == len(data)
            and all(a[1] == b[0] for a, b in zip(ends, ends[1:])))
    start, stop = ranges[0]
    product = data[start:stop]
    require(product[64:72] == b"\3\0\xf7\0\3\0\0\0" and product[72:88] != bytes(16)
            and product[152:168] == b"CATProdCont"+bytes(5)
            and product[168:172] == b"\5\0\xfc\x3f" and 168+8*le(product, 172) == len(product))
    # The camera and document also have storage properties of their own.
    kind = b"4\nCATProduct"
    storage = one(b for k, b in outer if k == "\3CATStorageProperty" and b.startswith(kind, 185))
    require(storage[197:] == b"\x9f\xa0\2"+bytes(4)+kind+b"\x9f;\x10"+bytes(16)
            +b";\x10"+product[72:88]+END)
    return product[176:]


def selector(reader, names):
    # These small dictionaries use only direct one-byte selectors.
    index = reader.byte()-0x34
    require(0 <= index < len(names))
    return names[index]


def external(reader, role):
    expect(reader, b"\xe5\x2e\0\0\0\x11\3")
    key = take(reader, 16)
    expect(reader, b"\7\0\0\0\5\0\11"+struct.pack("<I", role)+b"\0\x0c"+bytes(10)+b"\4")
    stamp = reader.word()
    require(stamp)
    return key, stamp


def pose(reader, names):
    """Three local axes in assembly coordinates, then the saved offset."""
    require(selector(reader, names) == "_Position" and reader.integer("feature") > 0)
    expect(reader, b"\xe8\xf4\7\x37\x8d\x81")
    values = []
    for _ in range(12):
        tag = reader.byte()
        value = struct.unpack("<d", take(reader, 8))[0] if tag == 0xe6 else {0xe7: 1., 0xe8: 0., 0xe9: -1.}[tag]
        require(abs(value) <= 1e6)
        values.append(value)
    require(reader.byte() == 0xfe and selector(reader, names) == "_Reps")
    finish(reader, b"\x81\xe8\xe0\x1a\x37\xfe\xfe\xfe")
    a, b, c = values[:3], values[3:6], values[6:9]
    require(all(abs(math.hypot(*axis)-1) < 1e-10 for axis in (a, b, c))
            and abs(sum(x*y for x, y in zip(a, b))) < 1e-10
            and math.dist(c, [a[i-2]*b[i-1]-a[i-1]*b[i-2] for i in range(3)]) < 1e-10)
    return values[9:]


def attributes(reader, names, root=False):
    """Consume the complete typed attribute list, including empty child lists."""
    extended = "_Revision" in names
    empty = b"\xe8\xe0\x1a\x37\xfe"
    links = b"\xe8\xf4\x1a\x37\xfe"

    def field(name, packet, stamp=None):
        require(selector(reader, names) == name)
        number = reader.integer("feature")
        require(number == stamp if stamp is not None else number > 0)
        expect(reader, packet)

    def text(name, stamp=None):
        field(name, b"\xe8\xc0\x12\x37", stamp)
        value = selector(reader, names)
        expect(reader, b"\xfe")
        return value

    field("_ViewsList", empty+b"\xfe", 0)
    field("_Connectors", links+b"\xfe", 0)
    if root and extended:
        require(text("_Revision") == "")
    field("_RepresentedBy", links+b"\xfe", 0)
    field("_Component", links+b"\xfe", None if root else 0)
    if root:
        if extended:
            require(text("_Source") == "Unknown")
        field("_PartNumber", b"\xe8\xc1\x12\x37")
        name = label(selector(reader, names))
        expect(reader, b"\xfe")
        if extended:
            for key in ("_Definition", "_Nomenclature", "_DescriptionRef"):
                require(text(key) == "")
        field("_BagRepsList", empty+b"\xfe", 1)
        field("_PrdVersion", b"\xe8\xc0\x1c\x37\x84\xfe", 1)
    else:
        if extended:
            require(text("_DescriptionInst") == "")
        name = label(text("_InstanceName"))
        field("_BagRepsList", b"\xe9\xe0\x1a\x20\x37\xfe\xfe", 0)
    for key in ("_PubConnectors", "_AttrForLiterals"):
        field(key, empty+b"\xfe", 0)
    if root:
        field("_RefProduct", b"\xe8\xc1\x17\x37\xfe\xfe")
    field("_Disciplines", empty+b"\xfe", 0)
    finish(reader, b"\xfe")
    return name


def structure(data, model, parts):
    reader = _Reader(data)
    expect(reader, _R21_HEADER)
    catalog_at = reader.word()
    header = reader.frame(12)
    expect(header, b"\x84")
    for role in (2, 22, 23):
        expect(header, b"\x84")
        require(external(header, role)[0] == model)
        expect(header, b"\xe6\x81")
    finish(header)
    require(reader.integer("feature") == 12)
    table, graph, visual = (reader.frame(i) for i in (4, 8, 11))
    require(reader.byte() == 0xfe and reader.at == catalog_at)
    names = _catalog(reader.frame(2), required="IsRoot")
    require(len(names) <= 64 and len(set(names)) == len(names))
    finish(reader, bytes((-reader.at) % 8))
    # There is no per-instance show/hide information in these groups.
    expect(visual, b"\x81\x82")
    require(selector(visual, names) == "IsRoot")
    finish(visual, b"\x83\x82"+b"\x81"*10)

    def entity(i, flags, kind, runtime):
        row = table.frame(5)
        require(row.byte() == 0)
        definition, value = row.frame(6), row.frame(7)
        require(row.byte() == 0x80 and row.word() and row.byte() == 0 and row.at == row.end)
        expect(definition, bytes(flags))
        require(selector(definition, names) == kind)
        name = selector(definition, names)
        require(definition.byte() == 0xea and definition.word() == i)
        if i == 1:
            expect(definition, b"\xfe\xf6")
            require(take(definition, 16) != bytes(16))
        else:
            require(definition.byte() == 0x80 and definition.word() and definition.byte() == 0)
            if flags == (0, 9):
                require(definition.integer("feature") in (1, 2))
        stamp = definition.integer("feature")
        for _ in range(2):
            require(definition.byte() == 0x80 and definition.word())
        finish(definition, b"\3"+runtime)
        return name, value, stamp

    manager, value, _ = entity(1, (1, 4), "CATCatalogManager", b"\x80\xff\xff\xff\xff")
    require(manager == "catalogManager" and selector(value, names) == "catalogLinks")
    finish(value, bytes.fromhex("81e8e01837838182e8016f8183e8016f81fe"))
    root, value, _ = entity(2, (0, 0), "ASMPRODUCT", b"\x82")
    require(attributes(value, names, root=True) == root)
    bag, value, _ = entity(3, (0, 4), "PRDBAGREP", b"\x83")
    require(bag == "3DIC" and selector(value, names) == "_Version")
    expect(value, b"\xd3\xb3\xe8\xc0\x1c\x37\x84\xfe")
    require(selector(value, names) == "_Reps")
    finish(value, b"\x81\xe8\xe0\x1a\x37\xfe\xfe\xfe")
    finish(graph.frame(9), b"\1\x34\x7c\x0a\7\0\0\0\xfe")
    row = graph.frame(9)
    expect(row, b"\4\1\x82")
    refs = row.frame(10)
    finish(row)
    require(selector(refs, names) == "_Component")
    expect(refs, b"\x84\x81")
    stamps = {}
    for i in COMPONENTS:
        require(refs.integer("feature") == i)
        stamps[i] = refs.integer("feature")
    require(len(set(stamps.values())) == 3 and selector(refs, names) == "_BagRepsList")
    expect(refs, b"\x82\x81\x84\x81")
    require(selector(refs, names) == "_RefProduct")
    finish(refs, b"\x83\xfe")
    finish(graph.frame(9), b"\x14\1\x83\x83\x7c\x0a\7\0\0\0\xfe")

    rows = []
    used = Counter()
    labels = {}
    for i in COMPONENTS:
        product, value, stamp = entity(i, (0, 9), "ASMPRODUCT", b"\x82")
        require(stamp == stamps[i] and stamp > 0)
        instance = attributes(value, names)
        bag, value, _ = entity(i+1, (0, 0), "PRDBAGREP", b"\x83")
        require(bag == "3DIC")
        offset = pose(value, names)
        shape, value, _ = entity(i+2, (0, 4), "PRDREP", b"\x84")
        require(shape == "Shape 1")
        finish(value, b"\xfe")
        # All three references must point at the same document, both
        # by 16-byte identity and by its index in the symbol table.
        for j, field in enumerate(("_BagRepsList", "_Reps", None)):
            row = graph.frame(9)
            expect(row, b"\x14\0")
            key, version = external(row, 2+j)
            if j == 0:
                target = key
            elif j == 1:
                bag_version = version
            else:
                require(version == bag_version)
            require(key == target)
            index, _, basename = parts[key]
            require(row.integer("feature") == index
                    and row.integer("feature") == (i+j-1 if j else 2))
            link = row.frame(10)
            finish(row)
            if field:
                require(selector(link, names) == field)
                expect(link, bytes((0x82, 0x81, 0x81+i+j+1, 0x81)))
            finish(link, b"\xfe")
        used[key] += 1
        require(labels.setdefault(key, product) == product)
        rows.append(dict(instance=instance, product=label(product), file=basename, offset=offset))
    finish(table, b"\xde")
    finish(graph)
    require(used == {k: copies for k, (_, copies, _) in parts.items()}
            and len({r["instance"] for r in rows}) == len(rows))
    return dict(root=root, rows=rows)


def preview(data):
    require(len(data) <= LIMIT and data.count(MAGIC) == 1)
    outer = streams(data)
    model, parts = documents(one(b for k, b in outer if k == "\3CATDocumentProperty"))
    result = structure(product_data(outer), model, parts)
    images = [b for k, b in outer if k == "\5CATPreview"]
    image = b""
    if (len(images) == 1 and len(images[0]) <= 65536
            and images[0].startswith(bytes(4)+b"\xff\xd8") and images[0].endswith(b"\xff\xd9")):
        image = images[0][4:]
    return b"formatlas-catproduct-v1\n"+json.dumps(result, allow_nan=False).encode()+b"\n"+image
