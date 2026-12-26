"""Three-part Inventor display with separate shells in a single occurrence."""

import hashlib
import math
import struct
from collections import Counter

from inventor_assembly import (IDENTITY, body_boxes, cache_links, compact_view, cross,
                               derived_records, dot, placed, record_payloads, require, sub, tag, unique)
from inventor_nested import BODY, FIELDS, LINK, PATH, POSE


ORIGIN = 0x80000001
GROUND = {1: 9, 2: 8, 3: 10}
PROJECTED = {72: 1, 79: 1, 86: 1, 114: 3, 121: 3, 128: 1, 135: 1}


def projections(native, report):
    """Only the seven unprojected references, never a missing placement."""
    decode = report["decode_report"]
    token, = {x["segment_token"] for x in native["am_dc_constraints"]}
    first = [f"inventor:assembly:constraint#{token}-{i} (kind 11 is a projected reference)"
             for i in list(PROJECTED)[:3]]
    warning = {"severity": "warning", "code": {"kind": "namespaced", "value": {
        "namespace": "inventor", "code": "assembly.constraint-projection-native",
        "kind": "feature_history_retained"}},
        "message": "7 assembly constraint(s) keep their native records; first: " + "; ".join(first)}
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
