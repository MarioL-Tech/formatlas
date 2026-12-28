"""Version-10000 single imported body. Never rebuild import options or follow links."""

import json
from pathlib import Path
import struct
import subprocess
import zlib


def require(ok):
    if not ok:
        raise ValueError("Unverified imported SOLIDWORKS body")


def streams(data):
    """Read the same indexed archive as container.rs, not stale local records."""
    require(len(data) <= 1024 * 1024 and data[4:8] == b"\0\0\0\4")
    roots = []
    for pos in range(max(0, len(data) - 65536), len(data) - 21):
        disk, count, other, size, offset, comment = struct.unpack_from("<IHHIIH", data, pos + 4)
        if (disk == comment == 0 and count == other and 1 <= count <= 4096
                and size >= count * 46 and offset + 8 + size == pos):
            roots.append((offset + 8, pos, count))
    (start, end, count), = roots
    # This profile has a padded directory and a separate opaque trailer.
    require(count == 41 and len(data) - end == 495)
    central = data[start:start+4]
    local = None
    entries = {}
    ranges = []
    pos = start
    for _ in range(count):
        h = data[pos:pos+46]
        require(h[:4] == central and h[4:12] == b"\0\0\x14\0\6\0\10\0" and h[30:36] == bytes(6))
        crc, compressed, length, n = struct.unpack_from("<IIIH", h, 16)
        require(0 < n <= 256 and length <= 262144)
        name = data[pos+46:pos+46+n]
        pos += 46 + n
        at = struct.unpack_from("<I", h, 42)[0] + 8
        if local is None:
            local = data[at:at+4]
        begin = at + 30 + n
        stop = begin + compressed
        require(stop <= start and local != central and data[at:at+4] == local
                and data[at+4:at+30] == h[6:32] and data[at+30:begin] == name)
        ranges.append((at, stop))
        key = bytes((x >> 4) | ((x & 15) << 4) for x in name).lower()
        require(key not in entries and not key.startswith(
            (b"virtualcomp", b"importedcomp", b"facetessellations")))
        if key.startswith((b"contents/config-", b"config-", b"_dl_version_")):
            require(key in (b"contents/config-0", b"contents/config-0-lwdata",
                            b"contents/config-0-partition", b"contents/config-0-resolvedfeatures",
                            b"config-0-featurebodies/localbodies", b"_dl_version_10000/dlupdatestamp"))
        decoder = zlib.decompressobj(-15)
        value = decoder.decompress(data[begin:stop], length + 1)
        require(decoder.eof and not decoder.unused_data and len(value) == length
                and zlib.crc32(value) == crc)
        entries[key] = value
    ranges.sort()
    require(end - pos == 877 and all(x[1] <= y[0] for x, y in zip(ranges, ranges[1:])))
    require(entries[b"_mo_version_10000/assyvisualdata"] == bytes(4)
            and entries[b"contents/config-0-partition"]
            and entries[b"modelstamps"][4:8] + bytes(2) == entries[b"_dl_version_10000/dlupdatestamp"])
    return entries


def history(doc, report, created):
    """Join the last modifier to the only stored operation and current body."""
    n = doc["native"]["sldprt"]
    history, = n["feature_histories"]
    configuration, = n["configurations"]
    require(history["properties"]["id"] == str(created) and configuration["name"] == "Default"
            and configuration["ordinal"] == 0 and configuration["parent"] == history["id"])
    rows = sorted(n["features"], key=lambda f: f["ordinal"])
    require([f["kind"] for f in rows] == [
        "Comments", "Favorites", "History", "Ambient", "Directional", "Directional", "Directional",
        "Selection Sets", "Sensors", "Design Binder", "Exploded Views", "Annotations", "Notes",
        "Notes", "Surface Bodies", "Solid Bodies", "Equations", "SOLIDWORKS Materials",
        "Plane", "Lights, Cameras and Scene", "Plane", "Plane", "Origin", "Imported"])
    require(all(f["parent"] == history["id"] and f["ordinal"] == i and f["suppressed"] is False
                for i, f in enumerate(rows)))
    feature = rows[-1]
    require([f["source_id"] for f in rows if f["kind"] in ("Plane", "Origin")] == ["2", "3", "4", "5"]
            and len({f["source_id"] for f in rows}) == len(rows)
            and feature["input_class"] == "moBaseBody_c"
            and feature["properties"]["BaseBodyHead_M_0"] == "102"
            and feature["properties"]["BaseBodyTrailerWord"] == "1")
    body, = doc["geometry"]["bodies"]
    modifier, = (a for a in doc["model"]["attributes"]
                 if a["name"] == "LAST_BODY_MODIFYING_FEATURE_ID.field1")
    require(modifier["target"] == {"entity": {"kind": "body", "value": body["id"]}}
            and modifier["values"] == [{"kind": "integer", "value": int(feature["source_id"])}])

    design = doc["design"]
    scope, = design["scopes"]
    config, = design["configurations"]
    product, = doc["model"]["product_definitions"]
    container, = design["containers"]
    timeline = container["value"]
    require(container["kind"] == "ordered" and timeline["kind"] == "timeline"
            and timeline["rollback"] == {"kind": "end"} and not timeline["folders"]
            and config["name"] == "Default" and config["position"] == 0
            and config["native_ref"] == configuration["id"]
            and not any(config["overrides"].values()) and not config["active_arrangements"]
            and scope["definition"] == config["scope"] == product["id"]
            and scope["roots"] == [timeline["id"]] and scope["active_configuration"] == config["id"]
            and not scope["occurrences"] and not scope["active_arrangements"] and not scope["unproduced"])
    features = {f["native_ref"]: f for f in design["features"]}
    steps = [features[f["id"]] for f in rows if f["kind"] in ("Plane", "Origin", "Imported")]
    members = [{"kind": "feature", "value": f["id"]} for f in steps]
    require(len(features) == len(design["features"]) == len({f["id"] for f in steps}) == 5
            and timeline["members"] == members
            and all(f["suppressed"] == {"kind": "literal", "value": False} for f in steps)
            and all(f["definition"]["operation"]["kind"] == "datum" for f in steps[:-1]))
    operation = steps[-1]["definition"]["operation"]
    require(operation["kind"] == "stored" and operation["value"]["origin"] == {"kind": "imported"}
            and steps[-1]["name"] == feature["name"] and scope["current"] == [{
                "at": {"kind": "after", "value": members[-1]}, "bodies": [body["id"]],
                "poses": [], "status": "current"}])
    require(report["decode_report"]["losses"][1]["message"] ==
            f"feature {steps[-1]['id']}: import options remain unread; current bodies and "
            "native values are retained without a feature body binding.")


def read(report):
    import solidworks_visual

    with open("/input.sldprt", "rb") as source:
        entries = streams(source.read(1024 * 1024 + 1))
    output, audit = Path("/tmp/part.cadir.json"), Path("/tmp/import.json")
    subprocess.run(["/cadmpeg", "convert", "/input.sldprt", "--no-salvage", "--geometry-findings",
                    "--report", audit, "-o", output], check=True, timeout=60, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    require(output.stat().st_size <= 4 * 1024 * 1024 and audit.stat().st_size <= 1024 * 1024)
    other = json.loads(audit.read_bytes())
    require(other["status"] == "ok" and other["refusal"] is None and not other["export"]["losses"]
            and all(other[key] == report[key] for key in ("generator", "decode_report", "check_report")))
    doc = json.loads(output.read_bytes())
    history(doc, report, struct.unpack_from("<I", entries[b"modelstamps"])[0])
    solidworks_visual.verify(doc, entries)
    return doc
