"""Flat Inventor displays with retained projected constraint references."""

import hashlib
import math
import struct
from collections import Counter

from inventor_assembly import (IDENTITY, body_boxes, cache_links, compact_view, cross, derived_records,
                               dot, flat_references, placed, record_payloads, require, sub, tag, unique)
from inventor_nested import BODY, FIELDS, LINK, PATH, POSE


ORIGIN = 0x80000001
GROUND = {1: 9, 2: 8, 3: 10}
PROJECTED = {72: 1, 79: 1, 86: 1, 114: 3, 121: 3, 128: 1, 135: 1}


def projections(native, report, *, contact=False, paired=False):
    """Only the profile's projected references, never a missing placement."""
    decode = report["decode_report"]
    token, = {x["segment_token"] for x in native["am_dc_constraints"]}
    indices = [103] if paired else [41] if contact else list(PROJECTED)
    first = [f"inventor:assembly:constraint#{token}-{i} (kind 11 is a projected reference)"
             for i in indices[:3]]
    warning = {"severity": "warning", "code": {"kind": "namespaced", "value": {
        "namespace": "inventor", "code": "assembly.constraint-projection-native",
        "kind": "feature_history_retained"}},
        "message": f"{len(indices)} assembly constraint(s) keep their native records; first: " + "; ".join(first)}
    losses = decode["losses"]
    require(losses.count(warning) == 1)
    return dict(report, decode_report=dict(decode, losses=[x for x in losses if x != warning]))


def constraints(native, parts):
    # Check every saved mate and flush, including three independent
    # directions per occurrence. Do not solve or apply any constraint.
    planes = [(0, 2, 1), (0, 2, 2), (0, 2, 1), (2, 1, 1), (2, 1, 2),
              (1, 2, 1), (2, 3, 2), (0, 3, 1), (0, 3, 2), (2, 3, 2)]
    joints = unique(native["am_dc_constraints"], "record_ordinal")
    require(joints.keys() == set(range(22, 32)) | PROJECTED.keys())
    owners = unique(native["assembly_occurrences"], "occurrence_id")
    normals = {}
    for i, joint in joints.items():
        a, b, kind = (2, PROJECTED[i], 11) if i in PROJECTED else planes[i-22]
        require(joint["kind"] == kind and joint["flags"] == 512 and joint["suppressed"] is False
                and joint["status"] == joint["bits"] == 0)
        sides = []
        for key, side in zip((a, b), joint["sides"], strict=True):
            ordinal = GROUND.get(key)
            require(side["path"] == ([key] if key else []) and side["occurrence_ordinal"] == ordinal
                    and side["occurrence_reference"] == (ORIGIN+ordinal if key else 0)
                    and (not key or owners[key]["segment_token"] == joint["segment_token"]))
            g = side["geometry"]
            if kind == 11:
                require(g == {"kind": "unread"} and not joint["holders"]
                        and side["copy_ordinal"] == i-(4 if key == 2 else 6)
                        and side["copy_reference"] == ORIGIN+side["copy_ordinal"]
                        and side["copy_payload_len"] == {1: 110, 2: 74, 3: 78}[key]
                        and side["copy_type_id"] == ("5f35cf76d511881c10000697994909b5" if key == 2
                                                     else "0a9476f0d41115f210000097994909b5"))
                continue
            require(g["kind"] == "plane" and len(g["origin"]) == len(g["u"]) == len(g["v"]) == 3
                    and all(abs(math.hypot(*axis)-1) < 1e-8 for axis in (g["u"], g["v"]))
                    and abs(dot(g["u"], g["v"])) < 1e-8)
            sides.append(placed(g["origin"]+list(cross(g["u"], g["v"])), parts[key][2] if key else IDENTITY))
        if kind != 11:
            holder, = joint["holders"]
            x, y = sides
            require(holder["role"] == 3 and holder["value"] == holder["nominal"] == 0
                    and abs(dot(x[3:], y[3:]) - (-1 if kind == 1 else 1)) < 1e-8
                    and abs(dot(sub(x[:3], y[:3]), y[3:])) < 1e-8)
            normals[i] = x[3:]
    for i in (22, 25, 28):
        require(abs(dot(cross(normals[i], normals[i+1]), normals[i+2])) > 1-1e-8)


def assembly(storage, native, parts, data):
    require(list(parts) == [1, 2, 3] and not any(native[k] for k in (
        "segment_meta_issues", "segment_bulk_issues", "unpaired_segments", "presentation_record_issues")))
    compact_view(storage, native, split=True)
    constraints(native, parts)
    # The first two prototype documents have the same document ID.
    # Bind the actual occurrence records to separate cache identities.
    raw, _ = derived_records(storage, native, nested=True, split=True)
    refs = unique(native["external_references"], "reference_id")
    require(refs.keys() == parts.keys() and len(unique(refs.values(), "database_id")) == 3
            and all(x["flags"] == x["occurrence_count"] == 1 and x["state"] == [0, 0]
                    and not x["state_groups"] for x in refs.values()))
    cache = cache_links(data, list(parts))
    require(len({v[22:38] for v in cache.values()}) == 3)
    dc, read = record_payloads(storage, native, "am_dc")
    rx, payload = record_payloads(storage, native, "am_rx")
    graphics, draw = record_payloads(storage, native, "am_graphics")
    for rows, kinds in ((rx, (POSE, LINK)), (dc, (PATH, BODY))):
        counts = Counter(x["type_id"] for x in rows.values())
        require(all(counts[kind] == 3 for kind in kinds))
    owners = unique(native["assembly_occurrences"], "occurrence_id")
    placements = unique(native["assembly_placements"], "occurrence_id")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    roster = {}
    for k, (name, _, matrix, _) in parts.items():
        link = cache[k]
        first = -289-len(tag(name))
        require(raw[k][first+81:-208] == tag(name) and struct.unpack_from("<I", raw[k], 4) == (k,)
                and raw[k][178:194] == bytes.fromhex(refs[k]["document_id"]))
        for (code, start), pos in zip(FIELDS, (first, -197, -170, -143, -116, -89, -62)):
            require(link[start-1] == code and raw[k][pos-6:pos] == struct.pack("<BIB", code, 1, code)
                    and raw[k][pos:pos+16] == link[start:start+16] == link[start+16:start+32])
        owner = owners[k]
        ground = grounds[GROUND[k]]
        node = owner["node_index"]
        row = dc[owner["record_ordinal"]]
        require(row["type_id"] == "604d8790d011f8d10008cabc0663dc09"
                and read(row, 84)[30:] == struct.pack("<9IHI", 0x30000002, 0, 6+k, 0x30000002,
                    1, 1, 0, ORIGIN+GROUND[k], owner["child_reference"], 512, k)+tag("DCx")+b"\1\0")
        require(owner["ordinal_key"] == 6+k and owner["related_references"] == [ORIGIN+GROUND[k]]
                and ground["flags"] == (512 if k == 2 else 0x1000200)
                and ground["segment_token"] == owner["segment_token"]
                and dc[GROUND[k]]["type_id"] == "614d8790d011f8d10008cabc0663dc09"
                and read(dc[GROUND[k]], 30)[10:] == struct.pack(
                    "<5I", ground["flags"], ORIGIN+2, node+1, GROUND[k]-4, ORIGIN+owner["record_ordinal"]))
        if k == 1:
            require(math.dist(matrix, IDENTITY) < 6e-15)
            encoded = struct.pack("<HH10d", 0x8000, 0x7088, *matrix[:3], *matrix[4:7], *matrix[8:12])
        else:
            require(matrix == (-1., 0., 0., 0., 0., 1., 0., 0., 0., 0., -1., matrix[11], 0., 0., 0., 1.))
            encoded = struct.pack("<I", 0x7fdf8421) if k == 2 else struct.pack("<Id", 0x77df8421, matrix[11])
            require(matrix[11] == 0 if k == 2 else abs(matrix[11]) > 0)
        pose, body = rx[1+k], rx[6+k]
        placement = placements[k]
        graphic = graphics[9+2*k]
        require(placement["record_ordinal"] == 9+2*k and placement["graphics_index"] == 8+k
                and graphic["token"] == placement["segment_token"]
                and graphic["type_id"] == "a26371cad011b2d30008bfbb21eddc09")
        frame = payload(pose, (222, 138, 146)[k-1])
        extra = struct.pack("<I", 515) if k == 1 else b""
        require(pose["type_id"] == POSE and body["type_id"] == LINK
                and frame[:-124] == struct.pack("<IHI", 0, 3*k+3, ORIGIN+6+k)+extra+encoded
                and frame[-52:] == b"\2"+bytes(39)+struct.pack("<III", k, 0, node+1)
                and all(abs(x) < 1e6 for x in struct.unpack_from("<9d", frame, len(frame)-124))
                and draw(graphic, 93+len(encoded))[15:-78] == encoded)
        style = tag(("滑らか - 標準の灰色", "滑らか - 淡いオレンジ", "赤")[k-1])
        record = payload(body, 174+len(style))
        require(record[:30] == struct.pack("<IHHI", 0, 3*k+1, 512, k)+tag("AmRx")+struct.pack("<HI", 1, ORIGIN+10+k)
                and record[30:78] == link[22:38]+link[154:170]+link[88:104] and record[174:] == style)
        roster[k] = body_boxes(record, style)
        require(list(roster[k]) == [2])
        row = 170+2*(GROUND[k]-8)
        for j, kind in enumerate((PATH, BODY)):
            item = dc[row+j]
            value = read(item, item["payload_len"])
            prefix = struct.pack("<4I", 0x30000002, 1, 1, 0)+struct.pack("<I", k)+encoded
            tail = link[22:38]+link[88:104]
            if j:
                prefix += struct.pack("<3xIB", 2, 0)
                tail += struct.pack("<II", 2, 2)+record[122:170]+link[154:170]
            else:
                prefix += bytes(4)+style
            require(item["type_id"] == kind and value[6:] == prefix+tail)
    return roster


def contact_constraints(native, parts):
    # One flush, two coincident axes and four inserts. Check the stored
    # poses; the final projection supplies no placement or geometry.
    joints = unique(native["am_dc_constraints"], "record_ordinal")
    expected = [(1, 2, 2, 0), (1, 2, 1, 0), (2, 1, 1, 3), (4, 2, 5, 4),
                (5, 2, 5, 5), (6, 2, 5, 6), (3, 1, 5, 6), (1, 2, 11, 0)]
    verify_joints(native, parts, joints, expected, range(24, 31), 41, {27}, {k: k for k in parts})


def verify_joints(native, parts, joints, expected, geometric, projection, opposed, slots):
    owners = unique(native["assembly_occurrences"], "occurrence_id")
    require(len(joints) == len(expected))
    for i, (left, right, kind, mode) in zip((*geometric, projection), expected, strict=True):
        joint = joints[i]
        require(joint["kind"] == kind and joint["flags"] == 512+(mode << 22)
                and joint["suppressed"] is False and joint["status"] == joint["bits"] == 0)
        sides = []
        for key, side in zip((left, right), joint["sides"], strict=True):
            require(side["path"] == [key] and side["occurrence_ordinal"] == 6+slots[key]
                    and side["occurrence_reference"] == ORIGIN+6+slots[key]
                    and owners[key]["segment_token"] == joint["segment_token"])
            g = side["geometry"]
            if kind == 11:
                require(g == {"kind": "unread"} and not joint["holders"]
                        and side["copy_ordinal"] == projection-(1 if key == left else 3)
                        and side["copy_reference"] == ORIGIN+side["copy_ordinal"]
                        and side["copy_payload_len"] == (82 if key == left else 86)
                        and side["copy_type_id"] == ("5f35cf76d511881c10000697994909b5" if key == left
                                                     else "0a9476f0d41115f210000097994909b5"))
                continue
            if kind == 5:
                require(g["kind"] == "circle" and 1e-4 < g["radius"] < 1e5)
                point, axis = g["centre"], g["normal"]
            elif kind == 1:
                require(g["kind"] == "line")
                point, axis = g["point"], g["direction"]
            else:
                require(g["kind"] == "plane" and len(g["u"]) == len(g["v"]) == 3
                        and all(abs(math.hypot(*v)-1) < 1e-8 for v in (g["u"], g["v"]))
                        and abs(dot(g["u"], g["v"])) < 1e-8)
                point, axis = g["origin"], cross(g["u"], g["v"])
            require(len(point) == len(axis) == 3 and abs(math.hypot(*axis)-1) < 1e-8)
            sides.append(placed(point+list(axis), parts[key][2]))
        if kind != 11:
            holder, = joint["holders"]
            x, y = sides
            delta = sub(x[:3], y[:3])
            sign = -1 if kind == 1 or i in opposed else 1
            require(holder["role"] == 3 and holder["value"] == holder["nominal"] == 0
                    and math.dist(x[3:], [sign*v for v in y[3:]]) < 1e-8)
            if kind == 5:
                require(math.hypot(*delta) < 1e-8)
            elif kind == 1:
                require(math.hypot(*cross(delta, y[3:])) < 1e-8)
            else:
                require(abs(dot(delta, y[3:])) < 1e-8)


def contact_pose(key, matrix):
    # The low twelve bits omit exact units. The corresponding high
    # bits mark the negative units, not free parameters.
    mask = (0, 0, 0x400, 0x20412, 0, 0x20002)[key-1]
    values = []
    for j, value in enumerate(matrix[:12]):
        if mask & (1 << j):
            require(value == (-1 if mask & (1 << (16+j)) else 1))
        else:
            values.append(value)
    return struct.pack(f"<I{len(values)}d", 0x70008000 | mask, *values)


def contact_cache(native, parts, data, raw, references=(1, 2, 3, 4, 4, 4)):
    refs = unique(native["external_references"], "reference_id")
    require(refs.keys() == set(references))
    # Ten fields per cache record. Field 31 precedes field 17 in UFRx.
    count = len(references)+1
    require(data[:14] == struct.pack("<HIII", 3, 5, count, 0))
    cache = {}
    pos = 14
    for key in range(count):
        if key:
            label = tag(str(key))
            require(data.startswith(label, pos))
            pos += len(label)
        link = data[pos:pos+302]
        pos += 302
        require(link[:5] == struct.pack("<IB", 10, 35) and link[219:237] == b"\x28"+bytes(16)+b"\x2a")
        if not key:
            require(link[22:38] != link[38:54] and link[270:286] != link[286:302])
            continue
        require(link[5:21] == bytes(16))
        ref = references[key-1]
        require(cache.setdefault(ref, link) == link)
        value = raw[key]
        name = tag(parts[key][0])
        first = -289-len(name)
        require(struct.unpack_from("<I", value, 4) == (ref,) and value[first+81:-208] == name
                and value[178:194] == bytes.fromhex(refs[ref]["document_id"]))
        for (code, start), offset in zip(((31, 270), *FIELDS), (first-54, first, -197, -170, -143, -116, -89, -62)):
            require(link[start-1] == code and value[offset-6:offset] == struct.pack("<BIB", code, 1, code)
                    and value[offset:offset+16] == link[start:start+16] == link[start+16:start+32])
    require(data[pos:] == b"\0" and len({v[22:38] for v in cache.values()}) == len(refs)
            and all(v[22:38] != bytes(16) for v in cache.values()))
    return cache


def contact_assembly(storage, native, parts, data):
    require(list(parts) == list(range(1, 7)) and flat_references(native, parts) == [1, 1, 1, 3])
    compact_view(storage, native, contact=True)
    contact_constraints(native, parts)
    raw, _ = derived_records(storage, native, contact=True)
    cache = contact_cache(native, parts, data, raw)
    dc, read = record_payloads(storage, native, "am_dc")
    rx, payload = record_payloads(storage, native, "am_rx")
    graphics, draw = record_payloads(storage, native, "am_graphics")
    for rows, kinds in ((rx, (POSE, LINK)), (dc, (PATH, BODY))):
        counts = Counter(x["type_id"] for x in rows.values())
        require(all(counts[kind] == 6 for kind in kinds))
    owners = unique(native["assembly_occurrences"], "occurrence_id")
    placements = unique(native["assembly_placements"], "occurrence_id")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    nodes = set()
    roster = {}
    for k, (_, _, matrix, _) in parts.items():
        link = cache[min(k, 4)]
        owner = owners[k]
        ground = grounds[6+k]
        row = dc[owner["record_ordinal"]]
        require(row["type_id"] == "604d8790d011f8d10008cabc0663dc09"
                and read(row, 84) == struct.pack("<IH6I", 0, owner["header_id"], 0, 512, ORIGIN+2,
                    owner["node_index"], 0xffffffff, 0xffffffff)+struct.pack("<9IHI", 0x30000002, 0, 8+k, 0x30000002,
                    1, 1, 0, ORIGIN+6+k, owner["child_reference"], 512, k)+tag("DCx")+b"\1\0")
        require(owner["ordinal_key"] == 8+k and owner["related_references"] == [ORIGIN+6+k]
                and ground["flags"] == {1: 0x2000200, 2: 0x1000200}.get(k, 512)
                and dc[6+k]["type_id"] == "614d8790d011f8d10008cabc0663dc09")
        # Ground and AmRx pose share a node ID distinct from the DCx owner.
        state = read(dc[6+k], 38)
        node, = struct.unpack_from("<I", state, 18)
        require(0 < node < ORIGIN and node not in nodes and ground["segment_token"] == owner["segment_token"]
                and state == struct.pack("<IH8I", 0, ground["header_id"], ORIGIN+125+k, ground["flags"], ORIGIN+2, node,
                0xffffffff, 0xffffffff if k <= 2 else 2502, k+2, ORIGIN+owner["record_ordinal"]))
        nodes.add(node)
        encoded = contact_pose(k, matrix)
        placement = placements[k]
        graphic = graphics[9+2*k]
        require(placement["record_ordinal"] == 9+2*k and placement["graphics_index"] == 8+k
                and graphic["token"] == placement["segment_token"]
                and graphic["type_id"] == "a26371cad011b2d30008bfbb21eddc09"
                and draw(graphic, 93+len(encoded))[15:-78] == encoded)
        pose, body = rx[1+k], rx[9+k]
        extra = struct.pack("<I", 515) if k == 1 else b""
        frame = payload(pose, 134+len(extra)+len(encoded))
        require(pose["type_id"] == POSE and body["type_id"] == LINK
                and frame[6:-124] == struct.pack("<I", ORIGIN+9+k)+extra+encoded
                and frame[-52:] == b"\2"+bytes(39)+struct.pack("<III", k, 0, node)
                and all(abs(x) < 1e6 for x in struct.unpack_from("<9d", frame, len(frame)-124)))
        style = tag(("滑らか - 赤", "滑らか - 淡いオレンジ", "Glossy - Black", "Stainless - Brushed")[min(k, 4)-1])
        record = payload(body, 174+len(style))
        require(record[6:30] == struct.pack("<HI", 512, k)+tag("AmRx")+struct.pack("<HI", 1, ORIGIN+16+k)
                and record[30:78] == link[22:38]+link[154:170]+link[88:104])
        roster[k] = body_boxes(record, style)
        require(list(roster[k]) == [2])
        prefix = struct.pack("<5I", 0x30000002, 1, 1, 0, k)+encoded
        tail = link[22:38]+link[88:104]
        path, solid = dc[130+2*k], dc[131+2*k]
        require(path["type_id"] == PATH and solid["type_id"] == BODY
                and read(path, 62+len(encoded)+len(style))[6:] == prefix+bytes(4)+style+tail
                and read(solid, 138+len(encoded))[6:] == prefix+struct.pack("<3xIB", 2, 0)
                +tail+struct.pack("<II", 2, 2)+record[122:170]+link[154:170])
    return roster
