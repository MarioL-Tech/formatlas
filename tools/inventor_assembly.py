"""Read the Inventor DefaultScene mesh, never reconstruct linked parts."""

import bz2
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import subprocess
import zlib

MIB = 1024 * 1024
IDENTITY = (1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.)
WINDING_KEYS = (2, 3, 5, 7, 8)
ERROR = "Could not verify the saved Inventor assembly mesh. Export STEP instead."


def require(ok):
    if not ok:
        raise ValueError(ERROR)


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return tuple(a[i-2]*b[i-1] - a[i-1]*b[i-2] for i in range(3))


def sub(a, b):
    return tuple(x-y for x, y in zip(a, b))


def unique(rows, key):
    result = {row[key]: row for row in rows}
    require(len(result) == len(rows))
    return result


def check_report(doc, report, member_offset=None, factory=False):
    decode = report["decode_report"]
    primary = decode["identity"]["dialects"]["primary"]
    require(report["status"] == "ok" and report["refusal"] is None
            and doc["ir_version"] == "11" and doc["fragment"] is False
            and doc["source"]["identity"] == decode["identity"]
            and primary["dialect"] == "inventor:cfb3-rse31-meta8"
            and primary["declared"]["cfb_major_version"] == "3"
            and primary["admission"]["kind"] == "admitted"
            and doc["units"]["length"] == "millimeter")
    missing = []
    member = member_offset is not None
    unread = 0
    n = len(doc["native"]["inventor"]["ufrx_occurrences"])
    for loss in decode["losses"]:
        code = loss["code"]["value"]
        if (member or factory or not doc["model"]["occurrences"]) and loss["severity"] == "warning":
            if member and (code["namespace"], code["code"], code["kind"]) == (
                    "inventor", "assembly.occurrence-record-unread", "decode_diagnostic"):
                require(loss["message"] == (
                    f"Occurrence record {n} of {n+1} at offset {member_offset} does not match the known layout; "
                    f"the table read ends there and {n} occurrence(s) before it are kept: malformed container: "
                    "UFRxDoc occurrence block kind is 0x00000001, expected 0x00000000"))
                unread += 1
                continue
            if not member and (code["namespace"], code["code"], code.get("kind")) in (
                    ("inventor", "metadata.property-unmapped", "metadata_not_transferred"),
                    ("inventor", "assembly.constraint-path-native", "assembly_components_external")):
                require(not factory or code["code"] == "metadata.property-unmapped")
                continue
            if (code["namespace"], code["code"], code.get("kind")) == (
                    "decode", "record.undecoded", "decode_diagnostic"):
                match = re.fullmatch(
                    r"record inventor:assembly:instance#([1-9][0-9]{0,9}) given up: an assembly occurrence "
                    r"placement is not transferred: AmDc occurrence is missing or ambiguous; dropped=\[\]",
                    loss["message"])
                require(match)
                missing.append(int(match[1]))
                continue
        require(loss["severity"] == "warning" and code["namespace"] == "inventor"
                and code["code"] in ("rse.auxiliary-section-untyped", "rse.segment-pair-untyped",
                                     "assembly.component-external"))
    require(unread == int(member))
    # Account for the missing pattern seed and the separate family link.
    # The factory also has one unplaced BOM row, verified in AmRx.
    unresolved = [
        "Inventor UFRxDoc occurrence does not resolve to its file and assembly records",
        "Inventor external-reference occurrence count does not match its typed records",
        "Inventor assembly placement does not resolve to a finite occurrence",
        f"Inventor external references declare {n+1} occurrences, but the typed assembly table contains {n-1-factory}",
    ] if member or factory else []
    if factory:
        unresolved.append(unresolved[0])
    # CADIR v11 fails to round-trip design records even on these assemblies.
    # No design history or constraint is used to calculate a placement.
    for finding in report["check_report"]["findings"]:
        rule, message = finding["rule"], finding["message"]
        if rule == "inventor/validate.native-records" and message in unresolved:
            unresolved.remove(message)
            continue
        require((rule == "design.native-ref-does-not-resolve"
                 and re.fullmatch(r"native_ref \x60inventor:pmdc:(work-plane|feature-property)#[a-z0-9-]+\x60 does not resolve",
                                  message))
                or (rule == "inventor/validate.native-records" and message in (
                    'Inventor native namespace has missing arenas [] and unexpected arenas ["am_dc_constraints"]',
                    "Inventor assembly design scope does not match the typed assembly records")))
    require(not unresolved)
    return decode["coverage"], missing


def display_name(link):
    # Prefer the stored instance title over a possibly stale part name.
    name = re.sub(r"(?i)\.ipt:[0-9]+$", "", link["title"] or link["component_name"])
    require(0 < len(name) <= 128 and name.isprintable() and not set("/\\:").intersection(name))
    return name


def factory_table(rows, payload, table, data):
    """Verify the factory's three member records without opening its workbook."""
    origin = 0x80000001
    size, = struct.unpack_from("<I", data, 40)
    require(data[28:40] == struct.pack("<3I", 0, 0, 0x30000002)
            and size >= 512 and size % 512 == 0 and len(data) == size+76
            and data[52:60] == bytes.fromhex("d0cf11e0a1b11ae1"))
    parent, = struct.unpack_from("<I", data, 14)
    kind = "967e2826d411bd901000e2962dba09b5"
    root = rows[parent-origin]
    require(root["type_id"] == kind)
    header = payload(root, 93)
    require(header[46:64] == tag("Table")+bytes(4) and header[-1] == 0
            and struct.unpack_from("<II", header, 22) == (table["ordinal"]+origin, 0xffffffff)
            and struct.unpack_from("<4I", header, 64) == (0x30000002, 3, 5, 0))
    labels = set()
    for i, ref in enumerate(struct.unpack_from("<3I", header, 80), 1):
        row = rows[ref-origin]
        require(row["type_id"] == kind and 60 <= row["payload_len"] <= 512)
        member = payload(row, row["payload_len"])
        label = member[50:-13].decode("utf-16le")
        require(struct.unpack_from("<II", member, 22) == (table["ordinal"]+origin, i)
                and label.startswith("Member = ") and label.isprintable()
                and member[46:-13] == tag(label)
                and member[-13:] == struct.pack("<IIIB", parent, 0x30000002, 0, int(i == 3)))
        labels.add(label)
    require(len(labels) == 3 and sum(r["type_id"] == kind for r in rows.values()) == 4)


def pattern_states(rows, payload, member_id, count, factory=False):
    """Read the actual ordered pattern, not the order of the file links."""
    require(2 <= count <= 4)
    origin = 0x80000001
    table, = (r for r in rows.values() if r["type_id"] == "8a1c2d18d411fe456000b0b3aedafbb0")
    data = payload(table, table["payload_len"])
    # This DCx refers to an embedded member table, not a placed part.
    # Don't open the nested compound file or interpret its workbook.
    if factory:
        factory_table(rows, payload, table, data)
    else:
        size, = struct.unpack_from("<I", data, 52)
        require(data[28:44] == struct.pack("<II6sH", member_id, 3, "DCx".encode("utf-16le"), 1)
                and size >= 512 and size % 512 == 0 and len(data) == size+88
                and data[64:72] == bytes.fromhex("d0cf11e0a1b11ae1"))
    pattern, = (r for r in rows.values() if r["type_id"] == "bbed39d7d411ca646000afb4129487b0")
    elements = {i: r for i, r in rows.items() if r["type_id"] == "c1219e88d411ae3b6000ef830e73fcb0"}
    p = payload(pattern, 98+4*count)
    marker = 0x30000002
    flags, owner = struct.unpack_from("<II", p, 10)
    seed, = struct.unpack_from("<I", p, 54)
    require(len(elements) == count and flags == 0x08200200
            and rows[owner-origin]["type_id"] == "634d8790d011f8d10008cabc0663dc09"
            and struct.unpack_from("<4I", p, 38) == (marker, 1, 1, 0)
            and struct.unpack_from("<II", p, 58) == (marker, count)
            and struct.unpack_from("<5I", p, 74+4*count) == (count, marker, 0, 1, 0))
    result = []
    for i, ref in enumerate(struct.unpack_from(f"<{count}I", p, 74), 1):
        elem = payload(elements.pop(ref-origin), 46)
        ground, parent = struct.unpack_from("<II", elem, 30)
        require(elem[:4] == bytes(4) and struct.unpack_from("<6I", elem, 6) == (i, 0, marker, 1, 1, 0)
                and parent == origin+pattern["ordinal"] and struct.unpack_from("<II", elem, 38) == (marker, 0))
        result.append(ground-origin)
    require(result[0] == seed-origin and len(set(result)) == count)
    return result


def directional(native):
    joints = native.get("am_dc_constraints", [])
    return len(joints) == 1 and joints[0].get("kind") == 3


def record_payloads(storage, native, kind):
    meta, = (m for m in native["segment_meta"] if m["kind"] == kind)
    token = meta["token"]
    require(re.fullmatch("[a-z0-9]{26}", token))
    bulk, = (b for b in native["segment_bulk"] if b["token"] == token)
    require(bulk["record_state"] == "framed" and 0 < bulk["expanded_len"] <= 4*MIB)
    raw = storage.openstream(["RSeStorage", "B"+token]).read()
    require(raw[16:18] == b"\x04\x01")
    decoder = zlib.decompressobj()
    try:
        data = decoder.decompress(raw[18:], bulk["expanded_len"]+1)
    except zlib.error as exc:
        raise ValueError(ERROR) from exc
    require(decoder.eof and not decoder.unused_data and len(data) == bulk["expanded_len"]
            and hashlib.sha256(data).hexdigest() == bulk["expanded_sha256"])
    rows = unique([r for r in native["rse_records"] if r["token"] == token], "ordinal")
    require(len(rows) == bulk["record_count"])
    if kind == "design_view":
        # Account for the whole arena, not just projected visibility records.
        require(meta["version"] == 8 and meta["block_count"] == len(rows) and len(rows) in (4, 6, 30, 32))
        pos = 0
        for i in range(len(rows)):
            row = rows[i]
            require(row["payload_offset"] == pos+4 and 0 < row["payload_len"] <= 119
                    and struct.unpack_from("<I", data, pos) == (0x100+row["type_index"],))
            pos += 4+row["payload_len"]
            require(data[pos:pos+5] == struct.pack("<IB", row["payload_len"], 0))
            pos += 5
        require(data[pos:] == bytes.fromhex("ffffffff01000100000000000000"))

    def payload(row, size):
        start = row["payload_offset"]
        require(row["payload_len"] == size and 4 <= start <= len(data)-size)
        value = data[start:start+size]
        require(hashlib.sha256(value).hexdigest() == row["payload_sha256"])
        return value

    return rows, payload


def insert_states(storage, native, member_id=None, *, factory=False):
    """Verify the unprojected DCx identities in the original AmDc stream."""
    rows, payload = record_payloads(storage, native, "am_dc")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    expected = {}
    named = directional(native)
    if named or member_id is not None:
        roster = unique(native["ufrx_occurrences"], "occurrence_id")
    if member_id is not None:
        pattern = pattern_states(rows, payload, member_id, len(grounds)-1, factory)
        base, = grounds.keys()-set(pattern)
        require(grounds[base]["flags"] == 0x2000200
                and all(grounds[i]["flags"] == 0x4000200 for i in pattern))
        typed = unique(native["assembly_occurrences"], "record_ordinal")
    elif named:
        # A direction pair only mentions two parts. Require all the original
        # DCx, name and state links, cross-checked against the file roster.
        require(2 <= len(grounds) == len(roster) <= 64)
        expected = {min(grounds)+x["ordinal"]: key for key, x in roster.items()}
        require(expected.keys() == grounds.keys())
    else:
        for joint in native["am_dc_constraints"]:
            for side in joint["sides"]:
                key, = side["path"]
                expected[side["occurrence_ordinal"]] = key
        require(expected.keys() == grounds.keys())
    identities = {}
    children = set()
    for ordinal, row in rows.items():
        untyped = row["type_id"] == "a9efdc06d2113e2200000f9800000000"
        if not untyped and row["type_id"] != "604d8790d011f8d10008cabc0663dc09":
            continue
        require(untyped or member_id is not None)
        b = payload(row, 84)
        header, hid, nxt, flags, owner, node, s0, s1 = struct.unpack_from("<IHIIIIii", b)
        require((header, nxt, flags, s0, s1) == (0, 0, 0x200, -1, -1)
                and b[30:38] == struct.pack("<II", 0x30000002, 0)
                and b[42:58] == struct.pack("<4I", 0x30000002, 1, 2 if member_id and untyped else 1, 0)
                and b[72:] == struct.pack("<I6sH", 3, "DCx".encode("utf-16le"), 1))
        ground, child, mode, key = struct.unpack_from("<IIHI", b, 58)
        gi = ground-0x80000001
        token = row["token"]
        require(mode == 512 and gi not in identities and grounds[gi]["segment_token"] == token
                and rows[owner-0x80000001]["type_id"] == "634d8790d011f8d10008cabc0663dc09"
                and child not in children and rows[child-0x80000001]["type_id"] == "3b2b07cbd3116f656000f888cf29fbb0"
                and rows[gi]["type_id"] == "614d8790d011f8d10008cabc0663dc09")
        children.add(child)
        identities[gi] = key
        if named or member_id is not None:
            require(named or untyped == (gi == pattern[0]))
            label = rows[grounds[gi]["next_reference"]-0x80000001]
            link = roster[key]
            # Only the last factory element has a blank title. Its links
            # and header still identify it independently of the dense key.
            title = tag("") if factory and gi == pattern[-1] else tag(f'{display_name(link)}:{link["header_value"]}')
            name = payload(label, 38+len(title)+16)
            require(label["type_id"] == "2ba4482bd2115864600074b79b49ebb0"
                    and struct.unpack_from("<5I", name, 6) == (0, 0, ground, 0, 0)
                    and name[38:] == title+bytes(16))
            if not untyped:
                item = typed.pop(ordinal)
                require(item["occurrence_id"] == key and item["related_references"] == [ground]
                        and item["segment_token"] == token)
        # The final reference points back to this identity. The preceding
        # word is not the occurrence ID (e.g. 5 instead of 6).
        state = payload(rows[gi], 34)
        require(state[:26] == struct.pack("<IH5I", 0, hid+2, grounds[gi]["next_reference"],
                                          grounds[gi]["flags"], owner, node+1, 0xffffffff)
                and state[30:] == struct.pack("<I", 0x80000001+ordinal))
    if member_id is not None:
        require(not typed and identities.keys() == grounds.keys())
        return [identities[base], *(identities[i] for i in pattern)]
    require(identities == expected)


def insert_chain(native, placements):
    """Recover identities from direct AmDc insert paths, not occurrence order.

    The stored transforms are witnesses, not a constraint solution. Support
    only a connected chain of opposed, equal-radius, zero-offset XY rims.
    """
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    constraints = native["am_dc_constraints"]
    require(2 <= len(placements) <= 64 and len(constraints) == len(placements)-1
            and len(grounds) == len(placements)
            and sum(g["flags"] == 0x2000200 for g in grounds.values()) == 1)
    owners = {}
    neighbors = {key: set() for key in placements}
    rims = {key: [] for key in placements}
    for joint in constraints:
        offset, = joint["holders"]
        require(joint["kind"] == 5 and joint["flags"] == 0x1c00200
                and joint["suppressed"] is False and joint["status"] == joint["bits"] == 0
                and offset["role"] == 3 and offset["value"] == offset["nominal"] == 0)
        pair = []
        for side in joint["sides"]:
            key, = side["path"]
            ordinal = side["occurrence_ordinal"]
            require(0 <= ordinal < 0x7fffffff and grounds[ordinal]["segment_token"] == joint["segment_token"]
                    and side["occurrence_reference"] == 0x80000001+ordinal
                    and owners.setdefault(ordinal, key) == key and len(rims[key]) < 2)
            circle = side["geometry"]
            centre, axis, radius = circle["centre"], circle["normal"], circle["radius"]
            require(circle["kind"] == "circle" and len(centre) == 3 and 1e-4 < radius < 1e5
                    and axis in ([0, 0, 1], [0, 0, -1])
                    and (centre, radius) not in rims[key])
            rims[key].append((centre, radius))
            point = placed(centre + axis, placements[key])
            pair.append((key, point[:3], point[3:], radius))
        (a, p, u, r), (b, q, v, s) = pair
        require(a != b and b not in neighbors[a] and r == s
                and math.dist(p, q) < 1e-8 and dot(u, v) < -1+1e-8)
        neighbors[a].add(b)
        neighbors[b].add(a)
    pending = [next(iter(placements))]
    seen = set()
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(neighbors[key])
    require(seen == set(owners.values()) == placements.keys())
    return rims


def checked_matrix(placement):
    matrix = placement["transform"]
    require(placement["state"] == 1 and placement["graphics_state"] == 7 and placement["branch"] == 0
            and len(matrix) == 4 and all(len(row) == 4 for row in matrix)
            and matrix[3] == [0, 0, 0, 1])
    axes = [r[:3] for r in matrix[:3]]
    require(all(abs(dot(a, a)-1) < 1e-8 for a in axes)
            and abs(dot(cross(*axes[:2]), axes[2])-1) < 1e-8
            and all(abs(r[3]) < 1e6 for r in matrix))
    return tuple(x for row in matrix for x in row)


def check_directions(native, matrices):
    joint, = native["am_dc_constraints"]
    holder, = joint["holders"]
    require(joint["flags"] == 0x1000200 and joint["suppressed"] is False
            and joint["status"] == joint["bits"] == 0
            and holder["role"] == 4 and holder["nominal"] == holder["value"] == 0)
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    base, = (i for i, g in grounds.items() if g["flags"] == 0x2000200)
    require(base == min(grounds))
    ids = {base+x["ordinal"]: x["occurrence_id"] for x in native["ufrx_occurrences"]}
    require(matrices[ids[base]] == IDENTITY)
    axes = {}
    for side in joint["sides"]:
        ordinal = side["occurrence_ordinal"]
        key, = side["path"]
        axis = side["geometry"]["direction"]
        require(ordinal not in axes and ids[ordinal] == key
                and side["occurrence_reference"] == 0x80000001+ordinal
                and grounds[ordinal]["segment_token"] == joint["segment_token"]
                and side["geometry"]["kind"] == "direction"
                and len(axis) == 3 and abs(math.hypot(*axis)-1) < 1e-8)
        axes[ordinal] = placed([0, 0, 0]+axis, matrices[key])[3:]
    first, second = axes.values()
    require(base in axes and math.dist(first, second) < 1e-8)


def insert_parts(native, references, links, placements, missing):
    # Some copied gears share a document ID. Require distinct reference
    # and database IDs and never resolve them by a name or path.
    require(len(references) == len(links) == len(missing)
            and len(unique(references.values(), "database_id")) == len(references)
            and set(missing) == placements.keys())
    matrices = {key: checked_matrix(value) for key, value in placements.items()}
    if directional(native):
        require(2 <= len(links) <= 64 and len(unique(references.values(), "document_id")) == len(links)
                and all(x["header_value"] == 1 and x["title"] is None for x in links.values()))
        check_directions(native, matrices)
        rims = {key: () for key in matrices}
    else:
        rims = insert_chain(native, matrices)
    # Cross-check the joined IDs against the independently numbered
    # graphics roster. Never assign a transform merely by list position.
    first = min(p["graphics_index"] for p in placements.values())
    parts = {}
    for i, link in enumerate(links.values()):
        key = link["occurrence_id"]
        ref = references[link["reference_id"]]
        basename = ref["path"].replace("\\", "/").rsplit("/", 1)[-1]
        require(key not in parts and 0 < key <= 0xffffffff and ref["reference_id"] > 0
                and link["ordinal"] == ref["ordinal"] == i and link["occurrence_key"] == i+1
                and placements[key]["graphics_index"] == first+i
                and ref["occurrence_count"] == 1 and ref["state"] == [0, 0] and ref["flags"] == 1
                and basename.casefold() == link["component_name"].casefold()+".ipt" and not ref["state_groups"]
                and ref["document_id"] == link["prototype_document_id"])
        parts[key] = (display_name(link), ref["reference_id"], matrices[key], rims[key])
    return parts


def family_records(data, state, links, extra):
    off = len(data)-state["tail_len"]
    start = off-sum(link["record_len"] for link in links)
    require(4 <= start < off < len(data) and state["section_versions"][3] == 21
            and struct.unpack_from("<I", data, start-4) == (len(links)+extra,))
    records = {}
    for link in links:
        end = start+link["record_len"]
        require(start+20 <= end <= off and struct.unpack_from("<5I", data, start) == (
            0, link["reference_id"], link["occurrence_id"], link["occurrence_key"], link["header_value"])
            and hashlib.sha256(data[start:end]).hexdigest() == link["record_sha256"])
        records[link["occurrence_id"]] = data[start:end]
        start = end
    require(len(records) == len(links) and hashlib.sha256(data[off:]).hexdigest() == state["tail_sha256"])
    return off, records


def family_properties(data, active, inactive):
    """Read only the two known short UFRx property lists."""
    require(data[20:31] == bytes(8)+b"\1\0\0")
    pos = 31
    values = {}
    for present, tags in ((1, active), (0, inactive)):
        require(struct.unpack_from("<II", data, pos) == (len(tags), len(tags)))
        pos += 8
        for field in tags:
            require(struct.unpack_from("<BBIB", data, pos) == (present, field, 1, field))
            pos += 7
            width = {25: 4, 29: 1}.get(field, 16)
            if field == 30:
                length, = struct.unpack_from("<I", data, pos)
                require(length <= 128)
                width = 4+2*length
            value = data[pos:pos+width]
            if present:
                values[field] = value
            elif field == 32 and 32 in values:
                require(values[32] == value)
            pos += width
            require(data[pos:pos+4] == bytes(4))
            pos += 4
    return values, pos


def member_record(data, state, links, reference):
    """Reconcile the one final, non-graphics UFRx block of a family member."""
    off, _ = family_records(data, state, links, 1)
    tail = data[off:]
    require(struct.unpack_from("<5I", tail) == (1, reference, reference, 7, 2))
    # Two present properties, then only inactive attributes. In particular
    # there is no placed part name or prototype ID in the final row.
    values, pos = family_properties(tail, (32, 25), (18, 34, 31, 32, 17, 19, 28, 30, 22, 23, 36, 37, 24, 42, 43))
    require(values[25] == struct.pack("<I", 1) and values[32] != bytes(16))
    # Empty settings and trailer, then the saved member title.
    filename = state["original_file_name"].replace("\\", "/").rsplit("/", 1)[-1]
    require(filename.lower().endswith(".iam") and 4 < len(filename) <= 132
            and tail.startswith(bytes(15)+tag(filename[:-4]), pos))
    return off


def radial_members(storage, native):
    """Require one grounded base and a complete circular pattern of one part."""
    links = native["ufrx_occurrences"]
    refs = native["external_references"]
    require(3 <= len(links) <= 5 and len(native["assembly_groundings"]) == len(links)
            and len(refs) == 4 and not native.get("am_dc_constraints")
            and all(not r["state_groups"] for r in refs)
            and len(unique(refs, "database_id")) == len(unique(refs, "document_id")) == 4)
    database, = native["databases"]
    table, = (r for r in refs if r["state"] == [8192, 0])
    require(table["reference_id"] > 0 and table["document_id"] == database["database_id"]
            and table["path"].lower().endswith(".iam")
            and table["flags"] == table["occurrence_count"] == 1)
    member_id = table["reference_id"]
    state, = native["ufrx"]
    offset = member_record(storage.openstream("UFRxDoc").read(), state, links, member_id)
    keys = insert_states(storage, native, member_id)
    roster = unique(links, "occurrence_id")
    require(len(keys) == len(set(keys)) == len(links) and member_id not in keys)
    parts = unique([r for r in refs if r != table], "flags")
    # One dormant part reference has no occurrence in the UFRx table,
    # AmDc pattern, grounding records, placements or display.
    require(parts.keys() == {1, 16, 33} and parts[16]["occurrence_count"] == 1
            and all(r["state"] == [0, 0] and r["path"].lower().endswith(".ipt") for r in parts.values()))
    check_pattern_links(keys, roster, parts)
    return offset, keys


def check_pattern_links(keys, roster, parts):
    for i, key in enumerate(keys):
        link = roster[key]
        ref = parts[1 if i else 33]
        require(0 < key <= 0xffffffff and link["occurrence_key"] == i+1
                and link["header_value"] == max(1, i) and link["reference_id"] == ref["reference_id"]
                and link["prototype_document_id"] == ref["document_id"]
                and link["title"] is None and ref["path"].replace("\\", "/").rsplit("/", 1)[-1].casefold()
                == link["component_name"].casefold()+".ipt")


def factory_bom(rows, payload, source, keys, title, uid, number):
    """Reconcile both the detailed and grouped AmRx variant lists."""
    require(uid != bytes(16) and len(number) > 4 and number[4:].decode("utf-16le").isprintable())
    marker = 0x30000002
    groups = unique([r for r in rows.values() if r["type_id"] == "f787474c88448c866f1f888bdd758327"], "payload_len")
    require(set(groups) == {40, 48})
    used = set()

    def read(ref, kind):
        row = rows[ref-1]
        require(row["type_id"] == kind and ref not in used and row["payload_len"] <= 512)
        used.add(ref)
        return payload(row, row["payload_len"])

    names = []
    for size, count, capacity, mode, kind in (
            (48, 4, 5, 2, "46dbb908f94f1c9fdd5f53af35a056d4"),
            (40, 2, 4, 1, "74428948984a0884c9b51190cb8bdc71")):
        group = payload(groups[size], size)
        require(sum(r["type_id"] == kind for r in rows.values()) == count
                and struct.unpack_from("<4I", group, 8) == (marker, count, capacity, 0)
                and group[-8:] == struct.pack("<II", marker, 0))
        pins, *variants = struct.unpack_from(f"<{count}I", group, 24)
        pin_list = read(pins, kind)
        require(struct.unpack_from("<4I", pin_list) == (marker, 4, capacity, 0))
        for key, ref in zip(keys[1:], struct.unpack_from("<4I", pin_list, 16), strict=True):
            require(read(ref, "c59d0da2b049ba0c51365b90ff36783f") == struct.pack("<6I", marker, 1, mode, 0, key, 0))
        labels = set()
        for variant in variants:
            data = read(variant, kind)
            n = 1 if mode == 2 else 3
            require(struct.unpack_from("<4I", data) == (marker, n, n, 0)
                    and data[16+4*n:].startswith(number))
            if mode == 2:
                require(len(data) == 81+len(number) and data[-49:-33] == uid
                        and data[-18:] == struct.pack("<I", source)+tag("BOMx")+b"\1\0")
            for ref in struct.unpack_from(f"<{n}I", data, 16):
                body = read(ref, "ca674172ce4c8386999d86af4bd2eaac")
                name = body[28:].decode("utf-16le")
                require(struct.unpack_from("<6I", body) == (marker, 1, mode, 0, keys[0], 0)
                        and body[24:] == tag(name) and name and name.isprintable())
                labels.add(name)
        names.append(labels)
    require(len(names[0]) == 3 and names[0] == names[1] and title in names[0])


def radial_factory(storage, native):
    links = native["ufrx_occurrences"]
    parts = unique(native["external_references"], "flags")
    require(len(links) == 6 and parts.keys() == {1, 17, 33} and not native.get("am_dc_constraints")
            and len(unique(parts.values(), "database_id")) == len(unique(parts.values(), "document_id")) == 3
            and all(r["state"] == [0, 0] and not r["state_groups"]
                    and r["path"].lower().endswith(".ipt") for r in parts.values()))
    link, = (x for x in links if x["reference_id"] == parts[17]["reference_id"])
    source = link["occurrence_id"]
    require(0 < source <= 0xffffffff and parts[17]["occurrence_count"] == 2
            and link["prototype_document_id"] == parts[17]["document_id"]
            and link["header_value"] == 1 and link["occurrence_key"] == 5
            and not link.get("component_name") and not link["title"])
    keys = insert_states(storage, native, source, factory=True)
    roster = unique(links, "occurrence_id")
    require(len(keys) == 5 and set(keys) == roster.keys()-{source})
    check_pattern_links(keys, roster, parts)
    state, = native["ufrx"]
    _, records = family_records(storage.openstream("UFRxDoc").read(), state, links, 0)
    data = records[source]
    values, end = family_properties(data, (28, 29, 30, 3), (18, 31, 19, 28, 30, 32, 34, 17, 22, 23, 36, 37, 24, 42, 43))
    require(values[3].hex() == link["prototype_document_id"] and values[29] == b"\0"
            and data[end:] == bytes(8)+struct.pack("<I", keys[0])+bytes(3)
            and all(records[key].endswith(bytes(11)) for key in keys))
    rows, payload = record_payloads(storage, native, "am_rx")
    factory_bom(rows, payload, source, keys, display_name(roster[keys[0]]), values[28], values[30])
    return source, keys


def check_rotation(matrices):
    # Verify the recorded rigid frames. Never generate a missing copy.
    angle = -math.tau/len(matrices)
    c, s = math.cos(angle), math.sin(angle)
    cx, cy = (sum(m[j] for m in matrices)/len(matrices) for j in (3, 7))
    require(math.hypot(matrices[0][3]-cx, matrices[0][7]-cy) > 1e-5)
    for a, b in zip(matrices, matrices[1:]+matrices[:1]):
        require(math.dist(a[8:12], (0, 0, -1, 0)) < 1e-8)
        for j in range(4):
            u, v = (cx, cy) if j == 3 else (0, 0)
            x, y = a[j]-u, a[j+4]-v
            require(math.hypot(c*x-s*y+u-b[j], s*x+c*y+v-b[j+4]) < 1e-8)


def occurrences(doc, report, member_offset=None, keys=(), source_id=None, *,
                planar=False, mirrored=False, nested=False, split=False, contact=False, paired=False):
    """Match the UFRx roster to the AmDc and AmGraphics records."""
    factory = source_id is not None
    require(int(bool(keys)) == int(member_offset is not None)+int(factory))
    coverage, missing = check_report(doc, report, member_offset, factory)
    model, native = doc["model"], doc["native"]["inventor"]
    state, = native["ufrx"]
    view, = native["design_view_representations"]
    total = len(native["ufrx_occurrences"])
    n = total-int(factory)
    transferred = len(model["occurrences"])
    default = "既定" if planar or mirrored or nested or split else "Default"
    require(not (nested or split) or (not keys and n == transferred == 3))
    require(not planar or (not keys and n == transferred == 4))
    require(not mirrored or (not keys and n == transferred == 13))
    require(not contact or (not keys and n == transferred == 6 and default == "Default"))
    require(not paired or (not keys and n == transferred == 42 and default == "Default"))
    require(1 <= n <= 256 and state["schema"] == 12 and state["occurrence_count"] == total
            and state["model_state_count"] == 0
            and state["embedded_reference_count"] == len(native["embedded_references"]) == int(mirrored)
            and view["name"] == default and (state["legacy_active_design_view"] == default
                or (keys and state["legacy_active_design_view"] == "Master"))
            and not any(level["members"] for level in state.get("levels_of_detail", []))
            and not any(native[k] for k in ("assembly_record_issues", "structural_issues",
                                           "design_view_visibility", "ufrx_model_states"))
            and coverage["ufrx_occurrences"] == total and coverage["assembly_placements"] == n
            and coverage["assembly_occurrences"] == coverage["assembly_occurrences_transferred"] == transferred
            and len(native["assembly_groundings"]) == n
            and (keys or contact or paired or all(x["flags"] in (512, 0x3000200 if planar else 0x1000200 if split else 0x2000200)
                             for x in native["assembly_groundings"])))
    definitions = unique(model["product_definitions"], "id")
    root = definitions.pop("inventor:document:product#root")
    order = root["occurrences"]
    if mirrored or paired:
        # The root is in numeric order, the transferred table sorted by ID.
        require(order == [f"inventor:assembly:instance#{k}" for k in range(1, n+1)])
        order = sorted(order)
    require(root["storage"]["kind"] == "file" and not root["bodies"] and not root["instance_bodies"]
            and order == [o["id"] for o in model["occurrences"]])
    references = unique(native["external_references"], "reference_id")
    require(len(references) == state["reference_count"] == coverage["external_references"])
    links = unique(native["ufrx_occurrences"], "id")
    if factory:
        # Exclude only the proven BOM row, not another occurrence with the
        # same dense key. It must not have a placement or a render node.
        links = {i: x for i, x in links.items() if x["occurrence_id"] != source_id}
        require(missing.count(source_id) == 1)
        missing.remove(source_id)
    placements = unique(native["assembly_placements"], "occurrence_id")
    instances = unique(native["assembly_occurrences"], "occurrence_id")
    require(len(links) == len(placements) == n and len(instances) == transferred)
    counts = Counter(x["reference_id"] for x in links.values())
    if keys:
        require(transferred == n-1 and missing == [keys[1]] and len(counts) == 2
                and instances.keys() == set(keys)-set(missing) and placements.keys() == set(keys))
        references = {i: references[i] for i in counts}
        check_rotation([checked_matrix(placements[k]) for k in keys[1:]])
        require(checked_matrix(placements[keys[0]]) == IDENTITY)
    require(set(counts) == references.keys())
    if not transferred:
        require(not definitions)
        return insert_parts(native, references, links, placements, missing)
    require(transferred+bool(keys) == n and len(references) == len(definitions))
    result = {}
    for item in model["occurrences"]:
        link = links[item["native_ref"]]
        key = link["occurrence_id"]
        ref = references[link["reference_id"]]
        part = definitions[item["prototype"]]
        storage = part["storage"]
        require(0 < key <= 0xffffffff and key not in result and item["id"] == f"inventor:assembly:instance#{key}"
                and not item["overrides"] and "suppressed" not in item and "visible" not in item
                and instances[key]["flags"] == 512 and instances[key]["state"] == [-1, -1]
                and item["prototype"] == f'inventor:assembly:document#{ref["ordinal"]}'
                and storage["kind"] == "external"
                and storage["path"].lower().endswith(".iam" if nested and key == 1 else ".ipt")
                and not part["occurrences"] and not part["bodies"] and not part["instance_bodies"]
                and storage["document_id"] == ref["document_id"] == link["prototype_document_id"]
                and ref["occurrence_count"] == counts[link["reference_id"]])
        placement = placements[key]
        matrix = checked_matrix(placement)
        require(item["transform"] == [r[:3] + [10*r[3]] for r in placement["transform"][:3]])
        result[key] = (display_name(link), item["prototype"], matrix, ())
    if keys:
        seed = keys[1]
        link, = (x for x in links.values() if x["occurrence_id"] == seed)
        name, prototype, _, _ = result[keys[2]]
        require(display_name(link) == name and prototype != result[keys[0]][1]
                and all(result[k][:2] == (name, prototype) for k in keys[2:]))
        result[seed] = (name, prototype, checked_matrix(placements[seed]), ())
    return result


def streams(data, names, limit, *, optional_texture=False):
    decoder = bz2.BZ2Decompressor()
    raw = decoder.decompress(data, limit + 1)
    require(decoder.eof and not decoder.unused_data and len(raw) <= limit)
    offset = 0
    values = []
    if optional_texture:
        # A compact scene can start with one embedded material frame.
        # Never retry malformed texture data as an untextured scene.
        first = names[0].encode("utf-16le")
        if raw.startswith(struct.pack("<I", len(first))+first):
            values.append(None)
        else:
            names = (None, *names)
    for name in names:
        if name is None:
            # Embedded DDS key, never a filesystem path. Keep only the key
            # for the render-list join; do not decode texture data.
            size, = struct.unpack_from("<I", raw, offset)
            require(0 < size <= 512 and size % 2 == 0)
            texture = raw[offset+4:offset+4+size].decode("utf-16le")
            require(re.fullmatch(r"[a-zA-Z0-9_~]+_dds", texture))
            offset += 4+size
            length, = struct.unpack_from("<Q", raw, offset)
            offset += 8
            require(128 <= length <= MIB and raw.startswith(b"DDS |\0\0\0", offset))
            offset += length
            values.append(texture)
            continue
        encoded = name.encode("utf-16le")
        require(raw.startswith(struct.pack("<I", len(encoded)) + encoded, offset))
        offset += 4 + len(encoded)
        length, = struct.unpack_from("<Q", raw, offset)
        offset += 8
        require(0 < length <= len(raw)-offset)
        values.append(raw[offset:offset+length])
        offset += length
    require(offset == len(raw))
    return values


def metadata(aux, meta, parts, pattern=(), *, contact=False, pairs=None):
    count, = struct.unpack_from("<I", meta)
    require(count == len(parts)+1 and aux == bytes(count))
    # Pattern members carry two extra words. The cache roster starts
    # with the seed; the render list starts with the grounded part.
    stride, rem = divmod(len(meta)-4-8*len(pairs or pattern), count)
    require(not rem and stride in ((180,) if contact or pairs else (164, 172)))
    ids = []
    off = 4
    for i in range(count):
        level, parent, key, *matrix = struct.unpack_from("<3I16d", meta, off)
        end = off+stride
        suffix = bytes(16) + bytes([level+1]) + bytes(stride-157)
        if pairs and key in pairs:
            end += 8
            suffix = struct.pack("<8I16x", 2, 0, *pairs[key], 0, 0, 4, 0)
        elif key in pattern:
            end += 8
            suffix = struct.pack("<8I", 2, 0, 319, pattern.index(key)+1,
                                 0, 0, 4 if stride == 172 else 6, 0) + bytes(stride-164)
        require(parent == 0 and level == int(i != 0)
                and meta[off+140:end] == suffix)
        off = end
        if not i:
            require(key == 0 and tuple(matrix) == IDENTITY)
        else:
            require(tuple(matrix) == parts[key][2])
            ids.append(key)
    require(off == len(meta) and set(ids) == parts.keys())
    if pattern:
        base, = parts.keys()-set(pattern)
        require(ids == [pattern[0], base, *pattern[1:]])
        ids = [base, *pattern]
    if pairs:
        require(not pattern and ids == list(range(1, 43)))
        # The render list has its own order. Read the actual occurrence
        # keys at the node boundaries rather than sorting the occurrences.
        return ids, True
    if contact:
        require(not pattern and ids == [1, 2, 3, 4, 5, 6])
        # Render order is independent of the Meta placement order.
        return [1, 4, 5, 2, 6, 3], True
    return ids, stride == 172

def tag(name):
    return struct.pack("<I", len(name)) + name.encode("utf-16le")


def compact_view(storage, native, *, planar=False, mirrored=False, nested=False, split=False, contact=False,
                 paired=False, winding=False, single=False):
    """One Default view, camera, checked settings and optionally per-part appearances."""
    view, = native["design_view_representations"]
    state, = native["ufrx"]
    default = "既定" if planar or mirrored or nested or split else "Default"
    count = 15 if mirrored else 3 if nested or split else 2
    members = list(range(0x80000003, 0x80000003+count))
    require(state["legacy_active_design_view"] == view["name"] == default
            and not state.get("levels_of_detail") and not native["design_view_visibility"]
            and view["record_ordinal"] == 1 and view["member_references"] == members)
    rows, payload = record_payloads(storage, native, "design_view")
    require(rows.keys() == set(range(30 if mirrored else 32 if nested else 6 if split else 4))
            and rows[0]["token"] == view["segment_token"])
    for i, kind in enumerate(("eac28f32d144c53ef05abeb87d4aabca", "41a2c29dd211cc99a0002aa976d456c9",
                              "21368208d211c6b7a0003ba976d456c9", "2e1ea3ebd2113ae86000f09af1bc87b0")):
        require(rows[i]["type_id"] == kind)
    root = struct.pack("<IH5I", 0, 1, 0x30000002, 1, 1, 0, 0x80000002)+tag(default)
    first = 5 if mirrored or nested else 2
    selected = struct.pack("<IH", 0, first)+tag(default)
    selected += struct.pack(f"<4I{count}I", 0x30000002, count, 19 if mirrored else count, 0, *members)
    selected += bytes.fromhex("0015000011040200003000000000" if default == "既定" else "0035000009040200003000000000")
    if nested or split or contact or paired or winding or single:
        require(view["suffix_len"] == 14 and view["suffix_sha256"] == hashlib.sha256(selected[-14:]).hexdigest())
    require(payload(rows[0], len(root)) == root and payload(rows[1], len(selected)) == selected)
    camera = payload(rows[2], 119)
    require(camera[:6] == struct.pack("<IH", 0, first+1) and camera[-1] == 1
            and all(math.isfinite(x) for x in struct.unpack_from("<14d", camera, 6)))
    size = rows[3]["payload_len"]
    if single:
        # Do not interpret the settings as visibility. The complete member
        # list above must have only the camera and this settings record.
        require(payload(rows[3], 30) == struct.pack("<IHII3H10x", 0, 4, 1, 8, 0x8004, 0, 0x8003))
        return
    if split:
        settings = struct.pack("<IHII6H", 0, 4, 1, 18, 0x8006, 0, 0, 0x8007, 0, 0x8004)+bytes(24)
        require(payload(rows[3], 50) == settings)
        appearance_paths(rows, payload, split=True)
        return
    if paired or contact or winding:
        require(size == (46 if paired else 34 if contact else 32))
    else:
        require(size in ((48,) if mirrored else (30,) if planar else (28,) if nested else (26, 28)))
    count = (size-14)//2
    settings = struct.pack("<IHIIH", 0, first+2, 1, count, 0x8000+count-1)+bytes(size-16)
    require(payload(rows[3], size) == settings)
    if mirrored or nested:
        appearance_paths(rows, payload, nested=nested)


def appearance_paths(rows, payload, *, nested=False, split=False):
    # Each style owns a placed occurrence path, not an individual body.
    seen = set()

    def path(index, number, keys, extra=False):
        row = rows[index]
        require(row["type_id"] == "553a6b21d31123656000f587346bfbb0")
        prefix = struct.pack(f"<IH{4+len(keys)}I", 0, number, 0x30000002, len(keys), len(keys), 0, *keys)
        if extra:
            prefix += struct.pack("<I", 515)
        prefix += struct.pack("<3I", 0x7bde8421, 0, 0)
        value = payload(row, len(prefix)+32)
        identity = value[-16:]
        require(identity != bytes(16) and identity not in seen and value == prefix+identity*2)
        seen.add(identity)

    if split:
        expected = struct.pack("<IHI", 0, 5, 0x80000006)+tag("滑らか - 黒")+bytes(4)
        require(rows[4]["type_id"] == "2133049bd21187a9a0002ea976d456c9"
                and payload(rows[4], len(expected)) == expected)
        path(5, 6, (1,), extra=True)
        return
    if nested:
        group = rows[4]
        expected = struct.pack("<IHI", 0, 8, 0x80000006)+tag("既定")
        expected += struct.pack("<17I", 0x30000002, 13, 13, 0, *range(0x80000007, 0x80000014))+b"\1"
        require(group["type_id"] == "f5e1ddd4814ccefc2195bbb6b3e3e2cf"
                and payload(group, len(expected)) == expected)
        path(5, 9, (1,), extra=True)
    for key in range(1, 14):
        style = rows[(5 if nested else 3)+key]
        target = (18 if nested else 16)+key
        number = 13+key if nested else 8+2*key
        expected = struct.pack("<IHI", 0, number, 0x80000001+target)+tag("滑らか - 黒")+bytes(4)
        require(style["type_id"] == "2133049bd21187a9a0002ea976d456c9"
                and payload(style, len(expected)) == expected)
        if nested:
            path(target, 26+key, (1, key))
        else:
            path(target, number+1, (key,), extra=key == 1)


def compact_inserts(native, parts, *, winding=False):
    # These are fully transferred placements, not the insert-only fallback.
    # Corroborate centres and axis directions; the two rim radii can differ.
    joints = native["am_dc_constraints"]
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    require(len(joints)+1 == len(grounds) == len(parts)
            and sum(g["flags"] == 0x2000200 for g in grounds.values()) == 1)
    linked = {}
    if winding:
        instances = unique(native["assembly_occurrences"], "occurrence_id")
        # Both spindles align with the handle. Each grip opposes its spindle.
        expected = {(3, 2): True, (5, 2): True, (8, 5): False, (7, 3): False}
        rims = {key: [] for key in parts}
    for joint in joints:
        offset, = joint["holders"]
        aligned = winding and joint["flags"] == 0x1800200
        require(joint["kind"] == 5 and joint["flags"] in (0x1c00200, 0x1800200 if winding else 0x800200)
                and joint["suppressed"] is False and joint["status"] == joint["bits"] == 0
                and offset["role"] == 3 and offset["value"] == offset["nominal"] == 0)
        axes = {}
        for side in joint["sides"]:
            key, = side["path"]
            ordinal = side["occurrence_ordinal"]
            require(grounds[ordinal]["segment_token"] == joint["segment_token"]
                    and side["occurrence_reference"] == 0x80000001+ordinal
                    and linked.setdefault(ordinal, key) == key)
            circle = side["geometry"]
            require(key not in axes and circle["kind"] == "circle"
                    and 1e-4 < circle["radius"] < 1e5
                    and len(circle["centre"]) == len(circle["normal"]) == 3
                    and abs(math.hypot(*circle["normal"])-1) < 1e-8)
            axes[key] = placed(circle["centre"]+circle["normal"], parts[key][2])
            if winding:
                axis = 0 if key in (3, 5) else 2
                require(abs(circle["normal"][axis]) == 1 and sum(map(abs, circle["normal"])) == 1
                        and instances[key]["related_references"] == [side["occurrence_reference"]]
                        and grounds[ordinal]["flags"] == (0x2000200 if key == 2 else 512))
                rims[key].append((circle["centre"], circle["radius"], axis))
        a, b = axes.values()
        if winding:
            require(expected.pop(tuple(axes), None) == aligned)
        require(math.dist(a[:3], b[:3]) < 1e-8
                and math.dist(a[3:], b[3:] if aligned else [-v for v in b[3:]]) < 1e-8)
    require(set(linked.values()) == parts.keys())
    if winding:
        require(not expected)
        for key, circles in rims.items():
            parts[key] = (*parts[key][:3], circles)


def planar_placements(native, parts):
    """Check a mate and a perpendicular flush per part against one fixed base."""
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    owners = unique(native["assembly_occurrences"], "ordinal_key")
    base, = (i for i, g in grounds.items() if g["flags"] == 0x3000200)
    require(grounds.keys() == owners.keys() and len(grounds) == 4
            and parts[owners[base]["occurrence_id"]][2] == IDENTITY
            and len(native["am_dc_constraints"]) == 6)
    planes = {i: {} for i in grounds if i != base}
    for joint in native["am_dc_constraints"]:
        kind = joint["kind"]
        holder, = joint["holders"]
        require(kind in (1, 2) and joint["flags"] == 512 and joint["suppressed"] is False
                and joint["status"] == joint["bits"] == 0 and holder["role"] == 3
                and 0 <= holder["value"] == holder["nominal"] < 1e5)
        sides = {}
        for side in joint["sides"]:
            key, = side["path"]
            i = side["occurrence_ordinal"]
            owner, g = owners[i], side["geometry"]
            require(i not in sides and owner["occurrence_id"] == key
                    and owner["segment_token"] == grounds[i]["segment_token"] == joint["segment_token"]
                    and owner["related_references"] == [side["occurrence_reference"]] == [0x80000001+i]
                    and g["kind"] == "plane" and len(g["origin"]) == len(g["u"]) == len(g["v"]) == 3
                    and all(abs(math.hypot(*axis)-1) < 1e-8 for axis in (g["u"], g["v"]))
                    and abs(dot(g["u"], g["v"])) < 1e-8)
            sides[i] = placed(g["origin"]+list(cross(g["u"], g["v"])), parts[key][2])
        a, b = sides.values()
        other, = sides.keys()-{base}
        # Mates oppose the two normals. Flush planes have matching
        # normals and a signed offset along the second plane's normal.
        target = [-x for x in b[3:]] if kind == 1 else b[3:]
        require(kind not in planes[other]
                and math.dist(a[3:], target) < 1e-8
                and abs(dot(sub(b[:3], a[:3]), b[3:])-holder["value"]) < 1e-8
                and (kind == 2 or holder["value"] == 0))
        planes[other][kind] = sides[base][3:]
    require(all(len(pair) == 2 and abs(dot(pair[1], pair[2])) < 1e-8 for pair in planes.values()))


def flat_references(native, parts, *, paired=False):
    refs = native["external_references"]
    counts = sorted(r["occurrence_count"] for r in refs)
    if paired:
        # Two pairs share document IDs. Database and cache IDs must
        # still distinguish all seven prototypes (see inventor_patterns).
        by_ref = unique(refs, "reference_id")
        ids = [by_ref[i]["document_id"] for i in range(1, 8)]
        require(len(refs) == 7 and len(set(ids)) == 5 and ids[0] == ids[1] and ids[4] == ids[6])
    else:
        require(len(unique(refs, "document_id")) == len(refs))
    require(sum(counts) == len(parts)
            and len(unique(refs, "database_id")) == len(refs)
            and all(r["flags"] == 1 and r["state"] == [0, 0] and not r["state_groups"]
                    for r in refs)
            and not any(native[k] for k in ("segment_meta_issues", "segment_bulk_issues",
                                            "unpaired_segments", "presentation_record_issues")))
    return counts


def compact_links(storage, native, parts, data, *, planar=False):
    """Match the flat cache's prototype keys to the separate AmRx roster."""
    counts = flat_references(native, parts)
    require(counts == [1, 1, 2] if planar else counts in ([1, 1], [1, 1, 1]))
    compact_view(storage, native, planar=planar)
    if planar:
        planar_placements(native, parts)
    else:
        compact_inserts(native, parts)
    rows, payload = record_payloads(storage, native, "am_rx")
    prototypes = {}
    for row in rows.values():
        if row["type_id"] != "fe32cdfdfc4349240b596b8ccc01f1ad":
            continue
        size = row["payload_len"]
        require(size in ((182, 198, 204) if planar else (212, 236)))
        record = payload(row, size)
        key, = struct.unpack_from("<I", record, 8)
        require(key in parts and key not in prototypes and record[6:8] == b"\0\2"
                and record[12:26] == tag("AmRx")+b"\1\0")
        prototypes[key] = record[30:46]
    require(prototypes.keys() == parts.keys() and len(set(prototypes.values())) == len(counts)
            and len({(parts[k][1], v) for k, v in prototypes.items()}) == len(counts))
    for key, record in cache_links(data, list(parts)).items():
        require(record[22:38] == prototypes[key])


def cache_links(data, labels, *, nested=False):
    require(struct.unpack_from("<HII", data) == (3, 5, len(labels)+1))
    result = {}
    pos = 10
    for key in (None, *labels):
        label = tag("" if key is None else str(key))
        require(data.startswith(label, pos))
        pos += len(label)
        record = data[pos:pos+269]
        require(len(record) == 269 and record[:22] == struct.pack("<II", 9, 35)+bytes(13)+b"\x11"
                and record[22:38] != bytes(16))
        if key is None or (nested and key == "1"):
            require(record[22:38] != record[38:54])
        else:
            require(record[22:38] == record[38:54])
        if key is not None or nested:
            result[key] = record
        pos += 269
    require(data[pos:] == b"\0")
    return result


def body_boxes(record, style=tag("既定")):
    """AmRx counts bodies separately from occurrences. OGS uses their float boxes."""
    marker, count, zero, array = struct.unpack_from("<4I", record, 78)
    require(marker == 0x30000006 and count in (1, 2) and zero == 0 and array == 0x30000002
            and len(record) == 94+80*count+len(style) and record.endswith(style))
    bodies = {}
    for offset in range(94, len(record)-len(style), 80):
        body, = struct.unpack_from("<I", record, offset)
        require(body > 0 and body not in bodies
                and struct.unpack_from("<6I", record, offset+4) == (0x30000002, 1, 1, 0x10000000, body, 1)
                and record[offset+76:offset+80] == bytes(4))
        box = struct.unpack_from("<6d", record, offset+28)
        require(all(abs(v) < 1e6 for v in box) and all(box[i] < box[i+3] for i in range(3)))
        bodies[body] = struct.unpack("<6f", struct.pack("<6f", *box))
    return bodies


def derived_records(storage, native, *, nested=False, split=False, contact=False, slots=None, winding=False,
                    single=False):
    """Reconcile the raw view catalog and the counted UFRx occurrence records."""
    state, = native["ufrx"]
    source = storage.openstream("UFRxDoc").read(MIB+1)
    require(len(source) <= MIB and state["state"] == "parsed_prefix")
    # One named design view, no alternate representations or LOD entries.
    start = 156+2*struct.unpack_from("<I", source, 84)[0]
    original = state["original_file_name"]
    require(0 < len(original) <= 512)
    default = tag("Default" if contact or winding or single else "既定")
    embedded = int(not (nested or contact or winding or single))
    catalog = tag(original)+bytes(6)+struct.pack("<I", 1)+default+tag("DesignView")
    count, refs = (42, 7) if slots else (6, 4) if contact else (3, 3) if nested else (13, 6)
    if single:
        count = refs = 1
    elif winding:
        # Sparse IDs: the catalog stores 9 and 6, but the counted
        # tables contain five occurrences and three references.
        count, refs = 5, 3
    catalog += struct.pack("<I", 2)+default+struct.pack(
        "<IHIHHII", 2, 31 if contact else 29, 9 if winding else count,
        int(single), 1, 6 if winding else refs, embedded)
    catalog += bytes.fromhex("e1810fe6d011b349077ec39300000006")*2+struct.pack("<II", 0, refs)
    require(source.startswith(catalog, start))
    # One OLE Package attachment, outside the occurrence table. Check only
    # the reference and storage class; never open its contents or its paths.
    package = b""
    if embedded:
        attachment, = native["embedded_references"]
        package = struct.pack("<IQ3I", 0, 0, 1, 0, 0)+tag("Embedding 1\\")+b"\xff"*4+bytes(18)
        require(attachment["record_len"] == len(package)
                and attachment["record_sha256"] == hashlib.sha256(package).hexdigest()
                and storage.getclsid(["RSeStorage", "RSeEmbeddings", "Embedding 1"])
                == "0003000C-0000-0000-C000-000000000046")
    occurrences = unique(native["ufrx_occurrences"], "occurrence_id")
    end = len(source)-state["tail_len"]
    pos = end-sum(x["record_len"] for x in occurrences.values())
    prefix = struct.pack("<I", embedded)+package+struct.pack("<BI", 0, count)
    require(start+len(catalog)+len(prefix) <= pos <= end <= len(source) and source[pos-len(prefix):pos] == prefix)
    records = {}
    for i, k in enumerate(WINDING_KEYS if winding else range(1, count+1)):
        occ = occurrences[k]
        raw = source[pos:pos+occ["record_len"]]
        pos += len(raw)
        key = slots[k] if slots else (2, 1, 3)[i] if split else i+1
        require(occ["ordinal"] == i and occ["occurrence_key"] == key
                and hashlib.sha256(raw).hexdigest() == occ["record_sha256"]
                and struct.unpack_from("<4I", raw) == (0, occ["reference_id"], k, key))
        records[k] = raw
    require(pos == end)
    return records, source[end:]


def mirrored_links(storage, native, parts, data):
    """A flat assembly of derived IPTs. The :1 links are sources, not placements."""
    require(flat_references(native, parts) == [1, 1, 1, 1, 1, 8] and set(parts) == set(range(1, 14)))
    compact_view(storage, native, mirrored=True)
    records, _ = derived_records(storage, native)
    keys = sorted(parts)
    cache = cache_links(data, [s for k in keys for s in (str(k), f"{k}:1")])
    rows, read = record_payloads(storage, native, "am_rx")
    graphics, draw = record_payloads(storage, native, "am_graphics")
    placements = unique(native["assembly_placements"], "occurrence_id")
    instances = unique(native["assembly_occurrences"], "occurrence_id")
    grounds = unique(native["assembly_groundings"], "record_ordinal")
    link_type = "fe32cdfdfc4349240b596b8ccc01f1ad"
    pose_type = "bc922723b04480c82c6d528fa117de79"
    require(all(sum(row["type_id"] == t for row in rows.values()) == len(keys)
                for t in (link_type, pose_type)))
    prototypes, roster = {}, {}
    for k in keys:
        raw = records[k]
        direct, derived = cache[str(k)], cache[f"{k}:1"]
        for item in (direct, derived):
            for i in (22, 88, 121, 154, 237):
                require(item[i:i+16] == item[i+16:i+32] != bytes(16))
        require(all(raw[i:i+16] == direct[j:j+16]
                    for i, j in ((-170, 88), (-143, 154), (-89, 121), (-62, 237)))
                and raw.count(direct[22:38]) == 1)
        row = rows[16+k]
        require(row["type_id"] == link_type)
        link = read(row, row["payload_len"])
        header = struct.pack("<IHHI", 0, 3*k+1, 512, k)+tag("AmRx")+struct.pack("<HI", 1, 0x8000001f+k)
        require(link[:78] == header+direct[22:38]+direct[154:170]+direct[88:104])
        roster[k] = body_boxes(link)
        prototype = parts[k][1]
        evidence = direct, derived, roster[k]
        require(prototypes.setdefault(prototype, evidence) == evidence)
        # AmRx points to this body table and independently repeats the
        # compressed AmGraphics transform, including near-identity poses.
        pose, place, instance = rows[1+k], placements[k], instances[k]
        require(pose["type_id"] == pose_type and place["graphics_index"] == 8+k
                and instance["node_index"] == 7+2*k and instance["related_references"] == [0x80000008+k]
                and grounds[7+k]["flags"] == (0x2000200 if k == 1 else 512))
        frame = read(pose, pose["payload_len"])
        prefix = struct.pack("<IHI", 0, 3*k+3, 0x80000011+k)
        if k == 1:
            prefix += struct.pack("<I", 515)
        index = place["record_ordinal"]
        row = graphics[index]
        require(row["token"] == place["segment_token"] and row["payload_len"] in (137, 145))
        encoded = draw(row, row["payload_len"])[15:-78]
        flags = bytes(2) if k == 1 else b"\3\3"
        suffix = bytes(72)+b"\2"+bytes(24)+flags+bytes(4)+struct.pack("<B5I", 1, 0, 0, k, 0, index-1)
        require(frame == prefix+encoded+suffix)
    require(len(prototypes) == 6 and len({v[22:38] for v in cache.values()}) == 12
            and list(roster[1]) == [2, 26] and all(list(roster[k]) == [2] for k in keys[1:]))
    return roster


SUB = "OGSBridge::SubRenderNode"
NESTED = "OGSBridge::NestedSubNode"
NESTED_END = "InvNSNSrlEM"
EDGES = "InvLODEdgesStart"
END = "InvLODNodeSrlEM"
FORMATS = {
    # position, normal, optional tangent frame, UV. Lines have position only.
    1: ((2, 0, 0),),
    3: ((2, 0, 0), (2, 1, 3), (1, 2, 6)),
    5: ((2, 0, 0), (2, 1, 3), (2, 3, 6), (2, 4, 9), (1, 2, 12)),
}


class Scene:
    def __init__(self, data, buffer, extended, patterned=False, texture=None, *, paired=False, winding=False,
                 revision36=False):
        self.paired = paired
        self.winding = winding
        self.data = data
        self.buffer = buffer
        self.extended = extended
        self.effect_padding = 6 if extended or patterned or texture or revision36 else 5
        self.texture = texture
        self.overlay = 0
        self.allow_seam_normals = False
        self.pos = self.used = self.items = 0
        self.formats = {}
        self.meshes = {}
        self.ids = {}
        self.node("ARenderList")
        self.expect(struct.pack("<II", 5, 1))

    def take(self, n):
        self.pos += n
        require(self.pos <= len(self.data))
        return self.data[self.pos-n:self.pos]

    def read(self, fmt):
        return struct.unpack(fmt, self.take(struct.calcsize(fmt)))

    def expect(self, data):
        require(self.take(len(data)) == data)

    def node(self, name, shared=False):
        self.expect(tag(name) + struct.pack("<I", 16))
        key = bytes(self.take(32))
        require(re.fullmatch(rb"(?:[A-F0-9]\x00){16}", key)
                and (key not in self.ids or (shared and self.ids[key] == name)))
        self.ids[key] = name
        return key

    def transform(self, matrix):
        # Render records store the transpose at binary32 precision.
        expected = struct.pack("<16f", *(matrix[4*j+i] for i in range(4) for j in range(4)))
        require(self.read("<16f") == struct.unpack("<16f", expected))

    def occurrence(self, key, body=2):
        self.node("OGSInventorRenderNode")
        self.expect(b"\1")
        self.transform(IDENTITY)
        self.expect(bytes(4) + b"\1")
        wrapper = self.node("SMxCSNBIWrapper")
        bounds = self.read("<6d")
        require(all(abs(x) < 1e6 for x in bounds))
        self.expect(b"\1")
        require(self.node("SMxCSNBIWrapper", True) == wrapper)
        if self.paired:
            size, = struct.unpack_from("<I", self.data, self.pos)
            require(size in (1, 2))
            key = int(self.data[self.pos+8:self.pos+8+2*size].decode("utf-16le"))
        name = str(key)
        self.expect(struct.pack("<II", len(name), len(name)) + name.encode("utf-16le")
                    + struct.pack("<III", body, 3, 0) + bytes(4 * self.extended))
        self.node("InventorOGSLODNode")
        self.expect(b"\1")
        self.transform(IDENTITY)
        self.expect(bytes(5) + b"\1")
        self.node("SMxCSNBIWrapper")
        require(self.read("<6d") == bounds)
        self.expect(tag("InvLODFacesStart"))
        return (key, bounds) if self.paired else bounds

    def geometry(self, lines):
        bounds = self.read("<6f")
        self.expect(b"\1")
        fmt = self.node("VertexFormat", True)
        if fmt not in self.formats:
            count, = self.read("<I")
            for fields in FORMATS[count]:
                self.expect(struct.pack("<6I", *fields, 0, 0, 0))
            self.formats[fmt] = count
        count = self.formats[fmt]
        require(lines == (count == 1))
        self.expect(struct.pack("<IB", 2 if lines else 4, 1))
        self.node("VertexBuffer")
        self.expect(b"\0\1")
        require(self.node("VertexFormat", True) == fmt)
        self.expect(struct.pack("<II", 1, 0))
        start, size = self.read("<II")
        self.expect(struct.pack("<IB", 1, 1))
        self.node("AIndexBuffer")
        self.expect(bytes(5))
        offset, length = self.read("<II")
        self.expect(struct.pack("<IB", 1, 1))
        stride = {1: 12, 3: 32, 5: 56}[count]
        self.used, previous = offset + length, self.used
        require(start == previous and offset == start+size and self.used <= len(self.buffer)
                and 0 < size <= 65536*stride and size % stride == 0
                and length > 0 and length % (4 if lines else 6) == 0)
        vertices = [struct.unpack_from("<3f" if lines else "<6f", self.buffer, i)
                    for i in range(start, offset, stride)]
        indices = struct.unpack_from(f"<{length//2}H", self.buffer, offset)
        # A UV seam can leave a redundant copy of a position/normal unused.
        require(max(indices) < len(vertices))
        if self.allow_seam_normals and not lines:
            used = {vertices[i] for i in indices}
            extra = set(vertices)-used
            require(len(extra) <= 3 and all(any(v[:3] == w[:3] and math.dist(v[3:], w[3:]) < 4e-5
                                               for w in used) for v in extra))
        elif self.paired or not self.texture or not self.extended or lines:
            require(set(vertices) == {vertices[i] for i in indices})
        for axis in range(3):
            values = [v[axis] for v in vertices]
            require(all(abs(x) < 1e6 for x in values)
                    and (min(values), max(values)) == (bounds[axis], bounds[axis+3]))
        return vertices, indices

    def group(self, matrix, prototype, lines):
        keys = []
        nested = None
        while self.data.startswith((tag(SUB), tag(NESTED)), self.pos):
            if self.data.startswith(tag(NESTED), self.pos):
                require(self.texture and not lines and nested is None)
                if self.winding:
                    require(self.overlay < 4 and self.items == (0, 3, 7, 11)[self.overlay])
                else:
                    require(not self.overlay)
                self.node(NESTED)
                self.expect(b"\1")
                self.transform(IDENTITY)
                self.expect(bytes(5))
                nested = len(keys)
                self.overlay += 1
            self.items += 1
            require(self.items <= 4096)
            self.node(SUB)
            self.expect(b"\1")
            self.transform(matrix)
            self.expect(bytes(5) + b"\1" + tag("RenderItem"))
            self.transform(matrix)
            self.expect(b"\1")
            mesh = self.node("SimpleMesh", True)
            if mesh not in self.meshes:
                self.meshes[mesh] = (prototype, lines, self.geometry(lines))
            else:
                self.expect(b"\1")
            owner, outline, _ = self.meshes[mesh]
            require(owner == prototype and outline == lines)
            keys.append(mesh)
            # Ignore materials (including texture paths); never skip a draw call.
            effect = "InventorAdvancedEffectInstance" if lines else "AdvancedMaterialEffectInstance"
            self.node(effect, True)
            end = min(len(self.data), self.pos+65536)
            stop = min(i for t in (SUB, NESTED, NESTED_END, END if lines else EDGES)
                       if (i := self.data.find(tag(t), self.pos, end)) >= 0)
            tail = self.data[self.pos:stop]
            self.pos = stop
            require(len(tail) >= 64)
            if self.data.startswith(tag(NESTED_END), stop):
                # The second draw reuses the exact mesh under the same
                # transform, adding a material pass, not another surface.
                textured = self.overlay == 1
                require(nested is not None and len(keys) == nested+2 and keys[-1] == keys[-2]
                        and tail.endswith(b"\1\1\2"+bytes(5))
                        and tail.count(tag("OGS.Devices.ASimpleTexture")) == 2*textured
                        and tail.count(tag(self.texture)) == int(textured))
                keys.pop()
                self.expect(tag(NESTED_END))
                nested = None
                if self.paired or (self.winding and self.overlay == 1):
                    require(self.data.startswith(tag(SUB), self.pos))
                    continue
                break
            require(tail.endswith(b"\1" + bytes(self.effect_padding)))
        require(nested is None and len(set(keys)) == len(keys))
        self.expect(tag(END if lines else EDGES))
        return keys

    def finish(self, count):
        self.expect(tag("WorldSerializerEndMark") + b"\1")
        require(self.pos == len(self.data) and self.used == len(self.buffer))
        require(self.data.count(tag(NESTED)) == self.data.count(tag(NESTED_END))
                == self.overlay == (4 if self.winding else int(bool(self.texture))))
        if self.texture:
            require(self.data.count(tag(self.texture)) == 1)
        for name in ("SimpleMesh", SUB, "RenderItem"):
            require(self.data.count(name.encode("utf-16le")) == self.items)
        for name in ("OGSInventorRenderNode", "InventorOGSLODNode", "InvLODFacesStart",
                     EDGES, END, "InvRNSrlEM"):
            require(self.data.count(tag(name)) == count)
        for name in ("VertexBuffer", "AIndexBuffer"):
            require(self.data.count(tag(name)) == len(self.meshes))


def check_rim(edges, centre, radius, axis=2):
    # Require a full circle of actual mesh edges, not just a matching box.
    points = {}
    for point, _ in edges:
        delta = sub(point, centre)
        x, y, z = delta[axis+1:]+delta[:axis+1]
        if abs(z) < 1e-6 and abs(math.hypot(x, y)-radius) < 1e-6:
            points[point] = math.atan2(y, x)
    ring = sorted(points, key=points.get)
    require(len(ring) >= 12)
    for a, b in zip(ring, ring[1:]+ring[:1]):
        require((a, b) in edges and 0 < (points[b]-points[a]) % math.tau < math.pi/4)


def validate(vertices, indices, rims, shells=1):
    """Weld only for topology checks; keep shading seams in the output."""
    edges = {}
    volume = 0.
    origin = vertices[0][:3]
    for i in range(0, len(indices), 3):
        triangle = [vertices[j] for j in indices[i:i+3]]
        a, b, c = (v[:3] for v in triangle)
        normal = cross(sub(b, a), sub(c, a))
        for vertex in triangle:
            require(abs(math.hypot(*vertex[3:])-1) < 1e-4 and dot(normal, vertex[3:]) > 0)
        volume += dot(sub(a, origin), normal)
        for edge in ((a, b), (b, c), (c, a)):
            require(edge not in edges)
            edges[edge] = i
    require(volume > 0)
    seen = set()
    boxes = []
    for _ in range(shells):
        seed = next((i for i in range(0, len(indices), 3) if i not in seen), None)
        require(seed is not None)
        pending = [seed]
        points = set()
        signed = 0.
        while pending:
            i = pending.pop()
            if i not in seen:
                seen.add(i)
                a, b, c = (vertices[j][:3] for j in indices[i:i+3])
                pending.extend(edges[e] for e in ((b, a), (c, b), (a, c)))
                if shells > 1:
                    points.update((a, b, c))
                    signed += dot(sub(a, origin), cross(sub(b, a), sub(c, a)))
        if shells > 1:
            box = [(min(axis), max(axis)) for axis in zip(*points)]
            require(signed > 0 and all(any(b < c or d < a for (a, b), (c, d) in zip(box, prior))
                                       for prior in boxes))
            boxes.append(box)
    require(3*len(seen) == len(indices))
    for centre, radius in rims:
        check_rim(edges, centre, radius)


def indexed_surface(vertices, indices, rims=()):
    """Keep distinct surfaces touching at a flat end of the part separate."""
    require(0 < len(vertices) <= 65536 and 0 < len(indices) <= 150000)
    points = [v[:3] for v in vertices]
    require(set(points) == {points[j] for j in indices}
            and all(abs(math.hypot(*v[3:])-1) < 1e-4 for v in vertices))
    edges = {}
    supported = set()
    slivers = {}
    volume = area = small = 0.
    for i in range(0, len(indices), 3):
        x, y, z = indices[i:i+3]
        a, b, c = points[x], points[y], points[z]
        normal = cross(sub(b, a), sub(c, a))
        size = math.hypot(*normal)
        require(size > 0)
        volume += dot(sub(a, points[0]), normal)
        area += size
        if any(dot(normal, vertices[j][3:]) <= 0 for j in (x, y, z)):
            # Tiny folded display facets can disagree with the smooth normals.
            # Preserve both, but require independent support at each index.
            require(len(slivers) < 32 and size < 0.07*max(math.dist(a, b), math.dist(b, c), math.dist(c, a))**2
                    and all(dot(vertices[u][3:], vertices[v][3:]) > 0.8 for u, v in ((x, y), (y, z), (z, x))))
            slivers[i] = normal
            small += size
        else:
            supported.update(j for j in (x, y, z) if dot(normal, vertices[j][3:]) > 0.9*size)
        for edge in ((x, y), (y, z), (z, x)):
            require(edge not in edges)
            edges[edge] = i
    require(volume > 0 and small < 0.0005*area
            and all(j in supported for i in slivers for j in indices[i:i+3]))

    # Prefer the stored index mate. Only match the remaining open seams by
    # position. Two interior edges may coincide at a planar end trim, but
    # neither may compete for a seam or join two disconnected shells.
    limits = [(min(axis), max(axis)) for axis in zip(*points)]
    seams = {}
    interior = set()
    repeated = set()
    for (x, y), i in edges.items():
        edge = points[x], points[y]
        if (y, x) not in edges:
            require(edge not in seams)
            seams[edge] = i
        elif edge in interior:
            require(edge not in repeated and any(points[x][j] == points[y][j] in limits[j] for j in range(3)))
            repeated.add(edge)
        else:
            interior.add(edge)
    require(not interior.intersection(seams))
    if rims:
        for centre, radius, axis in rims:
            check_rim(interior | seams.keys(), centre, radius, axis)
    seen, pending = set(), [0]
    while pending:
        i = pending.pop()
        if i in seen:
            continue
        seen.add(i)
        x, y, z = indices[i:i+3]
        for u, v in ((y, x), (z, y), (x, z)):
            other = edges[u, v] if (u, v) in edges else seams[points[u], points[v]]
            require(other != i and not (i in slivers and other in slivers))
            pending.append(other)
    require(3*len(seen) == len(indices))
    return slivers


def placed(vertex, matrix):
    p, normal = vertex[:3], vertex[3:]
    rows = (matrix[:4], matrix[4:8], matrix[8:12])
    return tuple(dot(r, p)+r[3] for r in rows) + tuple(dot(r, normal) for r in rows)


def mesh(parts, aux, meta, buffer, world, pattern=(), texture=None, *, compact=False, roster=None,
         group=None, split=False, contact=False, pairs=None, single=False):
    if group is None:
        ids, extended = metadata(aux, meta, parts, pattern, contact=contact, pairs=pairs)
    else:
        # Nested metadata has already been checked and composed into world space.
        require(roster is not None)
        ids, extended = list(parts), False
    winding = compact and roster is not None
    if single:
        require(not (extended or pattern or texture or compact or group or split or contact or pairs)
                and ids == [1] and roster is not None and list(roster) == ids and list(roster[1]) == [2]
                and parts[1][2] == IDENTITY)
    elif winding:
        require(texture and not (extended or pattern or split or group or contact or pairs)
                and tuple(ids) == tuple(roster) == WINDING_KEYS)
    elif pairs:
        require(extended and texture and not (pattern or split or group or compact or contact)
                and roster.keys() == parts.keys() and all(list(boxes) == [2] for boxes in roster.values()))
    elif contact:
        require(extended and not (texture or pattern or split or group) and roster.keys() == parts.keys())
    elif roster is not None:
        require(not (extended or pattern or texture) and list(roster) == ids)
    require(not compact or winding or (texture and not extended and 2 <= len(ids) <= 3))
    require(pairs or not texture or (not pattern and (extended or compact) and ids == list(parts)))
    scene = Scene(world, buffer, extended, bool(pattern), texture, paired=bool(pairs), winding=winding,
                  revision36=single)
    vertices, indices = [], []
    slivers = {}
    prototypes = {}
    table = ["formatlas-components-v1", "0\t0\tInventor · Saved scene"]

    def append_body(key, body, box, bounds=None):
        _, part, matrix, rims = parts[key]
        prototype = part, body
        if bounds is None:
            bounds = scene.occurrence(key, body)
        draw = matrix
        if winding:
            local_box, expanded = box
            # Only the spindle's near-zero lower X changes in the round trip.
            require(bounds == expanded or (key in (3, 5) and bounds[1:] == expanded[1:]
                    and abs(bounds[0]) < 1e-14 and abs(expanded[0]) < 1e-14))
        elif roster is not None:
            require(bounds == box or (group is not None and math.dist(bounds, box) < 1e-12))
            # AmRx and Meta agree with the original placement. For the
            # first two parts OGS writes exact identity on every draw.
            if split:
                scene.allow_seam_normals = key == 1
                if key == 1:
                    require(math.dist(matrix, IDENTITY) < 6e-15)
                    draw = IDENTITY
            elif not (contact or pairs) and group is None and key <= 2:
                require(math.dist(matrix, IDENTITY) < 1e-15)
                draw = IDENTITY
        had_overlay = scene.overlay
        faces = scene.group(draw, prototype, False)
        if single:
            require(len(faces) == 5)
        if winding:
            expected = (3, 2) if key == 2 else (2, 1) if key in (3, 5) else (7, 0)
            require((len(faces), scene.overlay-had_overlay) == expected)
        if pairs:
            require((scene.overlay != had_overlay) == (key == 3)
                    and len(faces) == {1: 3, 2: 3, 3: 4}.get(key, 1))
        lines = scene.group(draw, prototype, True)
        scene.expect(b"\0" + tag("InvRNSrlEM"))
        if compact or roster is not None:
            require(len(lines) == 1)
        require(faces and prototypes.setdefault(prototype, (faces, lines)) == (faces, lines))
        local, cells = [], []
        for face in faces:
            points, order = scene.meshes[face][2]
            require(len(vertices)+len(local)+len(points) <= 300000
                    and len(indices)+len(cells)+len(order) <= 900000)
            cells.extend(len(local)+i for i in order)
            local.extend(points)
        require(all(bounds[i]-1e-5 <= v[i] <= bounds[i+3]+1e-5 for v in local for i in range(3)))
        if winding:
            require(rims and all(local_box[i] <= v[i] <= local_box[i+3] for v in local for i in range(3)))
        if texture and not pairs:
            require(winding or not rims)
            for i, normal in indexed_surface(local, cells, rims).items():
                slivers[len(indices)+i] = placed((0, 0, 0)+tuple(normal), matrix)[3:]
        else:
            validate(local, cells, rims, (1, 2, 4)[key-1] if split else 1)
        indices.extend(len(vertices)+i for i in cells)
        vertices.extend(placed(v, matrix) for v in local)

    nodes = 0
    if group is not None:
        table.append(f"1\t0\t{group} · 1")
    remaining = set(ids) if pairs else None
    for key in ids:
        start = len(indices)
        bounds = None
        if pairs:
            key, bounds = scene.occurrence(None)
            require(key in remaining)
            remaining.remove(key)
        bodies = roster[key] if roster is not None else {2: None}
        require(bodies)
        for body, box in bodies.items():
            append_body(key, body, box, bounds)
        nodes += len(bodies)
        depth = 2 if group is not None and key.startswith("1:") else 1
        table.append(f"{depth}\t{(len(indices)-start)//3}\t{parts[key][0]} · {key}")
    scene.finish(nodes)
    axes = [[v[i] for v in vertices] for i in range(3)]
    center = tuple((min(a)+max(a))/2 for a in axes)
    scale = math.hypot(*(max(a)-min(a) for a in axes))/2
    require(1e-6 < scale < 1e6)
    # OGS stores centimetres. The shared mesh frame uses millimetres.
    output = bytearray(f"formatlas-mesh-v4\n{len(indices)//3} {len(vertices)} detail mm {10*scale}\n".encode())
    packed = []
    for v in vertices:
        record = struct.pack("<6f", *(x/scale for x in sub(v, center)), *v[3:])
        output.extend(record)
        packed.append(struct.unpack("<6f", record))
    # A distant placement can collapse a small feature in display precision.
    for i in range(0, len(indices), 3):
        a, b, c = (packed[j] for j in indices[i:i+3])
        normal = cross(sub(b[:3], a[:3]), sub(c[:3], a[:3]))
        if i in slivers:
            source = slivers[i]
            require(dot(normal, source) > 0.999*math.hypot(*normal)*math.hypot(*source))
        else:
            require(all(dot(normal, v[3:]) > 0 for v in (a, b, c)))
    output.extend(struct.pack(f"<{len(indices)}I", *indices))
    output.extend(("\n".join(table)+"\n").encode())
    return output


def preview():
    import olefile
    source = "/input.iam"
    # As for IPT, a missing part of the last CFB3 sector can be
    # invisible to both parsers when it only contains padding.
    require(Path(source).stat().st_size % 512 == 0)
    # Private, fixed names inside the isolated helper's tmpfs.
    doc, report = Path("assembly.cadir.json"), Path("report.json")
    subprocess.run(["/cadmpeg", "convert", source, "--no-salvage", "--report", report, "-o", doc],
                   check=True, timeout=45, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    require(doc.stat().st_size <= 32*MIB and report.stat().st_size <= 4*MIB)
    document = json.loads(doc.read_bytes())
    with olefile.OleFileIO(source, raise_defects=olefile.DEFECT_INCORRECT) as storage:
        native = document["native"]["inventor"]
        count = len(document["model"]["occurrences"])
        offset, keys, source_id = None, (), None
        if 2 <= count <= 4 and len(native["ufrx_occurrences"]) == count+1:
            offset, keys = radial_members(storage, native)
        elif count == 4 and len(native["ufrx_occurrences"]) == 6:
            source_id, keys = radial_factory(storage, native)
        result = json.loads(report.read_bytes())
        localized = native["ufrx"][0]["legacy_active_design_view"] == "既定"
        planar = count == 4 and not keys and localized
        mirrored = count == 13 and localized
        nested = count == 3 and not keys and localized
        split = nested and any(x["kind"] == 11 for x in native["am_dc_constraints"])
        contact = (count == 6 and not localized and len(native["ufrx_occurrences"]) == 6
                   and any(x["kind"] == 11 for x in native["am_dc_constraints"]))
        paired = (count == 42 and not localized and len(native["ufrx_occurrences"]) == 42
                  and any(x["kind"] == 11 for x in native["am_dc_constraints"]))
        if split or contact or paired:
            import inventor_flat
            result = inventor_flat.projections(native, result, contact=contact, paired=paired)
            nested = False
        parts = occurrences(document, result, offset, keys, source_id,
                            planar=planar, mirrored=mirrored, nested=nested, split=split, contact=contact, paired=paired)
        if not count:
            insert_states(storage, native)

        def read(path):
            return storage.openstream("CacheGraphics/"+path+"/streams").read()

        aux, meta = streams(read("Meta"), ("AuxData", "Meta"), MIB)
        data = read("OGSCache/OGS/DefaultScene")
        names = ("stream_mesh_000", "world")
        texture = None
        compact = False
        if paired or (not count and directional(native)):
            texture, buffer, world = streams(data, (None, *names), 24*MIB)
        elif not (keys or nested or split) and (2 <= count <= 3 or (count == 5 and tuple(parts) == WINDING_KEYS)):
            texture, buffer, world = streams(data, names, 24*MIB, optional_texture=True)
            compact = bool(texture)
        else:
            buffer, world = streams(data, names, 24*MIB)
        roster = group = pairs = None
        if count == 1 or compact or planar or mirrored or nested or split or contact or paired:
            require(result["decode_report"]["coverage"]["assembly_feature_items"] == 0)
            links, = streams(read("LWUFRx"), ("LWUFRx",), MIB)
            if count == 1:
                import inventor_flat
                roster = inventor_flat.single_assembly(storage, native, parts, links)
            elif nested:
                import inventor_nested
                group = parts[1][0]
                parts, roster = inventor_nested.assembly(storage, native, parts, links, aux, meta)
            elif paired:
                import inventor_patterns
                roster, pairs = inventor_patterns.assembly(storage, native, parts, links)
            elif contact:
                roster = inventor_flat.contact_assembly(storage, native, parts, links)
            elif split:
                roster = inventor_flat.assembly(storage, native, parts, links)
            elif mirrored:
                roster = mirrored_links(storage, native, parts, links)
            elif compact and count == 5:
                import inventor_flat
                roster = inventor_flat.winding_assembly(storage, native, parts, links)
            else:
                compact_links(storage, native, parts, links, planar=planar)
            if planar:
                require(len(meta) == 4+164*(len(parts)+1))
    return mesh(parts, aux, meta, buffer, world, keys[1:], texture, compact=compact, roster=roster,
                group=group, split=split, contact=contact, pairs=pairs, single=count == 1)
