"""Synthetic, stdlib-only CATPrtCont visibility tests."""

from pathlib import Path
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools.catia_visibility import check_visibility


NAMES = ('CATCatalogManager', 'catalogManager', 'catalogLinks', '',
         'MechanicalPart', 'MechanicalTool', 'HybridBody', 'Solid',
         'GSMTool', 'VPGlobal', 'MainTool', '_FtrList', 'DisplayField', 'Pad',
         'Δ synthetic' * 40)
PATH = [11, 39, 68]


def word(n):
    return n.to_bytes(4, 'little')


def frame(kind, data):
    return bytes((0x7c, kind)) + word(len(data) + 6) + data


def sel(name, *, wide=False, one_based=False):
    idx = NAMES.index(name)
    return b'\x32' + word(idx + one_based) if wide else bytes((0x34 + idx,))


def entity(identity, name, suffix=b'', wide=False):
    tag = sel(name, wide=wide, one_based=True)
    definition = b'\0\x04' + tag + tag + b'\xea' + word(identity) + suffix
    return frame(5, b'\0' + frame(6, definition) + frame(7, b'\xfe'))


def property_packet(flags, *, wide=False):
    return sel('VPGlobal', wide=wide) + b'\x8e\xe9\x84' + bytes((flags, 0x09))


def catalog(names):
    def entry(text):
        data = text.encode('utf-8')
        return (bytes((len(data) + 1,)) if len(data) < 255 else b'\0' + word(len(data))) + data
    return frame(2, bytes((0x81 + len(names),)) + b''.join(map(entry, names)))


def fixture(*, body='MechanicalTool', result='Solid', groups=None, names=NAMES,
            main_tool=None, suffix=b'', object_count=4, terminator=b'\xfe'):
    if groups is None:
        groups = [b'\x82' + property_packet(0x09), b'\x81',
                  b'\x82' + property_packet(0x01, wide=True), b'\x81']
    table = (frame(5, b'\x03\xea' + word(7)) + entity(PATH[0], 'MechanicalPart')
             + entity(PATH[1], body, suffix, wide=True) + entity(PATH[2], result))
    if main_tool is None:
        main_tool = sel('MainTool', wide=True, one_based=True) + bytes((0x81 + PATH[1],))
    root = frame(9, b'\x12' + frame(0x0a, main_tool + b'\xfe\xfe'))
    graph = frame(8, frame(9, b'\x03') + root + frame(9, b'\x03') * (object_count - 2))
    return (b'preamble' + table + b'\xde' + graph + frame(0x0b, b''.join(groups))
            + terminator + catalog(names))


class Visibility(unittest.TestCase):
    def test_explicit_and_inherited_show(self):
        self.assertIsNone(check_visibility(fixture(), PATH))
        empty = [b'\x81'] * 4
        self.assertIsNone(check_visibility(fixture(groups=empty), PATH))
        empty[2] = b'\x82' + property_packet(0x08)
        self.assertIsNone(check_visibility(fixture(groups=empty), PATH))

    def test_any_hidden_ancestor_rejects_even_with_other_explicit_show(self):
        for ordinal in range(1, 4):
            with self.subTest(ordinal=ordinal):
                groups = [b'\x82' + property_packet(0xc5)] * 4
                groups[ordinal] = b'\x82' + property_packet(0xcd, wide=True)
                with self.assertRaisesRegex(ValueError, 'hidden'):
                    check_visibility(fixture(groups=groups), PATH)

    def test_ambiguous_or_unknown_visibility(self):
        for group in (b'\x83' + property_packet(0x01) * 2,
                      b'\x82' + sel('VPGlobal') + b'\x81',
                      b'\x82' + sel('VPGlobal') + b'\x8e\xe9\x84\x01',
                      b'\x82\x32' + word(len(NAMES) + 1) + b'\x81',
                      b'\x80' + word(0xffffffff)):
            with self.subTest(group=group), self.assertRaises(ValueError):
                check_visibility(fixture(groups=[b'\x81'] * 3 + [group]), PATH)
        for names in (NAMES + ('VPGlobal',), tuple(n for n in NAMES if n != 'VPGlobal')):
            with self.assertRaises(ValueError):
                check_visibility(fixture(names=names), PATH)

    def test_hybrid_requires_main_tool_reference(self):
        self.assertIsNone(check_visibility(fixture(body='HybridBody', result='Pad'), PATH))
        main = sel('MainTool') + b'\x80' + word(PATH[1])
        listing = sel('_FtrList') + b'\x82\x81' + bytes((0x81 + PATH[1], 0x91))
        self.assertIsNone(check_visibility(fixture(body='HybridBody', main_tool=listing + main), PATH))
        for payload in (b'', main * 2, sel('MainTool') + bytes((0x81 + PATH[2],))):
            with self.assertRaises(ValueError):
                check_visibility(fixture(body='HybridBody', main_tool=payload), PATH)
        with self.assertRaises(ValueError):
            check_visibility(fixture(body='GSMTool'), PATH)

    def test_identity_markers_must_be_unambiguous_and_on_token_boundaries(self):
        for suffix in (b'\x32\xea\x01\0\0\0', b'\xfe\xf6\xea' + word(40) + bytes(11),
                       b'\xea' + word(69)):
            self.assertIsNone(check_visibility(fixture(suffix=suffix), PATH))
        for suffix in (b'\xea' + word(40), b'\xea' + word(PATH[1])):
            with self.assertRaisesRegex(ValueError, 'ambiguous'):
                check_visibility(fixture(suffix=suffix), PATH)
        for ancestors in (PATH[:2], PATH[::-1], [11, 39, 39], [11, 39, 67]):
            with self.assertRaises(ValueError):
                check_visibility(fixture(), ancestors)

    def test_requires_exact_frames_and_positional_cardinalities(self):
        good = fixture()
        for length in range(len(good)):
            with self.assertRaises(ValueError):
                check_visibility(good[:length], PATH)
        for broken in (fixture(groups=[b'\x81'] * 3), fixture(groups=[b'\x81'] * 5),
                       fixture(object_count=3), fixture(object_count=5),
                       fixture(terminator=b'\xff'), good + good):
            with self.assertRaises(ValueError):
                check_visibility(broken, PATH)


if __name__ == '__main__':
    unittest.main()
