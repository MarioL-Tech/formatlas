"""Checked CATPart display packets, not a reconstruction of CATIA solids.

Layout reference: cadmpeg's CATIA specification §§3, 5, 6 (CC BY 4.0).
See docs/catia.md. Only single-3DRep layouts with one- or two-byte handles.
"""
import math
import re
import struct

from catia_cgm import (ChamferRing, CompactRing, ForwardSleeve, RootRing, Shell, Sleeve, SmallRootRing, Socket, Support,
                       check_normal, check_ring, references)
from catia_visibility import check_visibility
from catia_linked import LinkedSolid
from catia_clip import SplitRing
from catia_thin import check_solid


def require(condition):
    if not condition:
        raise ValueError("Unsupported CATPart display layout")


def one(items):
    result, = items
    return result


def le(data, pos):
    return struct.unpack_from("<I", data, pos)[0]


def be(data, pos):
    return struct.unpack_from(">I", data, pos)[0]


MAGIC = b"V5_CFV2\0"
DELIMITER = b"\x10\x24\x04\xff\xff\0\0\0"
FRAME = b"\x04\xfd\xff\0\0\0\x01"
FBB = re.compile(rb"[\x30\xb0]\x04\x04\xff")
NO_DATUM, RING, DRILLED, PLACED, TOOL, PLANAR, PAD = range(7)


def streams(data):
    """Reassemble ordered logical extents covering the data region once."""
    require(data.startswith(MAGIC) and data[16:56] == b"\xff" * 8 + bytes(32))
    offset, size = struct.unpack_from(">II", data, 8)
    require(64 < offset and offset + size == len(data) and 128 <= size <= 512 * 1024)
    d = data[offset:]
    require(d.startswith(b"CATIA_V5 CB0001\0") and d.endswith(b"CB__END\0")
            and be(d, size - 12) == size)
    entries = []
    ranges = []
    previous = 0
    # The size field counts 86 fixed bytes and 20 per extent (at most eight).
    for marker in re.finditer(rb"\x00[\x6a-\xf6]\0\0", d):
        pos = marker.start()
        count, remainder = divmod(d[pos+1] - 86, 20)
        if remainder or be(d, pos+80) != count:
            continue
        require(len(entries) < 1024 and pos >= previous + 11 and d[pos-3:pos] == bytes(3))
        # UTF-16LE names include the NUL, then one padding byte. The
        # directory can have additional non-stream entries between them.
        # A printable character inside the name can itself look like
        # a length. Require the complete frame, not such a suffix.
        starts = (i for i in range(max(previous + 4, pos - 257), pos - 10)
                  if d[i] == pos - i - 3 and not d[i+1] and d[i-4:i] == bytes(4)
                  and not any(d[i+3:pos-3:2]) and all(d[i+2:pos-3:2]))
        start = one(starts)
        name = d[start+2:pos-3].decode("utf-16le")
        length = be(d, pos + 12)
        extents = []
        size_so_far = 0
        for i in range(count):
            begin, physical, logical, at, reserved = struct.unpack_from(">5I", d, pos+84+20*i)
            require(at == size_so_far and reserved == 0 and physical == logical > 0
                    and 64 <= begin < begin + physical <= offset)
            extents.append((begin, begin + physical))
            size_so_far += physical
        require(size_so_far == length)
        ranges.extend(extents)
        entries.append((name, extents))
        previous = pos + 84 + 20*count
    require(previous + 12 == size)
    end = 64
    for begin, stop in sorted(ranges):
        require(begin == end)
        end = stop
    require(end == offset)
    return [(name, b"".join(data[a:b] for a, b in extents)) for name, extents in entries]


def declarations(data, kind):
    return (m.start() for m in re.finditer(kind + b"\0", data)
            if m.start() >= 40 and data[m.start()-32:m.start()-28] == b"\x01\0\x03\0"
            and data[m.start()-24:m.start()-16] == b"\x01\0\x6c\0\x02\0\0\0"
            and data[m.start()-8:m.start()-4] == b"\x02\0\x81\x20")


def declared(outer, kind):
    """Resolve declaration -> metadata stream -> content, not a filename."""
    data = one(s for name, s in outer if name == "Data")
    return content(outer, data, one(declarations(data, kind)))


def content(outer, data, pos, *, storage_only=False, companion=False):
    classes = re.match(rb"[!-~]+\0[!-~]+\0+\x03\0\xf7\0\x03\0\0\0", data[pos:pos+256])
    require(classes)
    key = "%x_%x_%08x_%x" % struct.unpack_from(">4I", data, pos + classes.end())
    meta = one(s for name, s in outer if name == key)
    names = ["\x03CATStorageProperty"] if storage_only else ["\x03CATPropertySets", "\x03CATStorageProperty"]
    if companion:
        names.insert(0, None)
    require(be(meta, 0) == len(meta) and be(meta, 8) == len(names)+1)
    values = []
    p = 12
    for _ in range(len(names)+1):
        length, _, tag, n = struct.unpack_from(">IIHI", meta, p)
        require(tag == 2 and length == n + 14 and 2 <= n <= 256 and p + length <= len(meta))
        value = meta[p+14:p+length].decode("utf-16be")
        require(value.endswith("\0"))
        values.append(value[:-1])
        p += length
    if companion:
        names[0] = values[0]
        require(values[0].startswith("Cont_") and values[-1] == "Cont_" + key
                and one(s for name, s in outer if name == values[0]) == b"\0")
    require(p == len(meta) and values[:-1] == names and values[-1].startswith("Cont_"))
    if storage_only:
        require(values[-1] == "Cont_" + key)
    return one(s for name, s in outer if name == values[-1])


def part_geometry(outer, display):
    """Keep the part's CGM stream separate from the drawing's restarted group."""
    data = one(s for name, s in outer if name == "Data")
    part, seen, graphics, drawing = (one(declarations(data, key)) for key in
                                     (b"CATPrtCont", b"CATSeeBodyCont", b"CATCGRCont", b"CATDrwCont"))
    geometry, other = declarations(data, b"CGMGeom")
    restart = one(declarations(data, b"V4AnndCont"))
    require(part < geometry < seen < graphics < drawing < restart < other and le(data, restart-28) == 1
            and all(data.startswith(b"CGMGeom\0CATContainer\0", i) for i in (geometry, other))
            and [le(data, i-28) for i in (part, geometry, seen, graphics, drawing, other)]
            == [2, 3, 5, 8, 11, 3])
    require(content(outer, data, graphics, storage_only=True) == display)
    return content(outer, data, geometry, storage_only=True)


def allocation_boxes(data, slots):
    """Cross-check both visible allocations against the framed CGM run (§§3.1, 6)."""
    release = struct.pack("<I", 21) + b"2018Fall@3DExperience"
    require(data[0] == 1 and le(data, 1) == len(data)-5 and data.startswith(release*2, 5)
            and data[78:82] == struct.pack("<I", 4) and data[86] == 0x82
            and data[95:98] == b"\0\x17\x01")
    for at, slot in zip((87, 91), slots, strict=True):
        require(data[at] == 0x38 and int.from_bytes(data[at+1:at+4], "little") == slot)
    # This dialect has a five-byte opening, two counted release strings,
    # fixed metadata and two three-byte allocation references. The run
    # length immediately precedes the first frame; never scan for 5B.
    boxes = []
    following = []
    for address, flag, kind, pos, size in allocation_records(data, 109):
        if following:
            require(flag == 3 and kind == following.pop())
        if address in slots:
            require(not following and flag == 0x13 and kind == 0x5b and address == slots[len(boxes)])
            # Solid owns 65 -> 60 -> 61; the datum has separate vertex records.
            following = [0x61, 0x60, 0x65] if not boxes else [0x5d]*3
            prefix = b"\x81\x03\x05\x01" if not boxes else b"\x81\x06\x44\x05\x01"
            require(size == len(prefix)+26 and data.startswith(prefix, pos)
                    and data[pos+size-2:pos+size] == b"\xf4\xea")
            bounds = struct.unpack_from("<6f", data, pos+len(prefix))
            require(all(math.isfinite(x) for x in bounds))
            boxes.append(tuple(zip(bounds[::2], bounds[1::2])))
    require(len(boxes) == 2 and not following)
    return boxes


def allocation_records(data, pos):
    end = pos + le(data, pos-4)
    require(end <= len(data) and end-pos <= 2*1024*1024)
    remaining = None
    if pos == 71:  # V5R21: the count is independent of the sparse allocation addresses.
        require(data[49:52] == b"\xb5\x77\x18" and pos < end)
        remaining, = struct.unpack_from("<H", data, 52)
    address = 0
    while pos < end:
        tag, flag, kind = data[pos:pos+3]
        require(tag in (0xa5, 0xb2, 0xb3, 0xb4) and flag in (3, 0x13, 0x83))
        size = le(data, pos+3) if tag == 0xa5 else data[pos+3]
        pos += 7 if tag == 0xa5 else 4
        width = 1 if tag == 0xa5 else tag-0xb1
        lead = data[pos]
        if width == 1:
            require(lead % 4 == 1)
            step = lead >> 2
        else:
            require(lead == 4*(width-1))
            step = int.from_bytes(data[pos+1:pos+width], "little")
        address += step
        pos += width
        require(step and size and pos+size <= end)
        if remaining is not None:
            # Pad stops at the last body without advancing the iterator again.
            remaining -= 1
            require(remaining >= 0 and (remaining == 0) == (pos+size == end))
        yield address, flag, kind, pos, size
        pos += size


def box_planes(axes):
    """Four side planes with axial limits, then the two end caps."""
    require(all(a == -b and b > 0 for a, b in axes))
    x, y, z = (b for _, b in axes)
    for u, v, code, sign, width in ((-x, y, 0x5e, 1, x), (-x, -y, 0x5d, 1, y),
                                    (x, -y, 0x5e, -1, x), (x, y, 0x5d, -1, y)):
        yield (u, v, 0.), (code, sign, 1., 0., 2*width, -z, z)
    for height in (-z, z):
        yield (0., 0., height), (0xee, 1., 1.)


def check_box_plane(record, origin, tail):
    # The sketch's projected width and first corner can differ from
    # the exact box by one and two binary64 steps respectively.
    actual = struct.unpack("<3dB6d" if len(tail) == 7 else "<3dB2d", record)
    for i, (a, b) in enumerate(zip(actual, (*origin, *tail), strict=True)):
        require(abs(a-b) <= (2*math.ulp(b) if i in (0, 7) else 0))


def pad_roster(data, slot, surf, bounds, *, box=None):
    """Match the display tags to the complete CGM body before the visible allocation."""
    tags = {}
    incidence = [set() for _ in range(6)]
    offset = 14
    for kind, count in ((0x5f, 6), (0x5e, 12), (0x5d, 8)):
        for _ in range(count):
            tag = le(surf, offset + (kind != 0x5f))
            require(tag not in tags)
            tags[tag] = kind
            if kind == 0x5f:
                offset += 47 + surf[offset+4]
            else:
                offset += 7 + struct.unpack_from("<H", surf, offset+5)[0] + (2 if kind == 0x5e else 0)
                if box and kind == 0x5e:
                    left, right = surf[offset-2:offset]
                    require(left != right and max(left, right) < 6)
                    incidence[left].add(tag)
                    incidence[right].add(tag)
    require(offset == len(surf))
    # Earlier bodies include construction planes and the sketch. Only
    # one body has this box and the 65 -> 60 -> 61 solid prefix.
    prefix = b"\x81\x37\x01\0\0\0\x01" + bounds + b"\xea\x0f"
    records = allocation_records(data, 71)
    for body, flag, kind, pos, size in records:
        if (flag, kind) == (0x13, 0x5b) and data[pos:pos+size] == prefix:
            break
    else:
        raise ValueError("Missing CGM pad body")
    if box:
        (solid,), _ = references(body, prefix)
        faces = dict(zip(list(tags)[:6], box_planes(box), strict=True))
        planes = {}
        loops = {}
        curves = {}
    for expected in (0x65, 0x60, 0x61):
        address, flag, kind, pos, size = next(records, (0, 0, 0, 0, 0))
        require((flag, kind) == (3, expected))
        if box:
            # Both body records point at the same solid. Its shell must
            # list exactly the six planar patches in display order.
            if expected == 0x65:
                require(address == solid and data[pos:pos+size] == b"\x81\3\1\0\0\0\3\0")
            elif expected == 0x60:
                require(address == solid+1 and data[pos:pos+size] == b"\x81\3")
            else:
                require(address == solid+2 and references(address, data[pos:pos+size]) ==
                        (list(tags)[:6], b"\xf1\1\xff\xff"))
    for address, flag, kind, pos, size in records:
        if kind == 0x5b:
            if box:
                require(not faces and not planes and not loops and not curves)
            require(not tags and address == slot and flag == 0x13 and pos+size == len(data)-91)
            require(size == 34 and data[pos:pos+2] == b"\x81\x04" and data[pos+3:pos+8] == b"\1\0\0\0\1"
                    and data[pos+8:pos+34] == bounds + b"\xff\xff")
            if box:
                require(references(address, data[pos:pos+size])[0] == [solid])
            return
        if box and kind == 0x5f:
            (plane, loop), tail = references(address, data[pos:pos+size])
            require(address in faces and address == next(iter(faces)) and plane not in planes
                    and loop not in loops and address < loop < plane < slot
                    and tail == (b"\1\0" if len(faces) <= 2 else b"\xff\xff"))
            loops[loop] = plane, incidence[6-len(faces)]
            planes[plane] = faces.pop(address)
        if box and kind == 98:
            refs, tail = references(address, data[pos:pos+size])
            require(flag == 3 and address in loops and len(refs) == 9)
            plane, edges = loops.pop(address)
            require(refs[-1] == plane and len(edges) == 4 and set(refs[1:8:2]) == edges)
            for curve in refs[:8:2]:
                require(plane < curve < slot and curve not in curves)
                curves[curve] = plane
            require(tail == (b"\x84A\xdb\6\0\0" if len(planes[plane][1]) == 3 else b"\x84A\xda\r\0\0"))
        if box and kind == 39:
            require(flag == 3 and not faces and not loops and address in planes)
            check_box_plane(data[pos:pos+size], *planes.pop(address))
        if box and kind == 24:
            require(flag == 3 and address in curves and size in (27, 51)
                    and references(address, data[pos:pos+size], 1)[0] == [curves.pop(address)])
        if kind in (0x5d, 0x5e, 0x5f):
            require(flag == 3 and tags.pop(address, None) == kind)
    raise ValueError("Missing CGM pad allocation")


def r21_geometry(outer, display, slot):
    data = one(s for name, s in outer if name == "Data")
    part, geometry, seen, graphics = (one(declarations(data, key)) for key in
                                     (b"CATPrtCont", b"CGMGeom", b"CATSeeBodyCont", b"CATCGRCont"))
    require(part < geometry < seen < graphics and data.startswith(b"CGMGeom\0CATContainer\0", geometry)
            and [le(data, i-28) for i in (part, geometry, seen, graphics)] == [2, 3, 5, 8]
            and content(outer, data, graphics, storage_only=True) == display)
    data = content(outer, data, geometry, storage_only=True)
    release = struct.pack("<I", 18) + b"2011Spring@3ds.com"
    require(data[0] == 1 and le(data, 1) == len(data)-5 and data.startswith(release*2, 5)
            and data[54:56] == b"\x81\x18" and struct.unpack_from("<H", data, 56)[0] == slot
            and data[58:60] == b"\x17\0" and 71+le(data, 67)+91 == len(data))
    return data


def pad_bounds(data, slot, surf, rep):
    """The two round ends extend beyond their sampled polygon extrema."""
    points, _ = positions(rep, pad=True)
    xs, ys, zs = zip(*points)
    x = (max(xs)+min(xs))/2
    r = (max(xs)-min(xs))/2
    # Face order: half-cylinder, tangent plane, half-cylinder, tangent
    # plane and both caps. Each cylinder spans the full width of the pad.
    ends = []
    start = 14
    for kind in (0x33, 0x32, 0x33, 0x32, 0x32, 0x32):
        require(surf[start+7] == kind)
        if kind == 0x33:
            wall = Revolution(surf, start)
            require(wall.axis == (0., 0., 1.) and wall.sign == 1 and wall.radius == r
                    and abs(wall.origin[0]-x) < 1e-6 and wall.origin[2] == (max(zs)+min(zs))/2)
            ends.append(wall.origin[1])
        start += 47 + surf[start+4]
    bottom, top = sorted(ends)
    require(bottom < top and min(ys) < bottom and max(ys) > top and len(set(zs)) == 2)
    box = ((x-r, x+r), (bottom-r, top+r), (min(zs), max(zs)))
    bounds = [v for a, b in box for v in (a-.1, b+.1)]
    pad_roster(data, slot, surf, struct.pack("<6f", *bounds))
    return box


def axis_system(data, slot, *, placed=False):
    """Verify a datum triad, not another solid or a part transform."""
    require(len(data) == 376 and data.startswith(b"\0\x64\xff\x89\xfe\xff\xff\0\0\x04" + FRAME)
            and le(data, 38) == slot and data[42:47] == b"\xff\xff\x02\0\x07")
    # Origin, labelled x/y/z directions and three coordinate planes.
    pos, previous = 47, slot
    style = data[pos+29-6]  # Third byte of the origin record's eight-byte trailer.
    require(style == 4 or (placed and style == 12))

    def record(kind, size):
        nonlocal pos, previous
        entry = data[pos:pos+size]
        require(entry[0] == kind and le(entry, 1) > previous and entry[5:7] == bytes(2)
                and entry.endswith(bytes((0, 0x14, style)) + b"\xff"*5))
        previous = le(entry, 1)
        pos += size
        return entry[7:-8]

    point = record(0x54, 29)
    origin = point[2:]
    require(point[:2] == b"\x05\x01" and all(math.isfinite(x) for x in struct.unpack("<3f", origin)))
    if placed:
        require(data[26:38] == origin)
    directions = []
    for i, label in enumerate(b"xyz"):
        row = record(0x55, 44)
        require(row[:12] == origin and row[24:] == b"\x0a\0\x01\x01" + bytes([label]))
        direction = struct.unpack_from("<3f", row, 12)
        require(abs(math.hypot(*direction)-1) < 1e-6
                and all(abs(dot(direction, v)) < 1e-6 for v in directions))
        if not placed:
            require(row[12:24] == struct.pack("<3f", *(float(j == i) for j in range(3))))
        directions.append(direction)
    require(math.dist(cross_product(*directions[:2]), directions[2]) < 1e-6)

    def exact(vector):
        # Every finite binary32 coordinate is an integer multiple of
        # 2^-149. Keep even the smallest term when adding the diagonals.
        return tuple(int(math.ldexp(x, 149)) for x in vector)

    axes = [exact(d) for d in directions]
    for i in (2, 0, 1):
        plane = record(0x56, 56)
        u, v = struct.unpack_from("<3f", plane, 12), struct.unpack_from("<3f", plane, 24)
        require(plane[:12] == origin and plane[36:] == struct.pack("<fB", 10., 1)
                and dot(u, directions[i]) == dot(v, directions[i]) == 0
                and abs(math.hypot(*u)-1) < 1e-6
                and abs(math.hypot(*v)-1) < 1e-6 and abs(dot(u, v)) < 1e-6)
        # XY, YZ, ZX store ordered diagonals, not an arbitrary basis in
        # the plane. Their sum and difference point along the labelled axes.
        u, v = exact(u), exact(v)
        for sign, axis in ((1, axes[(i+1) % 3]), (-1, axes[(i+2) % 3])):
            along = tuple(a + sign*b for a, b in zip(u, v))
            require(not any(cross_product(along, axis)) and dot(along, axis) > 0)
    require(pos == len(data))


def ring_directory(data, *, compact=False, thin=False):
    """Walk both copies of each named entry. Record 1 has no name or stream."""
    offset, size = struct.unpack_from(">II", data, 8)
    require(data.startswith(MAGIC) and data[16:56] == b"\xff"*8 + bytes(32)
            and 64 < offset and offset + size == len(data) and 256 <= size <= 512*1024)
    d = data[offset:]
    require(d.startswith(b"CATIA_V5 CB0001\0N\x03\xe8\0\x40\0\x0c")
            and d.endswith(struct.pack(">I", size) + b"CB__END\0"))
    count, last = struct.unpack_from(">HH", d, 23)
    anonymous = 2 if thin else int(not compact)
    require(1 <= count <= 1024 and last == count+1 and be(d, 31) == len(data)
            and d[35:150] == bytes(31) + struct.pack(">HI74xI", 86+20*anonymous, 1, anonymous))
    # Unnamed ranges each start at logical zero. Account for them in
    # the physical partition without supplying bytes to named streams.
    ranges = []

    def extent(at, logical):
        begin, length, stored, start, reserved = struct.unpack_from(">5I", d, at)
        require(length == stored > 0 and start == logical and not reserved
                and 64 <= begin < begin+length <= offset)
        ranges.append((begin, begin+length))
        return length

    for i in range(anonymous):
        extent(150+20*i, 0)
    pos = 158+20*anonymous
    require(d[pos-8:pos] == bytes(8))
    entries = {}
    for ident in range(2, last+1):
        parent, kind, length = struct.unpack_from(">3I", d, pos)
        require((parent == 0 if ident == 2 else parent in entries and entries[parent][0] == 1)
                and kind in (1, 2))
        n, = struct.unpack_from("<H", d, pos+79)
        h = pos+82+n
        require(8 <= n <= 256 and not n % 2 and d[h-3:h] == bytes(3)
                and not any(d[pos+82:h-3:2]) and all(d[pos+81:h-3:2]))
        name = d[pos+81:h-3].decode("utf-16le")
        k = be(d, h+80)
        require(1 <= k <= 8 and d[h:h+8] == struct.pack(">HIH", 86+20*k, ident, kind)
                and d[pos+4:pos+76] == d[h+8:h+80])
        first = len(ranges)
        total = 0
        for j in range(k):
            total += extent(h+84+20*j, total)
        require(total == length)
        entries[ident] = kind, parent, name, ranges[first:]
        pos = h+84+20*k
    require(pos+12 == size and entries[2][0] == 1 and entries[3][:3] == (1, 2, "CATIA1"))
    end = 64
    for start, stop in sorted(ranges):
        require(start == end)
        end = stop
    require(end == offset)
    result = []
    for ident, (kind, parent, name, spans) in entries.items():
        s = b"".join(data[a:b] for a, b in spans)
        if kind == 1:
            require(ident in (2, 3) or parent == 3)
            children = {i: r[2] for i, r in entries.items() if r[1] == ident}
            require(1 <= len(children) <= (count if ident == 3 else 4) and be(s, 0) == len(s)
                    and be(s, 4) == ident and be(s, 8) == len(children))
            p = 12
            while children:
                child = be(s, p+4)
                require(child in children)
                label = children.pop(child)
                encoded = (label+"\0").encode("utf-16be")
                row = struct.pack(">IIHI", 14+len(encoded), child, entries[child][0], len(encoded)) + encoded
                require(s.startswith(row, p))
                p += len(row)
            require(p == len(s))
        if name.startswith("Cont_"):
            require(entries[parent][1] == 3)
        result.append((name, s))
    return result


def check_style(style):
    require(style[:7] == b"\xff\3\1\1\1\0\1"
            and all(math.isfinite(x) for x in struct.unpack_from("<15f", style, 7))
            and style[67:76] == b"\0\0\1\1\5\0\0\0\0"
            and style[76:152] == struct.pack("<3f", 1, 1, 1) + struct.pack("<f12x", 1)*4
            and style[152:] == b"\1\0\xff")


def ring_scene(outer, display, main, surf, slot, *, profile=ChamferRing):
    compact = profile is CompactRing
    forward = profile is ForwardSleeve
    sleeve = profile is Sleeve or forward
    root_style = sleeve or profile in (RootRing, SmallRootRing)
    data = one(s for name, s in outer if name == "Data")
    part, geom, seen, graphics = [one(declarations(data, key)) for key in
                                  (b"CATPrtCont", b"CGMGeom", b"CATSeeBodyCont", b"CATCGRCont")]
    ids = [2, 3, 5, 8] if sleeve else [2, 4, 6, 8]
    require(part < geom < seen < graphics and [le(data, i-28) for i in (part, geom, seen, graphics)] == ids
            and content(outer, data, graphics, storage_only=True) == display)
    g = content(outer, data, geom, storage_only=True)
    require(g[0] == 1 and le(g, 1) == len(g)-5 and g[5:49] == (b"\x12\0\0\0" + b"2011Spring@3ds.com")*2
            and g[53:59] == struct.pack("<BBBHB", 1, 129, 24, slot, 23))
    layout = profile(g, allocation_records(g, 71), slot)
    mid, r = layout.height/2, layout.outer+.1
    if profile is SmallRootRing:
        # This scene stores the sphere of the binary32 padded extents.
        r, = struct.unpack("<f", struct.pack("<f", r))
    sphere = FRAME + struct.pack("<x5f", math.hypot(mid+.1, r, r), 0., mid, 0., 0.)
    if sleeve:
        sphere = FRAME + struct.pack("<x5f", math.hypot(mid+.1, r, r), 0., 0., 0., mid)
    h = 103 if compact else 252
    tool = 205 if root_style else 56
    if sleeve:
        tool, h = 252, 299
        sibling = FRAME[:-1] + struct.pack("<xxf16xI", 1., 3)
        require(main[196:243] == bytes([3 if forward else 5]) + b"\0\0\0\0\x62\0\0\4"
                + sibling + b"\xff\3\1\0\0\xff")
    ancestors = [le(main, p+28) for p in (9, tool, h)]
    require(main[6:9] == (b"\0\0\5" if profile is RootRing else b"\0\0\4")
            and all(main.startswith(sphere, p) for p in (9, tool, h, h+52))
            and main[tool-9:tool] == bytes([0 if sleeve else 3]) + b"\0\0\0\0\x62\0\x30\4"
            and main[h-9:h] == b"\1\0\0\0\0\x62\0\x30\4"
            and main[h+32:h+45] == b"\xff\3\1\0\0\xff\1\0\0\0\0\x95\xff"
            and main[h+49:h+52] == b"\0\x30\4" and le(main, h+80) == slot)
    styled = None if compact else (9 if root_style else tool)
    for pos in (9, tool):
        start = pos+32
        if pos != styled:
            require(main[start:start+6] == b"\xff\3\1\0\0\xff")
            continue
        check_style(main[start:start+155])
    end = h+45 + le(main, h+45)
    empty = b"\x62\0\0\x14" + FRAME[:-1] + struct.pack("<xxf20x", 1.) + b"\xff\xff\1\0\0\xff" + bytes(4)
    first = 0 if compact else 1
    empty_count = 1 if forward else 2+sleeve
    require(main[end:] == b"".join(bytes((1, i)) + empty for i in range(first, first+empty_count))
            + struct.pack("<f", 1.))
    check_visibility(content(outer, data, part, companion=not sleeve), ancestors, r21=True,
                     chamfer=not sleeve, compact=compact, root_style=root_style, sleeve=sleeve,
                     short_graph=forward)
    return main[h+84:end], surf, layout, False


def linked_scene(outer, display, main, surf):
    """One direct Solid with per-face locators, not an operation history."""
    data = one(s for name, s in outer if name == "Data")
    keys = (b"CATPrtCont", b"CGMGeom", b"CATMFBRP", b"CATSeeBodyCont", b"CATCGRCont")
    ids = [one(declarations(data, key)) for key in keys]
    part, geom, names, _, graphics = ids
    require(ids == sorted(ids) and [le(data, i-28) for i in ids] == [2, 3, 4, 5, 6]
            and content(outer, data, graphics, storage_only=True) == display)
    g = content(outer, data, geom, storage_only=True)
    styled = main[41:48] == b"\xff\3\1\1\1\0\1"
    profile = SplitRing if styled else LinkedSolid
    require(g[0] == 1 and le(g, 1) == len(g)-5 and g[5:49] == (b"\x12\0\0\0" + b"2011Spring@3ds.com")*2
            and g[53] == (3 if styled else 1) and g[54:67] == bytes.fromhex("82f908bf1701a8067a4f000000")
            and len(g) == 71+le(g, 67)+325)
    layout = profile(g, allocation_records(g, 71), 191)
    radius = math.hypot(*((hi-lo)/2 for lo, hi in layout.bounds))
    center = tuple((hi+lo)/2 for lo, hi in layout.bounds)
    sphere = FRAME + struct.pack("<x5f", radius, 0., *center)
    tool = 205 if styled else 56
    for pos, key in zip((9, tool, tool+47, tool+99), (2, 9, 28, 191)):
        require(main[pos:pos+32] == sphere + struct.pack("<I", key))
        if key == 2 and styled:
            check_style(main[41:196])
            require(main[196:205] == bytes.fromhex("010000000062003004"))
        elif key in (2, 9):
            require(main[pos+32:pos+47] == bytes.fromhex("ff03010000ff010000000062003004"))
    size = tool+92
    require(main[size-13:size] == bytes.fromhex("ff03010000ff010000000095ff")
            and main[size+4:size+7] == b"\0\x30\4" and le(main, size)+size+4 == len(main)
            and main[-4:] == struct.pack("<f", 1.))
    brp = content(outer, data, names, storage_only=True)
    check_visibility(content(outer, data, part), [2, 9, 28], r21=True, linked=(brp, layout))
    return main[tool+131:-4], surf, layout, False


def thin_frames(main, x, y, height):
    """Only the tool has an appearance; the disabled sketch group has no children."""
    blank = b"\xff\3\1\0\0\xff"
    link = b"\0\x62\0\x30\4"
    require(len(main) == 855 and main[6:9] == b"\0\0\5")
    for pos, ident in ((9, 2), (103, 4), (299, 44), (351, 840)):
        require(main.startswith(FRAME+b"\0", pos) and le(main, pos+28) == ident
                and main[pos:pos+28] == main[9:37])
    # A one-sided extrusion: the center is half the height above the sketch.
    # Opposite projected sketch limits differ by a few binary64 steps.
    radius = math.hypot(x+.1, y+.1, height/2+.1)
    cx, cy = struct.unpack_from("<2f", main, 25)
    require(main[17:25] == struct.pack("<f4x", radius)
            and abs(cx) <= 2*math.ulp(x) and abs(cy) <= 3*math.ulp(y)
            and main[33:37] == struct.pack("<f", height/2))
    require(main[41:64] == blank + struct.pack("<I", 2) + link + FRAME[:-1] + bytes(2)
            and all(math.isfinite(a) for a in struct.unpack_from("<5f", main, 64))
            and main[84:103] == struct.pack("<I", 3) + blank + bytes(4) + link)
    style = main[135:290]
    require(style[:7] == b"\xff\3\1\1\1\0\1"
            and all(0 <= a <= 1 for a in struct.unpack_from("<15f", style, 7))
            and style[67:76] == b"\0\0\1\1\5\0\1\1\0"
            and style[76:152] == struct.pack("<3f", 1, 1, 1) + struct.pack("<f12x", 1)*4
            and style[152:] == b"\1\0\xff")
    require(main[290:299] == struct.pack("<I", 1) + link
            and main[331:351] == blank + struct.pack("<I", 1) + b"\0\x95\xff"
            + struct.pack("<I", len(main)-348) + link[-3:]
            and main[-4:] == struct.pack("<f", 1.))


def thin_scene(outer, display, main, surf, seen):
    # The only surface allocation is repeated in both trailing lists.
    require(seen == struct.pack("<8I", 1, 840, 0, 0, 1, 840, 1, 840)
            and len(surf) == 496)
    g = r21_geometry(outer, display, 840)
    require(len(g) == 7718)
    records = {key: (flag, kind, g[pos:pos+n])
               for key, flag, kind, pos, n in allocation_records(g, 71)}
    bodies = [key for key, (_, kind, _) in records.items() if kind == 91]
    require(len(records) == 295 and bodies == [2, 35, 68, 167, 200, 205, 216, 683, 718, 840]
            and all(records[key][0] == 19 for key in bodies))
    x, y, height = check_solid(records, surf)
    thin_frames(main, x, y, height)
    rep = main[383:-4]
    points, start = positions(rep, planar=True)
    # Labeled vertices follow native corner order, not the position table.
    corners = [struct.pack("<3f", a, b, c)
               for a, b in ((x, y), (-x, y), (-x, -y), (x, -y)) for c in (0., height)]
    require(len(points) == len(set(corners)) == 8
            and {struct.pack("<3f", *p) for p in points} == set(corners)
            and rep.endswith(b"".join(b"\x05\x08\x01" + p for p in corners) + DELIMITER + b"\0"))
    check_box_faces(rep, start)
    check_visibility(declared(outer, b"CATPrtCont"), [2, 4, 44], sibling=3, r21=True, thin=True)
    return rep, surf, PLANAR, False


def check_box_faces(rep, start):
    faces, _ = trim_faces(rep, start, 1, planar=True)
    require(len(faces) == 6 and all(len(cells) == 2 for cells, _ in faces)
            and [normal for _, normal in faces] ==
            [(0, 1, 0), (-1, 0, 0), (0, -1, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1)])


def representation(data):
    require(len(data) >= 16)
    descriptor = data[be(data, 8)+66:be(data, 8)+72]
    special = descriptor == struct.pack(">HI", 106, 1)
    thin = descriptor == struct.pack(">HI", 126, 1)
    outer = ring_directory(data, thin=thin) if special or thin else streams(data)
    require(data.count(MAGIC) == 2)
    display = one(s for name, s in outer if name.startswith("Cont_") and s.startswith(MAGIC))
    inner = streams(display)
    main = one(s for name, s in inner if name == "MainDataStream" and len(s) > 64)
    header = one(s for name, s in inner if name == "MainDataStream" and len(s) == 63)
    require(header[0] == 255 and le(header, 1) == len(header)-1)
    bounds = struct.unpack_from("<6f", header, 27)
    surf = one(s for name, s in inner if name == "SurfacicReps")
    return (*scene(data, outer, display, main, surf, thin, special), bounds)


def scene(source, outer, display, main, surf, thin, special):
    require(len(main) <= 2 * 1024 * 1024 and surf[0] == 255 and le(surf, 1) == len(surf)
            and surf[12:14] == b"\x53\0")
    # Each allocation must agree with the visible body roster.
    seen = declared(outer, b"CATSeeBodyCont")
    require(main.startswith(b"\xa3\xff") and le(main, 2) == len(main) - 2)
    if thin:
        return thin_scene(outer, display, main, surf, seen)
    count = le(seen, 0)
    require(count in (1, 2, 4, 8) and len(seen) == 20 + 4*count and seen[-16:] == bytes(16))
    slots = struct.unpack_from(f"<{count}I", seen, 4)
    require(0 not in slots and len(set(slots)) == count)
    box_pad = special and count == 1 and main[6:9] == b"\0\0\4" and le(main, 47) == 2
    if special and not box_pad:
        require(count == 1)
        if slots == (191,) and main[6:9] == b"\0\0\4":
            return linked_scene(outer, display, main, surf)
        if main[196:205] == b"\5\0\0\0\0\x62\0\0\4":
            return ring_scene(outer, display, main, surf, slots[0], profile=Sleeve)
        if main[196:205] == b"\3\0\0\0\0\x62\0\0\4":
            return ring_scene(outer, display, main, surf, slots[0], profile=ForwardSleeve)
        if main[41:48] == b"\xff\3\1\1\1\0\1":
            return ring_scene(outer, display, main, surf, slots[0], profile=SmallRootRing)
        return ring_scene(outer, display, main, surf, slots[0])
    if count == 1 and main[6:9] == b"\0\0\4" and main[41:51] == b"\xff\3\1\0\0\xff\3\0\0\0":
        require(ring_directory(source, compact=True) == outer)
        return ring_scene(outer, display, main, surf, slots[0], profile=CompactRing)
    if count == 1 and main[6:9] == b"\0\0\5" and main[41:48] == b"\xff\3\1\1\1\0\1":
        require(ring_directory(source, compact=True) == outer)
        return ring_scene(outer, display, main, surf, slots[0], profile=RootRing)

    def group(pos, prefix, children, frame=FRAME):
        require(main.startswith(prefix + frame, pos))
        h = pos + len(prefix)
        require(main[h+32:h+38] == b"\xff\x03\x01\0\0\xff"
                and le(main, h + 38) == children)
        return h + 42, le(main, h + 28)

    sibling = datums = None
    mixed = False
    # In the four-child variant the solid precedes three rotated datum
    # systems. The older five-child scene instead ends in a hidden group.
    layout = NO_DATUM
    if count == 2:
        layout = DRILLED if le(main, 47) == 2 else RING
    elif count == 4 and le(main, 47) == 4:
        layout = PLACED
    elif count == 8:
        layout = TOOL
    support = count == 1 and main[6:9] == b"\0\0\x05" and le(main, 47) == 2
    if box_pad:
        # A separate sketch group precedes the Pad, with no display children.
        layout = PLANAR
        pos, root = group(6, b"\0\0\4", 2)
        pos, sibling = group(pos, b"\0\x62\0\x30\4", 0, FRAME[:-1] + b"\0")
        require(main[pos-35:pos-14] == struct.pack("<xf16x", 1.))
        pos, body = group(pos, b"\0\x62\0\x30\4", 1)
    elif support:
        pos, root = group(6, b"\0\0\x05", 2)
        pos, body = group(pos, b"\0\x62\0\x30\x04", 1)
    elif count == 1 and main[6:9] == b"\0\0\x05":
        layout = PAD
        pos, root = group(6, b"\0\0\x05", 1)
        pos, body = group(pos, b"\0\x62\0\x30\x04", 1)
    elif count == 1 and main[41:47] == b"\xff\x03\x01\0\0\xff":
        layout = PLANAR
        pos, root = group(6, b"\0\0\x04", 2)
        pos, body = group(pos, b"\0\x62\0\x30\x04", 1)
    elif count == 1:
        # A root with a fixed appearance extension, one body, an empty
        # sibling group and the current Split. Do not infer extra shapes.
        require(main.startswith(b"\0\0\x04" + FRAME, 6)
                and main[41:48] == b"\xff\x03\x01\x01\x01\0\x01")
        root = le(main, 37)
        appearance = main[48:196]
        unit = struct.pack("<f", 1)
        require(all(math.isfinite(x) for x in struct.unpack_from("<15f", appearance))
                and appearance[69:145] == unit*3 + (unit + bytes(12))*4
                and appearance[-1] == 255 and le(main, 196) == 1)
        pos, body = group(200, b"\0\x62\0\x30\x04", 2)
        pos, sibling = group(pos, b"\0\x62\0\0\x04", 0, FRAME[:-1] + b"\0")
    elif layout == RING:
        pos, root = group(6, b"\0\0\x05", 3)
        pos, body = group(pos, b"\0\x62\0\x30\x04", 1)
    elif layout == TOOL:
        pos, root = group(6, b"\0\0\x05", 4)
        pos, body = group(pos, b"\0\x62\0\0\x04", 1)
    elif layout in (PLACED, DRILLED):
        pos, root = group(6, b"\0\0\x05", count)
        pos, body = group(pos, b"\0\x62\0\0\x04", 1)
    else:
        pos, root = group(6, b"\0\0\x05", 5)
        for slot in slots[:3]:
            pos, _ = group(pos, b"\0\x62\0\0\x04", 1)
            require(main.startswith(b"\0\x64\xff\x9a\xff\xff\xff\0\0\x04" + FRAME, pos)
                    and le(main, pos + 38) == slot)
            pos += 103
        pos, body = group(pos, b"\0\x62\0\0\x04", 1)
    pos, feature = group(pos, b"\0\x62\0\x30\x04", 1)
    require(main.startswith(b"\0\x95\xff", pos))
    end = pos + 3 + le(main, pos + 3)
    h = pos + 10
    require(main.startswith(b"\0\x30\x04" + FRAME, pos + 7)
            and le(main, h + 28) == slots[0 if layout else -1] and h + 32 < end)
    rep = main[h+32:end]
    socket = layout == PAD and rep[5] == 255
    if socket or support:
        # The visible allocation selects a shell, not the last CGM row.
        data = r21_geometry(outer, display, slots[0])
        if support:
            layout = Support(data, allocation_records(data, 71), slots[0])
            points, _ = positions(rep, support=True)
            axes = [(min(c), max(c)) for c in zip(*points)]
            box = [v for a, b in axes for v in (a-.1, b+.1)]
            require(struct.pack("<6f", *box) == struct.pack("<6f", *(x for pair in layout.bounds for x in pair)))
            radius = math.hypot(*((b-a)/2+.1 for a, b in axes))
            center = [(a+b)/2 for a, b in axes]
            end, sibling = group(end, b"\0\x62\0\0\x04", 0, FRAME[:-1] + b"\0")
            require(main[end-35:end-14] == struct.pack("<xf16x", 1.))
        else:
            layout = Socket(data, allocation_records(data, 71), slots[0])
            radius = math.hypot(*((b-a)/2 for a, b in layout.bounds))
            center = struct.unpack_from("<3f", main, h+16)
            require(all(abs(x-(a+b)/2) < 1e-5 for x, (a, b) in zip(center, layout.bounds)))
        bounds = FRAME + struct.pack("<x5f", radius, 0., *center)
        require(all(main.startswith(bounds, start) for start in (9, 56, pos-42, h))
                and main[end:] == struct.pack("<f", 1.))
    elif layout in (PLANAR, PAD):
        # All four frames repeat the same enclosing sphere, computed
        # from the saved box with a 0.1 mm margin on each side.
        if layout == PAD:
            axes = pad_bounds(r21_geometry(outer, display, slots[0]), slots[0], surf, rep)
        else:
            points, start = positions(rep, planar=True)
            axes = [(min(c), max(c)) for c in zip(*points)]
            if box_pad:
                require(len(points) == len(set(points)) == 8
                        and all(len(set(c)) == 2 for c in zip(*points)))
                check_box_faces(rep, start)
                box_bounds = struct.pack("<6f", *(v for a, b in axes for v in (a-.1, b+.1)))
                pad_roster(r21_geometry(outer, display, slots[0]), slots[0], surf, box_bounds, box=axes)
            else:
                end, sibling = group(end, b"\0\x62\0\0\x04", 0, FRAME[:-1] + b"\0")
                require(main[end-35:end-14] == struct.pack("<xf16x", 1.))
        radius = math.hypot(*((b-a)/2 + .1 for a, b in axes))
        center = [(b+a)/2 for a, b in axes]
        bounds = FRAME + struct.pack("<x5f", radius, 0., *center)
        require(all(main.startswith(bounds, start) for start in (9, 103 if box_pad else 56, pos-42, h)))
        require(main[end:] == struct.pack("<f", 1.))
    elif count == 1:
        require(main[end:] == unit and rep[5] < 255)
    elif layout == RING:
        # Either an empty tool or one empty child, then the datum triad.
        empty = FRAME[:-1] + b"\0"
        mixed = main.startswith(b"\0\x62\0\x20\x04", end)
        if mixed:
            pos, parent = group(end, b"\0\x62\0\x20\x04", 0, empty)
        else:
            pos, parent = group(end, b"\0\x62\0\0\x04", 1, empty)
            require(main.startswith(b"\0\x62\0\0\x04" + empty, pos)
                    and main[pos+33:pos+47] == bytes(4) + b"\xff\xff\0\0\0\xff" + bytes(4))
            pos += 47
        pos, axes = group(pos, b"\0\x62\0\0\x04", 1)
        require(rep[5] == 255 and main[-4:] == struct.pack("<f", 1.)
                and 0 not in (parent, axes) and len({root, body, feature, parent, axes}) == 5)
        axis_system(main[pos:-4], slots[1])
        datums = parent, axes
    elif layout == TOOL:
        # Two visible construction sets surround an empty one. Keep
        # all seven triads separate from the mechanical tool's result.
        require(rep[5] == 255 and main[h:h+28] == main[pos-42:pos-14])
        pos = end
        ids = []
        index = 1
        for size in (5, 0, 2):
            frame = FRAME if size else FRAME[:-1] + b"\0"
            pos, ident = group(pos, b"\0\x62\0\0\x04", size, frame)
            ids.append(ident)
            for _ in range(size):
                pos, axis = group(pos, b"\0\x62\0\0\x04", 1)
                require(main[pos-42:pos-14] == main[pos+10:pos+38])
                axis_system(main[pos:pos+376], slots[index], placed=True)
                ids.append(axis)
                index += 1
                pos += 376
        require(main[pos:] == struct.pack("<f", 1.))
        datums = tuple(ids)
        mixed = True
    elif layout in (PLACED, DRILLED):
        require(rep[5] == 255 and main[h:h+28] == main[pos-42:pos-14])
        pos = end
        ids = []
        if layout == DRILLED:
            # The stored intervals include a 0.1 mm margin on each side.
            solid_box, axis_box = allocation_boxes(part_geometry(outer, display), slots)
            points, _ = positions(rep, True)
            for samples, (low, high) in zip(zip(*points), solid_box):
                require(abs(min(samples)-low-.1) < 5e-5 and abs(high-max(samples)-.1) < 5e-5)
        for slot in slots[1:]:
            pos, ident = group(pos, b"\0\x62\0\0\x04", 1)
            require(main[pos-42:pos-14] == main[pos+10:pos+38])
            axis_system(main[pos:pos+376], slot, placed=layout == PLACED)
            if layout == DRILLED:
                # The million-unit positive extents describe a translated
                # identity triad, not the rotated systems of the other layout.
                require(main[pos+26:pos+38] == main[pos+56:pos+68])
                origin = struct.unpack_from("<3f", main, pos+26)
                require(all(abs(x-low-.1) < 5e-5 and abs(high-x-1e6-.1) < .032
                            for x, (low, high) in zip(origin, axis_box)))
            ids.append(ident)
            pos += 376
        require(main[pos:] == struct.pack("<f", 1.))
        datums = tuple(ids)
        mixed = True
    else:
        # The final node is an empty hidden group, never another shape.
        require(rep[5] == 255 and end + 51 == len(main)
                and main.startswith(b"\0\x62\0\0\x14\x04\xff\xff\xff\xff\xff", end)
                and main[end+37:] == b"\xff\x03\0\0\0\xff" + bytes(6) + b"\x80\x3f")
    check_visibility(declared(outer, b"CATPrtCont"), [root, body, feature],
                     sibling=sibling, datums=datums, mixed=mixed,
                     r21=socket or support or layout in (PLANAR, PAD), socket=socket, box=box_pad)
    return rep, surf, layout, mixed


def positions(rep, mixed=False, *, planar=False, pad=False, support=False):
    require(rep.startswith(b"\xff\xff\x02\0\x01"))
    if support:
        n = rep[5]
        require(n == 184 and rep[6:11] == struct.pack("<Ix", 176))
        controls = 11
    elif planar or pad:
        n = rep[5]
        require(4 <= n < 255 and rep[6:11] == struct.pack("<Ix", n if pad else 0))
        controls = 11
    elif rep[5] == 255:
        n = le(rep, 6)
        normals = le(rep, 11)
        require(rep[10] == 255 and rep[15:19] == bytes(4) and 4 <= n <= 65535
                and (0 < normals < n if mixed else normals == n))
        controls = 19
    else:
        n = rep[5]
        require(n >= 4 and le(rep, 6) == n and rep[10] == 0)
        controls = 11
    p = controls + (n + 3) // 4
    if planar or pad:
        require(0 < rep[p] < 255)
        stop = p + 1 + 4 * rep[p]
        p += 1
    else:
        require(rep[p] == 255)
        stop = p + 5 + 4 * le(rep, p + 1)
        p += 5
    require(stop < len(rep))
    points = []
    previous = (0., 0., 0.)
    for i in range(n):
        control = (rep[controls+i//4] >> (2 * (i % 4))) & 3
        keep = (0, 3, 2, 1)[control]
        point = previous[:keep] + struct.unpack_from(f"<{3-keep}f", rep, p)
        require(all(abs(x) <= 1e6 for x in point))
        p += 4 * (3 - keep)
        points.append(point)
        previous = point
    require(p == stop)
    return points, stop


def packed_normals(rep, start, *, short=False, tags=None, support=False):
    """The second count covers the prefix of handles used on curved faces."""
    count = le(rep, 6 if short or support else 11)
    words = rep[start] if short else le(rep, start+1)
    require((rep[start] < 255 if short else rep[start] == 255) and 0 < words <= 2*count and words % 2 == 0)
    pos = start + (1 if short else 5)
    flags = pos + 2*words
    end = flags + (count+1)//2
    require(rep.startswith(b"\0\x04\x02\x0a", end+4)
            and (count % 2 == 0 or rep[end-1] < 16))
    detail, = struct.unpack_from("<f", rep, end)
    require(0 < detail <= 1)
    result = []
    for i in range(count):
        # Low nibble first. 0..5 omit the signed dominant component;
        # 6..11 encode a signed coordinate axis without any words.
        tag = (rep[flags+i//2] >> (4*(i % 2))) & 15
        require(tag < 12)
        if tags is not None:
            tags.append(tag)
        if tag < 6:
            require(pos+4 <= flags)
            a, b = struct.unpack_from("<hh", rep, pos)
            pos += 4
            x, y = a/32767, b/32767
        else:
            x = y = 0.
        z = math.sqrt(1-x*x-y*y)
        require(z + 1e-4 >= max(abs(x), abs(y)))
        vector = [x, y]
        vector.insert(tag % 6 // 2, -z if tag & 1 else z)
        result.append(tuple(vector))
    require(pos == flags)
    return result


def packet(rep, pos, wide, width=2):
    require(rep[pos] == 1 and 0x41 <= rep[pos+1] <= 0x4f)
    flags = rep[pos+1]
    pos += 2

    def count():
        nonlocal pos
        small = rep[pos]
        pos += 1
        if small != 255:
            return small
        pos += 4
        return le(rep, pos - 4)

    single, strips, fans = (count() if flags & bit else 0 for bit in (1, 2, 4))
    require(rep[pos] == 255)
    handles = le(rep, pos + 1)
    require(3 <= handles <= 100_000 and 3 * (single + strips + fans) <= handles)
    pos += 5
    normal = None
    if flags & 8:
        normal = struct.unpack_from("<3f", rep, pos)
        require(abs(sum(x*x for x in normal) - 1) < 1e-6)
        pos += 12
    n = strips + fans
    if flags == 0x42 and strips == 2 and sum(rep[pos:pos+2]) == handles:
        lengths = rep[pos:pos+2]
        pos += 2
    elif wide:
        lengths = struct.unpack_from(f">{n}H", rep, pos)
        pos += 2*n
    else:
        lengths = [count() for _ in range(n)]
    require(all(k >= 3 for k in lengths) and 3*single + sum(lengths) == handles)
    ids = struct.unpack_from(f">{handles}" + ("B" if width == 1 else "H"), rep, pos)
    triangles = [ids[i:i+3] for i in range(0, 3*single, 3)]
    p = 3*single
    for i, size in enumerate(lengths):
        for j in range(p, p+size-2):
            if i < strips:
                odd = (j-p) % 2
                triangles.append((ids[j+odd], ids[j+1-odd], ids[j+2]))
            else:
                triangles.append((ids[p], ids[j+1], ids[j+2]))
        p += size
    return pos + width*handles, triangles, normal


def trim_faces(rep, start, width, *, planar=False):
    if planar:
        detail, = struct.unpack_from("<f", rep, start)
        marker = start + 4
        require(0 < detail <= 1 and rep.startswith(b"\0\x03\x02\x0a", marker))
    else:
        marker = one(m.start() for m in re.finditer(rb"\0\x04\x02\x0a", rep) if m.start() >= start)
    n = rep[marker+4]
    require(4 <= n < 255)
    rows = [m.start() for m in FBB.finditer(rep)]
    require(len(rows) == n and rows[-1] == rows[0] + 8*(n-1))
    candidates = []
    for wide in ([False] if width == 1 else [False, True]):
        pos = marker + 5
        faces = []
        total = 0
        try:
            for _ in rows:
                pos, triangles, normal = packet(rep, pos, wide, width)
                total += len(triangles)
                require(total <= 100_000 and pos <= rows[0])
                faces.append((triangles, normal))
            if pos == rows[0] and faces not in candidates:
                candidates.append(faces)
        except (ValueError, IndexError, struct.error):
            continue
    return one(candidates), rows[-1] + 8


def coordinate_roundoff(center, layout=RING):
    # One binary32 spacing covers independent rounding of a point and
    # its center. Never use a large world offset to excuse a poor fit.
    magnitude = max(map(abs, center))
    limit = 2**-15 if layout in (PLACED, DRILLED, TOOL) else 2e-6
    return min(limit, math.ldexp(1., math.frexp(magnitude)[1] - 24)) if magnitude else 0.


def carrier_axis(x, y, value, layout):
    remaining = 1 - (x*x + y*y)
    if layout in (DRILLED, TOOL):
        # Standard binary32 axis rule (§5): an in-plane unit direction
        # can lose a few low bits when X and Y are stored independently.
        require(remaining >= -4*2**-23)
        z = 0. if remaining <= 4*2**-23 else math.copysign(math.sqrt(remaining), value)
        return unit((x, y, z))
    return x, y, math.copysign(math.sqrt(max(0, 1-x*x-y*y)), value)


def check_face(surf, pos, cells, frame, points, compact, layout=NO_DATUM):
    """Match the saved display against the parallel analytic face roster."""
    length, zero, marker, kind = struct.unpack_from("4B", surf, pos+4)
    if isinstance(layout, LinkedSolid):
        carrier = layout.carriers[le(surf, pos)]
        require(kind == layout.records[carrier][1]+11 and (kind == 0x32) == (frame is not None))
    elif layout in (PLACED, DRILLED, PAD) or isinstance(layout, Shell):
        require((kind in (0x32, 0x33) or ((layout == DRILLED or isinstance(layout, ChamferRing)) and kind == 0x34))
                and (kind == 0x32) == (frame is not None))
    if layout == TOOL:
        require((kind == 0x32) == (frame is not None))
    if layout == PLANAR:
        require(kind == 0x32 and length == 2 and frame is not None)
    if compact and length == zero == 0:
        kind = None  # freeform: bounds only, never infer an analytic surface
    elif (layout == TOOL or isinstance(layout, LinkedSolid)) and kind == 0x35:
        require((length, zero, marker) == (18, 0, 0x33))
    else:
        require(zero == 0 and marker == 0x33 and length == {0x32: 2, 0x33: 26, 0x34: 26, 0x38: 30}.get(kind))
        if kind == 0x38:
            require(layout and not compact and frame is None)
    bounds = pos + 6 + length
    box = struct.unpack_from("<10f", surf, bounds)
    require(surf[bounds+40] in (1, 255) and all(math.isfinite(x) for x in box)
            and min(box[3:6]) >= 0 and box[9] > 0)
    tolerance = 2e-6 * math.hypot(*box[3:6])
    require(tolerance > 0)
    samples = {points[i] for triangle in cells for i in triangle}
    for xyz, center, half in zip(zip(*samples), box[:3], box[3:6]):
        limit = max(tolerance, coordinate_roundoff((center,), layout)) if layout in (PLACED, TOOL) else tolerance
        require(abs(min(xyz) - (center-half)) <= limit
                and abs(max(xyz) - (center+half)) <= limit)
    require(all(math.dist(p, box[6:9]) <= box[9] + tolerance
                or (layout == TOOL and rounded_distance(p, box[6:9], box[9])) for p in samples))
    if kind == 0x32:
        require(frame is not None)
        if layout == PLACED:
            tolerance = max(tolerance, coordinate_roundoff(box[6:9], layout))
        require(all(abs(dot(subtract(p, box[6:9]), frame)) <= tolerance for p in samples))
    elif kind == 0x35:
        sphere = Sphere(surf, pos)
        require(all(abs(math.dist(p, sphere.origin)-sphere.radius) <= tolerance for p in samples))
    elif kind is not None:
        origin_x, origin_y, origin_z, x, y, value = struct.unpack_from(">6f", surf, pos+8)
        require(x*x + y*y <= 1.0001 and math.isfinite(value) and value != 0)
        if layout in (RING, PLACED) and kind == 0x33:
            tolerance = max(tolerance, coordinate_roundoff((origin_x, origin_y, origin_z), layout))
        axis = carrier_axis(x, y, value, layout)
        if kind == 0x38:
            # Only ring tori have an unambiguous radial direction everywhere.
            minor, = struct.unpack_from(">f", surf, pos+32)
            require(0 < minor < abs(value) and abs(value)-minor > tolerance)
            axis = unit(axis)
        for p in samples:
            r = subtract(p, (origin_x, origin_y, origin_z))
            radius = math.hypot(*cross_product(r, axis))
            if kind == 0x33:
                error = radius - abs(value)
            elif kind == 0x38:
                error = math.hypot(radius-abs(value), dot(r, axis)) - minor
            else:
                require(abs(value) < math.pi/2)
                error = radius*math.cos(value) - dot(r, axis)*math.sin(abs(value))
            require(abs(error) <= tolerance)
    return bounds + 41


def rounded_distance(point, center, radius):
    """Can independently rounded binary32 samples, center and radius agree?"""
    def interval(x):
        fraction, exponent = math.frexp(abs(x))
        half = math.ldexp(1., max(-150, exponent-25)) if x else 2**-150
        # At a power of two the spacing toward zero is half as large.
        inward = half/2 if fraction == .5 and exponent > -125 else half
        return (x-inward, x+half) if x >= 0 else (x-half, x+inward)

    if not abs(math.dist(point, center)-radius) <= 2**-15:
        return False
    near, far = [], []
    for x, y in zip(point, center):
        a, b = interval(x)
        c, d = interval(y)
        near.append(max(0., a-d, c-b))
        far.append(max(b-c, d-a))
    low, high = interval(radius)
    return math.hypot(*near) <= high and math.hypot(*far) >= low


def edge_support(surf, pos, line, boundaries, circles, layout):
    """Each native edge lists the two faces sharing its display segments."""
    require(surf[pos] == 0x60 and le(surf, pos + 1) != 0)
    kind = struct.unpack_from("<H", surf, pos+5)[0]
    if layout in (PLACED, PAD):
        require((kind == 2 and len(line) == 2) or (kind == 18 and len(line) >= 3))
    if layout == TOOL:
        require((kind == 2) == (len(line) == 2))
    if layout == PLANAR:
        require(kind == 2 and len(line) == 2)
    pos += 7
    if kind:
        require(kind in (2, 18) and surf[pos:pos+2] == (b"\x33\x36" if kind == 2 else b"\x33\x37"))
        pos += 2
        if kind == 18:
            circle = struct.unpack_from(">4f", surf, pos)
            tolerance = max(1e-6, circle[3]*1e-6)
            if layout:
                tolerance = max(tolerance, coordinate_roundoff(circle[:3], layout))
            require(math.isfinite(circle[3]) and circle[3] > 0)
            if layout == TOOL or isinstance(layout, LinkedSolid):
                require(all(rounded_distance(p, circle[:3], circle[3]) for p in line))
            else:
                require(all(abs(math.dist(p, circle[:3]) - circle[3]) <= tolerance for p in line))
            for a, b in zip(line, line[1:]):
                circles[tuple(sorted((a, b)))] = circle[:3], circle[3]
            pos += 16
    left, right = surf[pos], surf[pos+1]
    require(left != right)
    if layout == PAD:
        # The four cap arcs are the only sampled trims. Their ends
        # are antipodal; each straight side joins the two half-walls.
        pair = tuple(sorted((left, right)))
        if kind == 18:
            require(pair[0] in (0, 2) and pair[1] in (4, 5)
                    and abs(math.dist(line[0], line[-1])-2*circle[3]) <= tolerance
                    and all(p[2] == circle[2] for p in line))
        else:
            require(pair in ((1, 4), (1, 5), (3, 4), (3, 5), (0, 1), (0, 3), (1, 2), (2, 3)))
    for a, b in zip(line, line[1:]):
        require({boundaries.pop((a, b)), boundaries.pop((b, a))} == {left, right})
    return pos + 2


def check_edges(rep, pos, points, boundaries, surf, support, width, layout, face_tags=None):
    """Match both directed uses of every polyline and its original endpoints."""
    endpoints = set()
    circles = {}
    tags = set()
    native_edges, vertices = {}, {}
    for kind in ((1,) if layout == PLANAR else (1, 2)):
        require(rep.startswith(bytes([1, kind]), pos))
        n = rep[pos+2]
        pos += 3
        if layout in (PLACED, TOOL) and kind == 1:
            require(n == 255)
            n = le(rep, pos)
            require(255 <= n <= 1024)
            pos += 4
        else:
            require(0 < n < 255)
        if layout == PAD:
            require(n == (8 if kind == 1 else 4))
        if isinstance(layout, Socket):
            require(n == (50 if kind == 1 else 16))
        if isinstance(layout, Support):
            require(n == (28 if kind == 1 else 8))
        for _ in range(n):
            require(rep[pos] == 2)
            size = rep[pos+1]
            require(size >= 2)
            ids = struct.unpack_from(f">{size}" + ("B" if width == 1 else "H"), rep, pos+2)
            pos += 2 + size*width
            line = [points[i] for i in ids]
            endpoints.update([line[0], line[-1]])
            tag = le(surf, support+1)
            require(tag not in tags)
            tags.add(tag)
            start = support
            if isinstance(layout, LinkedSolid):
                layout.polyline(tag, line, boundaries[line[0], line[1]], surf, start, kind)
            support = edge_support(surf, support, line, boundaries, circles, layout)
            if isinstance(layout, Shell):
                native_edges[tag] = (surf[support-2], surf[support-1], line[0], line[-1],
                                     surf[start+5], kind)
        require(rep.startswith(DELIMITER, pos))
        pos += len(DELIMITER)
    require(not boundaries and rep.startswith(b"\x01\x06", pos))
    count = rep[pos+2]
    pos += 3
    if layout == TOOL:
        require(count == 255)
        count = le(rep, pos)
        require(255 <= count <= 1024)
        pos += 4
    else:
        require(count < 255)
    require(count == len(endpoints))
    if layout == PLANAR:
        require(count == len(points))
    if layout == PAD:
        require(count == 8 and len(set(circles.values())) == 4)
    previous = 0
    for _ in range(len(endpoints)):
        require(surf[support] == 0x54 and surf[support+5:support+7] == bytes(2)
                and le(surf, support+1) > previous)
        previous = le(surf, support+1)
        support += 7
        require(rep.startswith(b"\x05\x08\x01", pos))
        point = struct.unpack_from("<3f", rep, pos+3)
        endpoints.remove(point)
        if isinstance(layout, Shell):
            vertices[previous] = point
        pos += 15
    require(rep[pos:] == DELIMITER + b"\0" and support == len(surf))
    if isinstance(layout, Shell):
        layout.check_edges(face_tags, native_edges, vertices)
    return circles


# Avoid generator allocation in the triangle loops. Only the torus
# profile uses 2D unit vectors and dot products.
def subtract(a, b):
    return a[0]-b[0], a[1]-b[1], a[2]-b[2]


def dot(a, b):
    if len(a) == 2:
        return sum((a[0]*b[0], a[1]*b[1]))
    return sum((a[0]*b[0], a[1]*b[1], a[2]*b[2]))


def cross_product(u, v):
    return u[1]*v[2]-u[2]*v[1], u[2]*v[0]-u[0]*v[2], u[0]*v[1]-u[1]*v[0]


def unit(v):
    size = math.hypot(*v)
    if not size:
        return None
    if len(v) == 2:
        return v[0]/size, v[1]/size
    return v[0]/size, v[1]/size, v[2]/size


class Sphere:
    angle = 0

    def __init__(self, surf, pos):
        self.origin = struct.unpack_from(">3f", surf, pos+8)
        self.radius, = struct.unpack_from(">f", surf, pos+20)
        require(0 < self.radius <= 1e6)
        self.sign = 1 if surf[pos+64] == 1 else -1

    def normal(self, point):
        return unit(tuple(self.sign*x for x in subtract(point, self.origin)))


class Revolution:
    """A verified cylinder, cone or ring torus in the saved coordinate frame."""

    def __init__(self, surf, pos, layout=NO_DATUM):
        self.origin = struct.unpack_from(">3f", surf, pos+8)
        x, y, value = struct.unpack_from(">3f", surf, pos+20)
        self.axis = unit(carrier_axis(x, y, value, layout))
        self.torus = surf[pos+7] == 0x38
        self.minor = struct.unpack_from(">f", surf, pos+32)[0] if self.torus else None
        self.radius = abs(value) if surf[pos+7] != 0x34 else None
        self.angle = 0 if self.radius else abs(value)
        self.sign = 1 if surf[pos+(76 if self.torus else 72)] == 1 else -1
        self.normals = {} if layout in (PLACED, DRILLED) else None

    def radial(self, p):
        return unit(cross_product(self.axis, cross_product(subtract(p, self.origin), self.axis)))

    def normal(self, p):
        # A corner is checked for several candidate splits, then again
        # for packed output. Never share normals across a sharp trim.
        if self.normals is None:
            return self.surface_normal(p)
        if p not in self.normals:
            self.normals[p] = self.surface_normal(p)
        return self.normals[p]

    def surface_normal(self, p):
        radial = self.radial(p)
        if not radial:  # cone apex: no unique normal
            return None
        if self.torus:
            center = tuple(o + self.radius*r for o, r in zip(self.origin, radial))
            return unit(tuple(self.sign*x for x in subtract(p, center)))
        return tuple(self.sign * (r*math.cos(self.angle) - z*math.sin(self.angle))
                     for r, z in zip(radial, self.axis))

    def midpoint(self, a, b):
        if self.torus:
            return None
        u, v = self.radial(a), self.radial(b)
        if not u or not v or not 0.5 <= dot(u, v) < math.cos(math.radians(2)):
            return None
        mid = tuple((x+y)/2 for x, y in zip(a, b))
        height = dot(subtract(mid, self.origin), self.axis)
        radius = self.radius or height*math.tan(self.angle)
        direction = self.radial(mid)
        if not direction or radius <= 0:
            return None
        return tuple(o + z*height + r*radius
                     for o, z, r in zip(self.origin, self.axis, direction))

    def ring_midpoint(self, a, b):
        """Bisect both angles, not the chord through the inside of the tube."""
        direction = bisect(self.radial(a), self.radial(b))
        height = dot(subtract(a, self.origin), self.axis)
        if self.torus:
            def profile(p):
                v = subtract(p, self.origin)
                return unit((math.hypot(*cross_product(v, self.axis))-self.radius, dot(v, self.axis)))

            cosine, sine = bisect(profile(a), profile(b))
            radius = self.radius + self.minor*cosine
            height = self.minor*sine
        else:
            radius = self.radius
            height = (height + dot(subtract(b, self.origin), self.axis))/2
        return tuple(o + r*radius + z*height for o, r, z in zip(self.origin, direction, self.axis))


def bisect(u, v):
    require(u and v and dot(u, v) > 0.25)
    return unit(tuple(x+y for x, y in zip(u, v)))


def area_vector(a, b, c):
    return cross_product(subtract(b, a), subtract(c, a))


def safe_split(a, b, c, p, surface):
    # A growing rim can overtake a thin triangle or cross a hole.
    reference = unit(area_vector(a, b, c))
    for x, y in ((a, p), (p, b)):
        n = unit(area_vector(x, y, c))
        if not n or dot(reference, n) <= 0:
            return False
        if surface:
            if any(dot(surface.normal(q) or n, n) < 0.25 for q in (x, y, c)):
                return False
        elif dot(reference, n) < 0.99999:
            return False
    return True


def cap_diagonal(pairs, a, b, c, p, face):
    """Find a same-face diagonal swap that lets a narrow cap follow its rim."""
    reference = unit(area_vector(a, b, c))
    for x, y, z in ((b, c, a), (c, a, b)):
        d, other = pairs[y, x]
        if other != face or (d, z) in pairs:
            continue
        # Replace xy by zd only inside a convex planar quadrilateral.
        u, v = unit(area_vector(d, z, x)), unit(area_vector(z, d, y))
        if (u and v and dot(reference, u) > .99999 and dot(reference, v) > .99999
                and safe_split(a, b, d, p, None)):
            return x, y, z, d
    return None


def check_bore_rim(a, b, p, left, right, circle, tolerance, surfaces, planes):
    center, radius = circle
    # One cylinder meets either a plane or a verified drill-tip cone.
    wall = one(s for s in (surfaces[left], surfaces[right]) if s and not s.angle)
    require(not wall.torus and wall.radius == radius)
    for face in (left, right):
        side = surfaces[face]
        if side:
            require(math.hypot(*cross_product(subtract(center, side.origin), side.axis)) <= tolerance
                    and all(abs(dot(subtract(q, center), side.axis)) <= tolerance for q in (a, b)))
        else:
            require(math.hypot(*cross_product(planes[face], wall.axis)) < 1e-6
                    and abs(dot(subtract(p, a), planes[face])) <= tolerance)


def refine(triangles, surfaces, circles, *, caps=None, planes=None):
    """Split both sides together. Never change a straight or unknown trim."""
    if not any(surfaces):
        return triangles
    pairs = {}

    def add(a, b, c, face):
        pairs[a, b] = c, face
        pairs[b, c] = a, face
        pairs[c, a] = b, face

    for a, b, c, face in triangles:
        if caps is None or face in caps:
            add(a, b, c, face)

    def shorten_caps():
        # Shorten interior diagonals on planar caps so thin annular
        # shoulders can follow both rims without folding across a trim.
        flipped = False
        for a, b in list(pairs):
            if a > b or (a, b) not in pairs:
                continue
            c, left = pairs[a, b]
            if (b, a) not in pairs:
                continue
            d, right = pairs[b, a]
            if left != right or surfaces[left] or (c, d) in pairs:
                continue
            if math.dist(c, d) >= math.dist(a, b)*0.99999:
                continue
            n = area_vector(a, b, c)
            if dot(n, area_vector(c, d, b)) <= 0 or dot(n, area_vector(d, c, a)) <= 0:
                continue
            del pairs[a, b], pairs[b, a]
            add(c, d, b, left)
            add(d, c, a, left)
            flipped = True
        return flipped

    # On the datum layouts only touch a planar diagonal if it actually
    # blocks a rim split. Do not retriangulate unrelated planar faces.
    points = {p for a, b, c, _ in triangles for p in (a, b, c)} if planes is not None else None
    for level in range(7):
        flipped = planes is None and shorten_caps()
        if caps is not None:
            if not flipped:
                break
            continue
        before = len(pairs)
        for a, b in list(pairs):
            if a > b or (a, b) not in pairs or (planes is None and len(pairs) + 6 > 300_000):
                continue
            c, left = pairs[a, b]
            d, right = pairs[b, a]
            surface = surfaces[left] or surfaces[right]
            if not surface:
                continue
            circle = circles.get((a, b))
            if not circle and (left != right or level >= 4):
                continue
            p = surface.midpoint(a, b)
            if p is None:
                continue
            if circle:
                center, radius = circle
                tolerance = max(1e-6, radius*1e-6)
                if planes is not None:
                    tolerance = max(tolerance, coordinate_roundoff(center, PLACED))
                    check_bore_rim(a, b, p, left, right, circle, tolerance, surfaces, planes)
                if abs(math.dist(p, center) - radius) > tolerance:
                    continue
                if abs(dot(subtract(p, center), surface.axis)) > tolerance:
                    continue
                if surfaces[left] and surfaces[right]:
                    other = surfaces[right].midpoint(a, b)
                    if not other or math.dist(other, p) > tolerance:
                        continue
            swap = None
            if not safe_split(a, b, c, p, surfaces[left]):
                if planes is None or surfaces[left]:
                    continue
                swap = cap_diagonal(pairs, a, b, c, p, left)
                if not swap:
                    continue
                c = swap[3]
            if not safe_split(b, a, d, p, surfaces[right]):
                if planes is None or surfaces[right]:
                    continue
                swap = cap_diagonal(pairs, b, a, d, p, right)
                if not swap:
                    continue
                d = swap[3]
            if any((p, q) in pairs for q in (a, b, c, d)):
                continue
            if points is not None:
                require(len(pairs) + 6 <= 300_000 and p not in points)
                points.add(p)
            if swap:
                x, y, z, tip = swap
                face = pairs[x, y][1]
                del pairs[x, y], pairs[y, x]
                add(tip, z, x, face)
                add(z, tip, y, face)
            del pairs[a, b], pairs[b, a]
            add(a, p, c, left)
            add(p, b, c, left)
            add(b, p, d, right)
            add(p, a, d, right)
            if circle:
                circles[tuple(sorted((a, p)))] = circles[tuple(sorted((p, b)))] = circle
        if before == len(pairs) and not flipped:
            break
    return [(a, b, c, face) for (a, b), (c, face) in pairs.items() if a < b and a < c]


def split_cell(a, b, c, mids):
    """Split all marked edges in one pass so narrow fillets cannot fold mid-step."""
    u, v, w = mids.get((a, b)), mids.get((b, c)), mids.get((c, a))
    if not (u or v or w):
        return [(a, b, c)]
    while not u or (not v and w):
        a, b, c = b, c, a
        u, v, w = v, w, u
    if not v:
        return [(a, u, c), (u, b, c)]
    if not w:
        if math.dist(u, c) < math.dist(v, a):
            return [(u, b, v), (a, u, c), (u, v, c)]
        return [(u, b, v), (a, u, v), (a, v, c)]
    return [(a, u, w), (b, v, u), (c, w, v), (u, v, w)]


def check_packing(triangles, center, scale):
    """Keep distinct points, edge pairing and winding at display precision."""
    packed = {}
    edges = set()
    for a, b, c, _ in triangles:
        for p in (a, b, c):
            if p not in packed:
                data = struct.pack("<3f", *(x/scale for x in subtract(p, center)))
                packed[p] = struct.unpack("<3f", data)
        normal = unit(area_vector(packed[a], packed[b], packed[c]))
        require(normal and dot(normal, unit(area_vector(a, b, c))) > .9999)
        edges.update(((a, b), (b, c), (c, a)))
    require(len(packed) == len(set(packed.values())) and len(edges) == 3*len(triangles)
            and all((b, a) in edges for a, b in edges))


def ring_display(triangles, surfaces, circles):
    """Only refine coaxial rings. Leave engraving and other off-axis features alone."""
    if len(triangles) * 4**3 > 100_000:
        return triangles
    # Subdivision must not hide a failed check on the original display.
    for a, b, c, i in triangles:
        if surfaces[i]:
            n = area_vector(a, b, c)
            require(all(dot(n, surfaces[i].normal(q)) > 0 for q in (a, b, c)))
    axis = next(s for s in surfaces if s and s.torus)
    active = {i for i, s in enumerate(surfaces) if s and s.radius
              and abs(dot(s.axis, axis.axis)) > 1-1e-12
              and math.hypot(*cross_product(subtract(s.origin, axis.origin), axis.axis)) < 1e-6}
    points = {p for a, b, c, _ in triangles for p in (a, b, c)}
    normals = {}
    for level in range(3):
        sides = {(p, q): i for a, b, c, i in triangles for p, q in ((a, b), (b, c), (c, a))}
        mids, next_circles, caps = {}, {}, set()
        for (a, b), left in sides.items():
            if a > b:
                continue
            right = sides[b, a]
            if left not in active and right not in active:
                continue
            if left == right:
                p = surfaces[left].ring_midpoint(a, b)
            else:
                circle = circles.get((a, b))
                if not circle:
                    continue
                center, radius = circle
                direction = bisect(unit(subtract(a, center)), unit(subtract(b, center)))
                p = tuple(x + y*radius for x, y in zip(center, direction))
                for i in (left, right):
                    if surfaces[i]:
                        require(i in active and math.dist(surfaces[i].ring_midpoint(a, b), p) < 3e-6)
                    else:
                        caps.add(i)
                for q in (a, b):
                    next_circles[tuple(sorted((p, q)))] = circle
            require(p not in points)
            points.add(p)
            mids[a, b] = mids[b, a] = p
        if level == 0:
            triangles = refine(triangles, surfaces, circles, caps=caps) + [
                t for t in triangles if t[3] not in caps]
        result = []
        for a, b, c, i in triangles:
            for x, y, z in split_cell(a, b, c, mids):
                n = unit(area_vector(x, y, z))
                require(n)
                if i in active:
                    for q in (x, y, z):
                        if (i, q) not in normals:
                            normals[i, q] = surfaces[i].normal(q)
                        require(normals[i, q] and dot(n, normals[i, q]) > .5)
                elif i in caps:
                    plane = unit(area_vector(a, b, c))
                    require(plane and dot(n, plane) > .99999 and all(
                        abs(dot(subtract(q, a), plane)) < 3e-6 for q in (x, y, z)))
                result.append((x, y, z, i))
        triangles, circles = result, next_circles
    return triangles


def bore_display(triangles, surfaces, planes, circles, center, scale):
    """Refine verified bores without letting subdivision mask a bad input."""
    def check(cells):
        check_packing(cells, center, scale)
        for a, b, c, i in cells:
            flat = unit(area_vector(a, b, c))
            if surfaces[i]:
                require(all(dot(surfaces[i].normal(q) or flat, flat) > .99 for q in (a, b, c)))
            else:
                require(dot(planes[i], flat) > .99999)

    check(triangles)
    if not circles or len(triangles) > 16_384 or any(s and s.torus for s in surfaces):
        return triangles
    try:
        refined = refine(triangles, surfaces, circles.copy(), planes=planes)
        check(refined)
        return refined
    except (ValueError, KeyError):
        return triangles


def check_drills(surfaces, faces, points, normals, edges, triangles, circles, *, truncated=False):
    """Two half-cone fans close each cylindrical bore at a singular tip."""
    halves = {}
    for face, cone in enumerate(surfaces):
        if not cone or not cone.angle:
            continue
        cells, _ = faces[face]
        if truncated and all(points[i] != cone.origin for cell in cells for i in cell):
            continue  # Frustum: every handle already has a verified regular normal.
        apex, start, _ = cells[0]
        stop = cells[-1][2]
        require(2 <= len(cells) <= 512 and cone.sign == -1 and points[apex] == cone.origin
                and all(a == apex for a, _, _ in cells)
                and all(a[2] == b[1] for a, b in zip(cells, cells[1:])))
        # The stored tip normal repeats the final generator's normal.
        # It is not a single surface normal for the whole fan.
        require(normals[apex] == normals[stop])
        rims, neighbors = set(), set()
        for _, u, v in cells:
            a, b = points[u], points[v]
            rims.add(circles[tuple(sorted((a, b)))])
            neighbors.add(triangles[edges[b, a]][3])
        require(len(rims) == len(neighbors) == 1)
        center, radius = rims.pop()
        wall = surfaces[neighbors.pop()]
        require(wall and not isinstance(wall, Sphere) and not wall.torus
                and wall.radius == radius and wall.sign == -1 and dot(wall.axis, cone.axis) < -.999999
                and math.hypot(*cross_product(subtract(center, wall.origin), wall.axis)) < 1e-5
                and math.hypot(*cross_product(subtract(center, cone.origin), cone.axis)) < 1e-5
                and math.dist(points[start], points[stop]) > 1.99999*radius)
        halves.setdefault(cone.origin, []).append((apex, start, stop, cone.axis, cone.angle, center, radius))
    require(halves)
    for pair in halves.values():
        require(len(pair) == 2)
        left, right = pair
        require(left[0] != right[0] and left[1:3] == (right[2], right[1]) and left[3:] == right[3:])


def check_display_box(bounds, axes, layout):
    # Tool scenes can round an extremum one binary32 step outwards.
    # Never allow that margin to clip even one saved vertex.
    for (low, high), a, b in zip(axes, bounds[:3], bounds[3:], strict=True):
        require(a <= low and high <= b)
        for saved, actual in ((a, low), (b, high)):
            if saved != actual:
                require(layout == TOOL and math.isfinite(saved))
                x, y = struct.unpack("<2I", struct.pack("<2f", saved, actual))
                require(abs(x-y) == 1)


def mesh(rep, surf, layout=NO_DATUM, mixed=False, bounds=None):
    socket = isinstance(layout, Socket)
    stepped = isinstance(layout, Support)
    chamfer = isinstance(layout, ChamferRing)
    small_root = isinstance(layout, SmallRootRing)
    sleeve = isinstance(layout, Sleeve)
    linked = isinstance(layout, LinkedSolid)
    shell = socket or stepped or chamfer or sleeve or linked
    require((shell or layout in (NO_DATUM, RING, DRILLED, PLACED, TOOL, PLANAR, PAD)) and (not mixed or layout)
            and (layout not in (DRILLED, PLACED, TOOL) or mixed))
    planar = layout == PLANAR
    pad = layout == PAD
    require(not ((planar or pad or shell) and mixed))
    points, start = positions(rep, mixed or linked, planar=planar, pad=pad or sleeve or isinstance(layout, CompactRing),
                              support=stepped)
    tags = [] if shell else None
    normals = packed_normals(rep, start, short=pad or sleeve, tags=tags, support=stepped or chamfer) if layout and not planar else []
    curved = set()
    # A short index does not imply a freeform face. Pads have analytic
    # cylinders, one-byte handles and a separate packed normal table.
    compact = rep[5] != 255 and not (pad or stepped or chamfer or sleeve)
    width = 1 if rep[5] != 255 else 2
    if compact and not planar:
        require(rep[start] == 255 and le(rep, start+1) == 2*len(points))
    faces, pos = trim_faces(rep, start, width, planar=planar)
    face_tags = []
    if shell:
        require(not compact and len(faces) == layout.faces and len(points) <= 4096)
        for axis, (a, b) in zip(zip(*points), layout.bounds):
            require(a <= min(axis) < max(axis) <= b)
    if sleeve:
        outer, bore = layout.counts
        require(width == 1 and len(set(points)) == len(points) == 2*(outer+bore)
                and [len(cells) for cells, _ in faces] == [outer+bore]*2 + [outer]*2 + [bore]*2)
    if isinstance(layout, SplitRing):
        require(width == 2 and len(points) == len(set(points)) == 330 and len(normals) == 326
                and [len(cells) for cells, _ in faces] == layout.triangles)
        layout.check_bounds(points)
    elif linked:
        require(width == 2 and len(points) == 451 and len(set(points)) == 391 and len(normals) == 449
                and [len(cells) for cells, _ in faces] ==
                [43, 43, 4, 3, 19, 73, 3, 19, 33, 32, 30, 30, 54, 27, 27, 169, 169])
        layout.check_bounds(points)
    if pad:
        require(len(faces) == 6 and len(set(points)) == len(points))
    if layout == PLACED:
        require(not compact and len(set(points)) == len(points))
    used = set()
    edges = {}
    triangles = []
    surfaces = []
    shading = {}
    boundaries = {}
    support = 14
    previous = 0
    for face, (cells, frame) in enumerate(faces):
        require(le(surf, support) > previous)
        previous = le(surf, support)
        next_face = check_face(surf, support, cells, frame, points, compact, layout)
        if compact or surf[support+7] == 0x32:
            surfaces.append(None)
        elif surf[support+7] == 0x35:
            surfaces.append(Sphere(surf, support))
        else:
            surfaces.append(Revolution(surf, support, layout))
        ring = socket and face in (1, 2)
        if shell:
            face_tags.append(previous)
            samples = {points[i] for triangle in cells for i in triangle}
            layout.face(previous, frame, surfaces[-1], samples,
                        1 if surf[next_face-1] == 1 else -1)
            if linked and surfaces[-1]:
                layout.normals(previous, surfaces[-1], cells, points, tags, normals)
            if stepped and surfaces[-1]:
                layout.stations(surfaces[-1], cells, points, tags, normals)
            if ring:
                require(surfaces[-1] and layout.carriers[previous] == layout.carriers[face_tags[1]])
                check_ring(surfaces[-1], cells, points, upper=face == 1)
        if layout and surfaces[-1]:
            for i in {i for ids in cells for i in ids}:
                normal = surfaces[-1].normal(points[i])
                require(i < len(normals))
                if layout in (DRILLED, TOOL) and surfaces[-1].angle and points[i] == surfaces[-1].origin:
                    require(normal is None)  # Checked with both complete fans below.
                else:
                    require(normal)
                    if socket or small_root:
                        check_normal(normal, tags[i], normals[i], ring=ring or small_root)
                    if sleeve:
                        layout.normal(points[i], tags[i], normals[i])
                    elif not (ring or small_root or linked):
                        require(math.dist(normal, normals[i]) < 1e-4)
                curved.add(i)
        support = next_face
        local = set()
        for ids in cells:
            a, b, c = (points[i] for i in ids)
            used.update(ids)
            u, v = subtract(b, a), subtract(c, a)
            cross = cross_product(u, v)
            require(math.hypot(*cross) > 0 and (frame is None or dot(frame, cross) > 0))
            if compact and frame is None:
                # Smooth within one face and handle only. Coincident
                # positions can have different normals at a crease.
                for i in ids:
                    old = shading.get((face, i), (0., 0., 0.))
                    shading[face, i] = tuple(x+y for x, y in zip(old, cross))
            for edge in ((a, b), (b, c), (c, a)):
                require(edge not in edges)
                edges[edge] = len(triangles)
                local.add(edge)
            triangles.append((a, b, c, face))
        boundaries.update({(x, y): face for x, y in local if (y, x) not in local})
    require(len(used) == len(points) and len(curved) == len(normals))
    if chamfer:
        unique = sum(n for _, _, n in layout.rings)
        require(width == 1 and len(points) == layout.handles
                and len(set(points)) == len(layout.stations) == unique
                and len(layout.bases) == 2 and len(triangles) == 2*unique)
        if isinstance(layout, RootRing):
            layout.check_seams(faces, points, normals)
        if small_root:
            require(len(set(zip(points, normals))) == len(points))
    if stepped:
        require(len(triangles) == 348 and len(set(points)) == 176
                and sum(s is not None for s in surfaces) == 8)
    circles = check_edges(rep, pos, points, boundaries, surf, support, width, layout, face_tags)
    if pad:
        zs = {p[2] for p in points}
        require(len(zs) == 2 and set(circles.values()) == {
            ((wall.origin[0], wall.origin[1], z), wall.radius)
            for wall in surfaces if wall for z in zs})
        require({p for segment in circles for p in segment} == set(points))
    if layout in (DRILLED, TOOL):
        check_drills(surfaces, faces, points, normals, edges, triangles, circles, truncated=layout == TOOL)
    # No missing, detached or multiply-covered surfaces.
    reached = set()
    pending = [0]
    while pending:
        i = pending.pop()
        if i not in reached:
            reached.add(i)
            a, b, c, _ = triangles[i]
            pending.extend(edges[e] for e in ((b, a), (c, b), (a, c)))
    require(len(reached) == len(triangles))

    axes = [(min(axis), max(axis)) for axis in zip(*points)]
    if bounds is not None:
        check_display_box(bounds, axes, layout)
    center = tuple((lo + hi) / 2 for lo, hi in axes)
    scale = math.hypot(*(hi - lo for lo, hi in axes)) / 2
    require(1e-6 <= scale <= 1e6)
    require(math.fsum(dot(subtract(a, center), area_vector(a, b, c))
                      for a, b, c, _ in triangles) > 0)
    # Keep the socket's saved triangles at the transverse cuts.
    if planar or shell:
        check_packing(triangles, center, scale)
    if compact:
        # No carrier for freeform faces. Keep the saved triangle order,
        # positions and boundaries, including adjoining analytic faces.
        handles = iter(ids for cells, _ in faces for ids in cells)
    elif layout == TOOL:
        require(any(isinstance(s, Sphere) for s in surfaces))
        check_packing(triangles, center, scale)
    elif layout in (PLACED, DRILLED, PAD):
        triangles = bore_display(triangles, surfaces, [frame for _, frame in faces],
                                 circles, center, scale)
    elif layout == RING:
        require(any(s and s.torus for s in surfaces))
        if mixed:
            try:
                refined = ring_display(triangles, surfaces, circles)
                if refined is not triangles:
                    check_packing(refined, center, scale)
                    triangles = refined
            except (ValueError, KeyError):
                pass  # Keep the complete saved mesh rather than a partial refinement.
    elif not shell:
        triangles = refine(triangles, surfaces, circles)
    count = 3 * len(triangles)
    output = bytearray(f"formatlas-mesh-v4\n{len(triangles)} {count} detail mm {scale}\n".encode())
    for a, b, c, face in triangles:
        flat = unit(area_vector(a, b, c))
        surface = surfaces[face]
        ids = next(handles) if compact else (None, None, None)
        for p, i in zip((a, b, c), ids):
            normal = (surface.normal(p) if surface else None) or flat
            if layout in (PLACED, DRILLED, TOOL, PAD) and not surface:
                normal = faces[face][1]
            if compact and (face, i) in shading:
                smooth = unit(shading[face, i])
                if smooth and dot(smooth, flat) > 0.5:
                    normal = smooth
            require(dot(normal, flat) > 0)
            output.extend(struct.pack("<6f", *(x/scale for x in subtract(p, center)), *normal))
    output.extend(struct.pack(f"<{count}I", *range(count)))
    return output


def preview(data):
    return mesh(*representation(data))
