"""Stored two-seed circular patterns in a flat Inventor scene."""

from collections import Counter
import math
import struct

from inventor_assembly import (body_boxes, compact_view, derived_records, dot, flat_references,
                               placed, record_payloads, require, sub, tag, unique)
from inventor_flat import ORIGIN, contact_cache, verify_joints
from inventor_nested import BODY, LINK, PATH, POSE


REFERENCES = (1, 2, 3, 4, 5, 5, 6, 5, 5, 6)+(7,)*32
PATTERN = "bbed39d7d411ca646000afb4129487b0"
ELEMENT = "c1219e88d411ae3b6000ef830e73fcb0"
AXIS = "90d65c6cd411b5646000afb4129487b0"
PAIR = "08d0d0b9d4112d5f6000f8830e73fcb0"
MEMBER = "07d0d0b9d4112d5f6000f8830e73fcb0"


def rotation(base, seed, member, center, angle):
    """Compare complete stored frames in the grounded part's coordinates."""
    def local(matrix, point):
        delta = sub(placed(point+(0, 0, 0), matrix)[:3], base[3:12:4])
        return tuple(dot(delta, base[i:12:4]) for i in range(3))

    c, s = math.cos(angle), math.sin(angle)
    x, y = center
    for point in ((0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)):
        u, v, w = local(seed, point)
        expected = (x+(u-x)*c-(v-y)*s, y+(u-x)*s+(v-y)*c, w)
        require(math.dist(expected, local(member, point)) < 1e-10)


def patterns(dc, read, graphics, draw, parts, slots):
    # UFRx slots, not numeric occurrence IDs, order both seed pairs.
    by_slot = {slot: k for k, slot in slots.items()}
    require(by_slot.keys() == set(range(1, 43)) and all(slots[k] == k for k in range(1, 11)))
    pairs = {}
    for i in range(2):
        index, first, axis = 77+i, 559+9*i, 188+27*i
        base, group = 17+16*i, 682+42*i
        row = dc[index]
        require(row["type_id"] == PATTERN and read(row, 134)[6:] == struct.pack(
            "<32I", ORIGIN+first-1, 0x8000200, ORIGIN+2, group, 0, ORIGIN+126, 0, i+1,
            0x30000002, 2, 2, 0, ORIGIN+base, ORIGIN+base+1, 0x30000002, 8, 9, 0,
            *range(ORIGIN+first, ORIGIN+first+8), 8, 0x30000002, 0, 1, 0, ORIGIN+axis))
        value = read(dc[axis], 132)
        require(dc[axis]["type_id"] == AXIS and value[6:50] == struct.pack(
            "<11I", 0, 512, ORIGIN+2, group-13, 0xffffffff, 2502, 0x30000002, 0, ORIGIN+345, 0, 8))
        angle, x, y, z = struct.unpack_from("<4d", value, 50)
        require(angle == math.pi/4 and all(abs(v) < 1e6 for v in (x, y, z))
                and value[82:] == struct.pack("<6dH", 0, 0, 1, 0, 0, 0, 0))
        for j in range(8):
            item = dc[first+j]
            ground = base+2*j
            require(item["type_id"] == ELEMENT and read(item, 50)[6:] == struct.pack(
                "<11I", j+1, 0, 0x30000002, 2, 2, 0, ORIGIN+ground, ORIGIN+ground+1,
                ORIGIN+index, 0x30000002, 0))
            pair = graphics[105+40*i+j]
            start = 284+48*i+2*j
            require(pair["type_id"] == PAIR and draw(pair, 47)[6:] == struct.pack(
                "<8xB8I", 1, 0x30000003, 2, 0, ORIGIN+start, ORIGIN+start+1, 53+8*i+j,
                ORIGIN+30+17*i, j+1))
            for side in range(2):
                seed = by_slot[base-6+side]
                k = by_slot[ground-6+side]
                rotation(parts[1][2], parts[seed][2], parts[k][2], (x, y), j*angle)
                pairs[k] = (group, j+1)
    return pairs


def encoded_pose(raw, matrix, *, exact=False):
    mask = struct.unpack_from("<I", raw)[0] ^ 0x70008000
    require(mask in (0, 0x10, 0x20, 0x200020, 0x100010))
    values = iter(struct.unpack(f"<{12-(mask & 4095).bit_count()}d", raw[4:]))
    decoded = tuple((-1 if mask & (65536 << i) else 1) if mask & (1 << i) else next(values)
                    for i in range(12))
    require(decoded == matrix[:12] if exact else math.dist(decoded, matrix[:12]) < 1e-12)


def graphic_pose(graphics, draw, placement, slot, k, matrix):
    # Each pattern element points to two successive graphics rows.
    i, j = divmod(slot-11, 16)
    index = 9+2*k if slot <= 10 else 284+48*i+j
    number = 8+k if slot <= 10 else 20+17*i+j
    target = 8+2*k if slot <= 10 else 31+17*i+j
    row = graphics[index]
    require(placement["record_ordinal"] == index and placement["graphics_index"] == number
            and row["token"] == placement["segment_token"]
            and row["type_id"] == ("a26371cad011b2d30008bfbb21eddc09" if slot <= 10 else MEMBER))
    value = draw(row, row["payload_len"])
    tail = b"\0\7"+struct.pack("<I", k)+tag("GRx")+struct.pack("<HIII", 1, number, ORIGIN+target, k)
    limit = float.fromhex("0x1.fffffffffffffp1023")
    tail += struct.pack("<6d", *([limit]*3+[-limit]*3))
    if slot > 10:
        tail += struct.pack("<I", ORIGIN+105+40*i+j//2)
    require(value.endswith(tail))
    encoded = value[15:-len(tail)]
    encoded_pose(encoded, matrix, exact=True)
    return encoded


def assembly(storage, native, parts, data):
    require(parts.keys() == set(range(1, 43))
            and flat_references(native, parts, paired=True) == [1, 1, 1, 1, 2, 4, 32])
    compact_view(storage, native, paired=True)
    slots = {x["occurrence_id"]: x["occurrence_key"] for x in native["ufrx_occurrences"]}
    raw, _ = derived_records(storage, native, contact=True, slots=slots)
    cache = contact_cache(native, parts, data, raw, REFERENCES)
    dc, read = record_payloads(storage, native, "am_dc")
    rx, payload = record_payloads(storage, native, "am_rx")
    graphics, draw = record_payloads(storage, native, "am_graphics")
    for rows, counts in ((rx, {POSE: 42, LINK: 42}), (dc, {PATH: 42, BODY: 42, PATTERN: 2, ELEMENT: 16}),
                         (graphics, {PAIR: 16, MEMBER: 32})):
        actual = Counter(row["type_id"] for row in rows.values())
        require(all(actual[kind] == count for kind, count in counts.items()))
    pairs = patterns(dc, read, graphics, draw, parts, slots)
    joints = unique(native["am_dc_constraints"], "record_ordinal")
    expected = [(3, 1, 5, 7), (3, 2, 5, 7), (2, 3, 1, 3), (3, 1, 1, 3), (3, 4, 2, 0),
                (4, 3, 1, 3), (4, 3, 1, 3), (5, 2, 5, 6), (6, 2, 5, 6), (7, 4, 5, 4),
                (10, 4, 5, 4), (9, 1, 5, 6), (8, 1, 5, 6), (11, 1, 5, 6), (12, 2, 5, 6),
                (13, 2, 5, 6), (14, 1, 5, 6), (2, 4, 11, 0)]
    verify_joints(native, parts, joints, expected, range(60, 77), 103, {60, 61, 69, 70}, slots)
    owners = unique(native["assembly_occurrences"], "occurrence_id")
    placements = unique(native["assembly_placements"], "occurrence_id")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    roster, nodes = {}, set()
    for k, (_, _, matrix, _) in parts.items():
        slot = slots[k]
        owner, ground = owners[k], grounds[6+slot]
        row = dc[owner["record_ordinal"]]
        require(owner["ordinal_key"] == 44+k and owner["related_references"] == [ORIGIN+6+slot]
                and row["type_id"] == "604d8790d011f8d10008cabc0663dc09"
                and read(row, 84) == struct.pack("<IH6I", 0, owner["header_id"], 0, 512, ORIGIN+2,
                    owner["node_index"], 0xffffffff, 0xffffffff)+struct.pack("<9IHI", 0x30000002, 0, 44+k,
                    0x30000002, 1, 1, 0, ORIGIN+6+slot, owner["child_reference"], 512, k)+tag("DCx")+b"\1\0")
        flags = 0x4000200 if k in pairs else {1: 0x2000200, 4: 0x1000200}.get(k, 512)
        state = read(dc[6+slot], 38)
        node, = struct.unpack_from("<I", state, 18)
        require(0 < node < ORIGIN and node not in nodes and ground["segment_token"] == owner["segment_token"]
                and ground["flags"] == flags and dc[6+slot]["type_id"] == "614d8790d011f8d10008cabc0663dc09"
                and state == struct.pack("<IH8I", 0, ground["header_id"], ORIGIN+356+slot, flags, ORIGIN+2,
                                         node, 0xffffffff, 2502, slot+2, ORIGIN+owner["record_ordinal"]))
        nodes.add(node)
        graphic = graphic_pose(graphics, draw, placements[k], slot, k, matrix)
        pose, body = rx[1+k], rx[45+k]
        extra = struct.pack("<I", 515) if k == 1 else b""
        frame = payload(pose, pose["payload_len"])
        header = struct.pack("<I", ORIGIN+45+k)+extra
        require(pose["type_id"] == POSE and body["type_id"] == LINK and frame.startswith(header, 6)
                and frame[-12:] == struct.pack("<III", k, 0, node)
                and all(abs(x) < 1e6 for x in struct.unpack_from("<9d", frame, len(frame)-124)))
        if k == 1 or k > 14:
            seed = 0 if k == 1 else 11+16*((slot-11)//16)+(slot-11)%2
            require(frame[-52:-12] == b"\2"+bytes(26)+struct.pack("<I9x", seed))
        else:
            require(frame[-52] == 1 and frame[-27:-12] == bytes(15)
                    and abs(math.hypot(*struct.unpack_from("<3d", frame, len(frame)-51))-1) < 1e-8)
        encoded = frame[6+len(header):-124]
        encoded_pose(encoded, matrix)
        ref = REFERENCES[k-1]
        link = cache[ref]
        style = tag(("Aluminum - Flat" if ref <= 3 else "Smooth - Black" if ref == 4 else
                     "Stainless - Brushed" if ref == 6 else "Glossy - Black"))
        record = payload(body, 174+len(style))
        require(record[6:30] == struct.pack("<HI", 512, k)+tag("AmRx")+struct.pack("<HI", 1, ORIGIN+88+k)
                and record[30:78] == link[22:38]+link[154:170]+link[88:104])
        roster[k] = body_boxes(record, style)
        require(list(roster[k]) == [2])
        prefix = struct.pack("<5I", 0x30000002, 1, 1, 0, k)
        tail = link[22:38]+link[88:104]
        path, solid = dc[397+2*slot], dc[398+2*slot]
        body_pose = encoded if k in pairs else graphic
        require(path["type_id"] == PATH and solid["type_id"] == BODY
                and read(path, 62+len(encoded)+len(style))[6:] == prefix+encoded+bytes(4)+style+tail
                and read(solid, 138+len(body_pose))[6:] == prefix+body_pose+struct.pack("<3xIB", 2, 0)
                +tail+struct.pack("<II", 2, 2)+record[122:170]+link[154:170])
    return roster, pairs
