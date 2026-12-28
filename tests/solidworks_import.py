"""Synthetic indexed archive and import warning gates; no vendor files."""
from pathlib import Path
import runpy
import struct
import unittest
import zlib

tools = Path(__file__).parents[1] / "tools"
reader = runpy.run_path(str(tools / "solidworks_import.py"))
preview = runpy.run_path(str(tools / "formatlas-cad-preview"))


def package(extra=b"spare"):
    entries = [(b"ModelStamps", struct.pack("<III", 9, 7, 5)),
               (b"_DL_VERSION_10000/DLUpdateStamp", struct.pack("<IH", 7, 0)),
               (b"_MO_VERSION_10000/AssyVisualData", bytes(4)),
               (b"Contents/Config-0-Partition", b"partition"),
               (extra, b"example")]
    entries.extend((str(i).encode(), b"") for i in range(36))
    data = b"part\0\0\0\4"
    directory = b""
    for name, value in entries:
        name = bytes((x >> 4) | ((x & 15) << 4) for x in name)
        payload = zlib.compress(value, wbits=-15)
        fields = struct.pack("<HHHIIIIHH", 20, 6, 8, 0, zlib.crc32(value),
                             len(payload), len(value), len(name), 0)
        directory += b"DIR!\0\0" + fields + bytes(10) + struct.pack("<I", len(data)-8) + name
        data += b"FILE" + fields + name + payload
    directory += bytes(877)
    return (data + directory + b"END!" + struct.pack("<IHHIIH", 0, 41, 41, len(directory),
                                                        len(data)-8, 0) + bytes(473))


class ImportedTests(unittest.TestCase):
    def test_only_one_complete_index_and_configuration(self):
        read = reader["streams"]
        data = package()
        self.assertEqual(read(data)[b"spare"], b"example")
        for value in (data[:-1], data + b"x", package(b"MODELSTAMPS"),
                      package(b"Contents/Config-0-Deltas"), package(b"VirtualComp/1")):
            with self.assertRaises(ValueError):
                read(value)

    def test_matching_local_and_central_crc_is_not_enough(self):
        data = bytearray(package())
        data[8+14] ^= 1
        data[data.index(b"DIR!")+16] ^= 1
        with self.assertRaises(ValueError):
            reader["streams"](data)

    def test_only_exact_history_notes_in_the_import_route(self):
        def note(code, message):
            return {"severity": "warning", "message": message, "code": {"kind": "namespaced",
                    "value": {"namespace": "sldprt", "code": code, "kind": "feature_history_retained"}}}

        layout = note("feature.archive-layout-assumed", "moBaseBody_c: assume feature block tail length 64")
        options = note("feature.imported-options-unread", "target checked against the actual timeline later")
        candidate = preview["imported_notes"]
        self.assertTrue(candidate([layout], measure=True))
        self.assertTrue(candidate([layout, options]))
        self.assertFalse(preview["display_losses"]([layout], "10000", legacy_solid=True))
        for notes in ([], [layout], [options, layout], [layout, layout], [layout, options, options],
                      [layout, dict(options, severity="error")], [dict(layout, message="other"), options]):
            self.assertFalse(candidate(notes))


if __name__ == "__main__":
    unittest.main()
