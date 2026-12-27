"""Synthetic CGM thin Pad topology and independent dimension checks."""

from pathlib import Path
import struct
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from catia_thin import check_solid


def links(address, targets, *, explicit=False):
    result = bytearray() if explicit else bytearray([128+len(targets)])
    for target in targets:
        ahead = target > address
        distance = target-address-1 if ahead else address-target
        mode = 2 if ahead else 0
        if distance < 64:
            result.append(4*distance+mode+1)
        else:
            size = 1 if distance < 256 else 2
            result.append(4*size+mode)
            result.extend(distance.to_bytes(size, "little"))
    return bytes(result)


def pad(x, y, h, vertex_ids=(761, 763, 765, 759, 762, 764, 766, 760)):
    records = {}

    def put(a, kind, tail=b"", refs=None, *, explicit=False):
        records[a] = (19 if kind == 91 else 3, kind,
                      (links(a, refs, explicit=explicit) if refs else b"")+tail)

    put(718, 91, b"\1\0\0\0\0\xea\x0f", [732])
    box = struct.pack("<6f", -x-.1, x+.1, -y-.1, y+.1, -.1, h+.1)
    put(840, 91, b"\1\0\0\0\1"+box+b"\xff\xff", [732])
    put(732, 101, b"\1\0\0\0\3\0", [733])
    put(733, 96, refs=[734])
    faces = range(735, 741)
    put(734, 97, b"\xf1\x01\xff\xff", faces)
    planes = (771, 772, 773, 774, 166, 775)
    corners = ((-x, y), (-x, -y), (x, -y), (x, y))
    pairs = [(0, 1), (1, 2), (2, 3), (0, 3)]+[(i, cap) for cap in (4, 5) for i in range(4)]
    edges = dict(zip(pairs, range(747, 759)))
    widths = (2*x, 2*y, 2*x, 2*y)
    cap_trims = (struct.pack("<H3d", 2, y, -x, x), struct.pack("<H3d", 1, -x, -y, y),
                 struct.pack("<H6d", 0, 0, -y, -1, 0, -x, x),
                 struct.pack("<H6d", 0, x, 0, 0, -1, -y, y))
    trims = {}
    for i, (face, plane, loop) in enumerate(zip(faces, planes, range(741, 747))):
        put(face, 95, b"\xff\xff" if i < 4 else b"\1\0", [plane, loop])
        if i < 4:
            put(plane, 39, struct.pack("<3dB6d", *corners[i], 0, 94-i%2,
                                       1 if i < 2 else -1, 1, 0, widths[i], 0, h))
        else:
            put(plane, 39, struct.pack("<3dB2d", 0, 0, 0 if i == 4 else h, 238, 1, 1))
        order = (5, (i+1)%4, 4, (i-1)%4) if i < 4 else range(4)
        chain = []
        for k, j in enumerate(order):
            c = 776+4*i+k if i < 4 else 682-j if i == 4 else 792+j
            if i >= 4:
                payload = cap_trims[j]
            elif j >= 4:
                payload = struct.pack("<H3d", 2, h if j == 5 else 0, 0, widths[i])
            else:
                payload = struct.pack("<H3d", 1, 0 if k == 1 else widths[i], 0, h)
            put(c, 24, payload, [plane], explicit=True)
            trims[i, j] = c
            chain.extend((c, edges[tuple(sorted((i, j)))]))
        put(loop, 98, b"\x84\x41\xda\x0d\0\0" if i < 4 else b"\x84\x41\xdb\x06\0\0", chain+[plane])

    params = [[] for _ in range(8)]
    for k, ((a, b), e) in enumerate(edges.items()):
        if b < 4:
            v = b if (a, b) == (0, 3) else a
            endpoints = v, v+4
            limits = (0, h)
            packet = b"\x0a\x01\0"+struct.pack("<6d", -1e7, 1e7, 0, *limits, 0)
        else:
            w = widths[a]/2
            lo, hi = -w, w
            base = 4*(b-4)
            endpoints = base+(a-1)%4, base+a
            limits = hi, lo
            packet = bytes((11 if a == 3 else 10, 3, 0))
            packet += struct.pack("<9d", -1e7, 1e7-w, 0, -1e7+w, 1e7, 1, -w, lo, hi)
            if a != 3:
                packet += bytes(8)
            a, b = b, a
        j, c = 804+k, trims[a, b]
        put(j, 36, packet, [c, trims[b, a]])
        k0, k1 = 816+2*k, 817+2*k
        put(e, 94, b"!" if k < 4 else b'"', [vertex_ids[v] for v in endpoints]+[k0, k1], explicit=True)
        for p, t, v in zip((k0, k1), limits, endpoints):
            put(p, 6, struct.pack("<dI", t, 1)*2, [j, c])
            params[v].append(p)
    for i, p in enumerate(params):
        put(vertex_ids[i], 93, b"\0", [796+i], explicit=True)
        put(796+i, 5, refs=p)

    surf = bytes(14)+b"".join(struct.pack("<I45x", f) for f in faces)
    surf += b"".join(struct.pack("<BIH4B", 0x60, e, 2, 0x33, 0x36, b, a)
                     for (a, b), e in edges.items())
    surf += b"".join(struct.pack("<BIH", 0x54, v, 0) for v in range(759, 767))
    return records, surf


class ThinTests(unittest.TestCase):
    def test_dimensions_not_display_roundtrip(self):
        for expected in ((2.375000000000001, 4.125, .3750000000000001), (7.5, 3.125, .0625)):
            with self.subTest(expected=expected):
                self.assertEqual(check_solid(*pad(*expected)), expected)

    def test_vertex_labels_cannot_be_permuted(self):
        with self.assertRaises(ValueError):
            check_solid(*pad(7.5, 3.125, .0625, (759, 763, 765, 761, 762, 764, 766, 760)))

    def test_bad_allocations(self):
        records, surf = pad(7.5, 3.125, .0625)
        for address in records:
            flag, kind, payload = records[address]
            for change in (None, (flag^16, kind, payload), (flag, kind^1, payload),
                           (flag, kind, payload[:-1])):
                with self.subTest(address=address, change=change), self.assertRaises(ValueError):
                    modified = records.copy()
                    if change is None:
                        del modified[address]
                    else:
                        modified[address] = change
                    check_solid(modified, surf)

    def test_bad_topology_and_coordinates(self):
        records, surf = pad(7.5, 3.125, .0625)
        for address, offset in ((734, -3), (747, -1), (741, -4), (771, 24),
                                (775, 21), (776, -3), (804, 5), (816, -4), (796, 1)):
            flip = bytearray(records[address][2])
            flip[offset] ^= 0x40
            with self.subTest(address=address), self.assertRaises(ValueError):
                check_solid(records | {address: (*records[address][:2], bytes(flip))}, surf)
        for offset in (14, 309, 317, 318, 441):
            flip = bytearray(surf)
            flip[offset] ^= 0x40
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                check_solid(records, bytes(flip))


if __name__ == "__main__":
    unittest.main()
