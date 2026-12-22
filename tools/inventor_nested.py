"""Checked two-level Inventor display: one derived assembly and two parts."""

from collections import Counter
import math
import struct

from inventor_assembly import (IDENTITY, cache_links, compact_view, cross, derived_records, dot,
                               flat_references, record_payloads, require, tag, unique)


CHILDREN = tuple(f"1:{i}" for i in range(1, 14))
PATHS = ("1", *CHILDREN, "2", "3")
PATH = "553a6b21d31123656000f587346bfbb0"
BODY = "6d9773e2954febf4c69e309a2de03a4d"
POSE = "bc922723b04480c82c6d528fa117de79"
LINK = "fe32cdfdfc4349240b596b8ccc01f1ad"
IDENTITY_RECORD = "3b2b07cbd3116f656000f888cf29fbb0"


def placements(aux, meta, direct):
    """Meta stores local transforms. AmDc and the draws store world poses."""
    require(aux == bytes(17) and struct.unpack_from("<I", meta) == (17,))
    pos = 4
    result = {}
    for key in ("", *PATHS):
        path = tuple(map(int, key.split(":"))) if key else ()
        header = struct.pack("<II", len(path), 0)+struct.pack(f"<{len(path) or 1}I", *(path or (0,)))
        require(meta.startswith(header, pos))
        pos += len(header)
        matrix = struct.unpack_from("<16d", meta, pos)
        require(meta[pos+128:pos+152] == struct.pack("<6I", 0, 0, 0, 0, 2 if key else 1, 0))
        pos += 152
        if not path:
            require(matrix == IDENTITY)
            continue
        if len(path) == 1:
            require(matrix == direct[path[0]][2])
        else:
            axes = [matrix[i:i+3] for i in (0, 4, 8)]
            require(matrix[12:] == IDENTITY[12:] and all(abs(x) < 1e6 for x in matrix)
                    and all(abs(dot(a, a)-1) < 1e-8 for a in axes)
                    and abs(dot(cross(*axes[:2]), axes[2])-1) < 1e-8)
            parent = result["1"]
            matrix = tuple(sum(parent[4*i+k]*matrix[4*k+j] for k in range(4))
                           for i in range(4) for j in range(4))
        result[key] = matrix
    require(pos == len(meta))
    return result


# Each typed entry holds two identifiers, not necessarily duplicate copies.
# The same pairs occur together in the corresponding standalone document.
# The assembly's serialized references use the second; the saved part body
# records use the first. Never choose between external files using either.
FIELDS = ((17, 22), (22, 55), (23, 88), (36, 154), (37, 187), (24, 121), (42, 237))


def local_ids(values, cache):
    # Unlike a part, the group has no AmRx bodies. Its three AmRx GUIDs
    # and last AmDc GUID are distinct local UUIDs, not document links.
    require(len(set(values)) == 4)
    for value in values:
        require(len(value) == 16 and value[7] >> 4 == 4 and value[8] >> 6 == 2
                and all(value not in link for link in cache.values()))


def identifiers(data, records, tail, direct):
    labels = ["1", *(s for k in CHILDREN for s in (k, k+":1")), "2", "2:1", "3", "3:1", "3:1:1"]
    cache = cache_links(data, labels, nested=True)
    for key, link in cache.items():
        require(link[29] >> 4 == 4 and link[30] >> 6 == 2
                and link[219:237] == b"\x28"+bytes(16)+b"\x2a" and link[187:219] == bytes(32))
        for code, start in FIELDS:
            a, b = link[start:start+16], link[start+16:start+32]
            require(link[start-1] == code)
            if start in (22, 88, 121) or (key not in (None, "1") and start in (154, 237)):
                require(a != bytes(16) and b != bytes(16))
            if key not in (None, "1", "2", "3", "3:1") or start == 55:
                require(a == b)
    root = cache[None]
    require(len(tail) == 1744 and tail[369:391] == struct.pack("<4I", 0, 32, 23, 4)+b"\0\x0f\0\x10\0\x11")
    for (_, start), offset in zip(FIELDS, (0, 220, 253, 286, 319, 352, 419)):
        require(tail[390+offset:423+offset] == root[start-1:start+32])
    require(root[88:104] == cache["1"][88:104] == cache["1"][104:120]
            and cache["1"][154:186] == cache["1"][237:] == bytes(32)
            and cache["2:1"] == cache["3:1:1"])
    for k, raw in records.items():
        link = cache[str(k)]
        name = tag(direct[k][0])
        first = -289-len(name)
        require(raw[first+81:-208] == name)
        for delta, code in ((27, 19), (54, 28), (81, 30)):
            require(raw[first+delta-6:first+delta] == struct.pack("<BIB", code, 1, code))
        for (code, start), pos in zip(FIELDS, (first, -197, -170, -143, -116, -89, -62)):
            require(raw[pos-6:pos] == struct.pack("<BIB", code, 1, code)
                    and raw[pos:pos+16] == link[start+16:start+32])
    require(len({v[22:38] for v in cache.values()}) == 18)
    repeated = CHILDREN[2:10]
    require(all(cache[k] == cache[repeated[0]] and cache[k+":1"] == cache[repeated[0]+":1"]
                for k in repeated))
    return cache


def direct_poses(storage, native, cache):
    rx, read = record_payloads(storage, native, "am_rx")
    graphics, draw = record_payloads(storage, native, "am_graphics")
    placements = unique(native["assembly_placements"], "occurrence_id")
    counts = Counter(r["type_id"] for r in rx.values())
    require(counts[POSE] == counts[LINK] == 3)
    result = {}
    for k in (1, 2, 3):
        key = str(k)
        placement = placements[k]
        index = placement["record_ordinal"]
        row = graphics[index]
        require(placement["graphics_index"] == 8+k and index == 9+2*k
                and row["token"] == placement["segment_token"]
                and row["type_id"] == "a26371cad011b2d30008bfbb21eddc09")
        encoded = draw(row, 169 if k == 1 else 185)[15:-78]
        require(encoded[:4] == struct.pack("<HH", 0x8000, 0x70a2 if k == 1 else 0x7004))
        pose, body = rx[1+k], rx[6+k]
        require(pose["type_id"] == POSE and body["type_id"] == LINK)
        frame = read(pose, 214 if k == 1 else 226)
        prefix = struct.pack("<IHI", 0, 3*k+3, 0x80000007+k)
        if k == 1:
            prefix += struct.pack("<I", 515)
        flags = bytes(2) if k < 3 else b"\3\3"
        suffix = b"\2"+bytes(24)+flags+bytes(4)+struct.pack("<B5I", int(k == 3), 0, 0, k, 0, index-(k == 1))
        require(frame[:-124] == prefix+encoded and frame[-52:] == suffix
                and all(abs(x) < 1e6 for x in struct.unpack_from("<9d", frame, len(frame)-124)))
        data = read(body, 90 if k == 1 else 198)
        header = struct.pack("<IHHI", 0, 3*k+1, 512, k)+tag("AmRx")+struct.pack("<HI", 1, 0x8000000b+k)
        require(data[:30] == header)
        if k == 1:
            # The assembly owns no AmRx bodies. Do not infer the number
            # of child bodies from this list, or from the appearance list.
            require(data[78:] == struct.pack("<3I", 0x30000006, 0, 0))
            group_ids = struct.unpack_from("<16s16s16s", data, 30)
            box = None
        else:
            item = cache[key]
            require(data[30:78] == item[22:38]+item[154:170]+item[88:104]
                    and data[78:122] == struct.pack("<11I", 0x30000006, 1, 0, 0x30000002,
                                                    2, 0x30000002, 1, 1, 0x10000000, 2, 1)
                    and data[170:] == bytes(4)+tag("滑らか - 濃い海緑"))
            box = data[122:170]
        result[key] = encoded, box
    return result, group_ids


def direct_states(rows, read, native, root):
    instances = unique(native["assembly_occurrences"], "occurrence_id")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    identity = rows[14]
    require(identity["type_id"] == IDENTITY_RECORD
            and read(identity, 315)[-64:-16] == root[38:54]+root[170:186]+root[104:120])
    for k in (1, 2, 3):
        occurrence = instances[k]
        ordinal = occurrence["record_ordinal"]
        row, state = rows[ordinal], rows[7+k]
        require(row["type_id"] == "604d8790d011f8d10008cabc0663dc09"
                and state["type_id"] == "614d8790d011f8d10008cabc0663dc09"
                and occurrence["related_references"] == [0x80000008+k])
        data = read(row, 84)
        number, = struct.unpack_from("<H", data, 4)
        node = occurrence["node_index"]
        require(data[:30] == struct.pack("<IH6I", 0, number, 0, 512, 0x80000003, node, 0xffffffff, 0xffffffff)
                and data[30:66] == struct.pack("<9I", 0x30000002, 0, 6+k, 0x30000002, 1, 1,
                                               0, 0x80000008+k, 0x8000008d+k)
                and rows[140+k]["type_id"] == IDENTITY_RECORD
                and data[66:] == struct.pack("<HI", 512, k)+tag("DCx")+struct.pack("<H", 1))
        ground = grounds[7+k]
        label = rows[ground["next_reference"]-0x80000001]
        require(label["type_id"] == "2ba4482bd2115864600074b79b49ebb0"
                and read(label, 58) == struct.pack("<IH8I", 0, number+3, 0, 0, 0x80000008+k,
                                                   0, 0, 9+k, 0x30000002, 0)+bytes(20))
        require(ground["flags"] == 512 and read(state, 30) == struct.pack(
            "<IH6I", 0, number+2, ground["next_reference"], 512, 0x80000003, node+1, 3+k, 0x80000001+ordinal))


def bodies(rows, read, frames, cache, poses, group_ids):
    """One typed path record per placement, followed by its placed body records."""
    inventory = sorted(i for i, row in rows.items() if row["type_id"] in (PATH, BODY))
    require(len(inventory) == 32 and inventory == list(range(inventory[0], inventory[0]+32)))
    cursor = iter(inventory)
    sequence, = struct.unpack_from("<H", read(rows[inventory[0]], 142), 4)
    roster, prototypes = {}, {}
    for key in PATHS:
        path = tuple(map(int, key.split(":")))
        depth = len(path)
        fields = struct.pack(f"<4I{depth}I", 0x30000002, depth, depth, 0, *path)
        row = rows[next(cursor)]
        require(row["type_id"] == PATH)
        link = cache[key]
        if depth == 2:
            raw = read(row, 174)
            encoded = raw[30:130]
            require(encoded[:4] == struct.pack("<HH", 0x8000, 0x7000)
                    and math.dist(struct.unpack_from("<12d", encoded, 4), frames[key][:12]) < 1e-12)
            style = tag("既定")
        else:
            raw = read(row, 142 if key == "1" else 178)
            encoded, _ = poses[key]
            style = tag("" if key == "1" else "滑らか - 濃い海緑")
        prefix = fields+encoded
        require(raw[:-32] == struct.pack("<IH", 0, sequence)+prefix+bytes(4)+style)
        sequence += 1
        if key == "1":
            require(raw[-32:-16] == link[38:54])
            local_ids((*group_ids, raw[-16:]), cache)
            continue
        owner = link[22:38]+link[88:104]
        require(raw[-32:] == owner)
        boxes = {}
        for body in ((2, 26) if key == "1:1" else (2,)):
            row = rows[next(cursor)]
            require(row["type_id"] == BODY)
            data = read(row, 242 if depth == 2 else 230)
            require(data[:-104] == struct.pack("<IH", 0, sequence)+prefix+struct.pack("<II", 0x2000000, 0)
                    and data[-104:-72] == owner and data[-72:-64] == struct.pack("<II", body, body)
                    and data[-16:] == link[154:170])
            sequence += 1
            if depth == 1:
                require(data[-64:-16] == poses[key][1])
            require(prototypes.setdefault((owner, body), data[-104:]) == data[-104:])
            box = struct.unpack_from("<6d", data, len(data)-64)
            require(all(abs(x) < 1e6 for x in box) and all(box[i] < box[i+3] for i in range(3)))
            boxes[body] = struct.unpack("<6f", struct.pack("<6f", *box))
        roster[key] = boxes
    return roster


def assembly(storage, native, direct, data, aux, meta):
    require(set(direct) == {1, 2, 3} and flat_references(native, direct) == [1, 1, 1])
    constraints = native["am_dc_constraints"]
    require(len(constraints) == 6 and all(not c["suppressed"] and c["flags"] == 512
                                         and c["status"] == 0 and c["kind"] in (1, 2) for c in constraints))
    state, = native["ufrx"]
    require(state["representation"] is None and state["detail"] is None)
    compact_view(storage, native, nested=True)
    records, tail = derived_records(storage, native, nested=True)
    cache = identifiers(data, records, tail, direct)
    frames = placements(aux, meta, direct)
    poses, group_ids = direct_poses(storage, native, cache)
    rows, read = record_payloads(storage, native, "am_dc")
    direct_states(rows, read, native, cache[None])
    roster = bodies(rows, read, frames, cache, poses, group_ids)
    parts = {}
    for key in roster:
        name = "Part" if key in CHILDREN else direct[int(key)][0]
        parts[key] = (name, cache[key][22:38], frames[key], ())
    return parts, roster
