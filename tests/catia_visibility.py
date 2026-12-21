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


def sel(name, *, wide=False, one_based=False, names=NAMES):
    idx = names.index(name)
    return b'\x32' + word(idx + one_based) if wide else bytes((0x34 + idx,))


def entity(identity, name, suffix=b'', wide=False, names=NAMES):
    tag = sel(name, wide=wide, one_based=True, names=names)
    definition = b'\0\x04' + tag + tag + b'\xea' + word(identity) + suffix
    return frame(5, b'\0' + frame(6, definition) + frame(7, b'\xfe'))


def property_packet(flags, *, wide=False):
    return sel('VPGlobal', wide=wide) + b'\x8e\xe9\x84' + bytes((flags, 0x09))


def catalog(names):
    def entry(text):
        data = text.encode('utf-8')
        return (bytes((len(data) + 1,)) if len(data) < 255 else b'\0' + word(len(data))) + data
    count = bytes((0x81 + len(names),)) if len(names) < 80 else bytes((0xd1, len(names)))
    return frame(2, count + b''.join(map(entry, names)))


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


SPLIT_NAMES = NAMES + ('Split', 'CurrentFeature') + tuple(f'Synthetic{i}' for i in range(90)) + ('VPEdge',)


def split_fixture(*, main=PATH[1], current=PATH[2], root_list=(PATH[1], 28),
                  body_list=(PATH[2], 64), hide_at=None, duplicate=False,
                  bad_selector=False, root_class='MechanicalPart', body_class='MechanicalTool'):
    def scalar(key, n):
        return sel(key, names=SPLIT_NAMES) + bytes((0x81 + n,))

    def refs(items):
        # The second value is not a feature reference. Use one matching the
        # target to make it observable if a parser confuses the two fields.
        return (sel('_FtrList') + bytes((0x81 + len(items), 0x81))
                + b''.join(bytes((0x81 + n, 0x81 + PATH[-1])) for n in items))

    def graph(fields):
        return frame(9, b'\x12' + frame(10, fields + b'\xfe'))

    root = scalar('MainTool', main) + scalar('CurrentFeature', current) + refs(root_list)
    if duplicate:
        root += scalar('CurrentFeature', current)
    table = b''.join(entity(i, n, names=SPLIT_NAMES) for i, n in zip(
        (PATH[0], 28, PATH[1], PATH[2]), (root_class, 'MechanicalTool', body_class, 'Split')))
    edge_key = sel('VPEdge', names=SPLIT_NAMES) if not bad_selector else b'\xfd'
    visual = [b'\x81', b'\x83' + edge_key + b'\x8e\xe9\x84\x09\x00' + property_packet(1),
              b'\x81', b'\x81']
    if hide_at is not None:
        visual[hide_at] = b'\x82' + property_packet(9)
    return (table + b'\xde' + frame(8, graph(root) + frame(9, b'\x03')
            + graph(refs(body_list)) + frame(9, b'\x03'))
            + frame(11, b''.join(visual)) + b'\xfe' + catalog(SPLIT_NAMES))


class DatumVisibility(unittest.TestCase):
    def test_main_solid_and_separate_axis_require_exact_membership(self):
        names = NAMES + ('CurrentFeature', 'AxisSystem', 'NUM.DIMM        ', 'VPLine')

        def refs(ids):
            return (sel('_FtrList') + bytes((0x81+len(ids), 0x81))
                    + b''.join(bytes((0x81+i, 0x81)) for i in ids))

        def graph(fields):
            return frame(9, b'\x12' + frame(10, fields + b'\xfe'))

        style = (sel('NUM.DIMM        ', names=names) + b'\x8d\x84\x8f' + sel('VPLine', names=names)
                 + b'\x83\x82\x87\xe6' + bytes(8))

        def check(*, packet=style, target=0, body_list=(68,), current=25,
                  members=(25, 39, 70), hidden=False):
            table = frame(5, b'\x03\xea' + word(7))
            for identity, name in [(11, 'MechanicalPart'), (25, 'GSMTool'), (39, 'HybridBody'),
                                   (68, 'Solid'), (70, 'AxisSystem')]:
                table += entity(identity, name, names=names)
            root = (sel('MainTool') + bytes((0x81+39,)) + sel('CurrentFeature', names=names)
                    + bytes((0x81+current,)) + refs(members))
            other = frame(9, b'\x03')
            links = other + graph(root) + other + graph(refs(body_list)) + other*2
            groups = [b'\x81'] * 6
            groups[target] = b'\x82' + packet
            if hidden:
                groups[4] = b'\x82' + property_packet(9)
            data = table + b'\xde' + frame(8, links) + frame(11, b''.join(groups)) + b'\xfe' + catalog(names)
            check_visibility(data, PATH, datums=(25, 70))

        check()
        for bad in (dict(packet=style[:-1]), dict(target=3), dict(current=68),
                    dict(packet=style[:4] + sel('VPGlobal') + style[5:]),
                    dict(body_list=(68, 70)), dict(members=(25, 39)), dict(hidden=True)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check(**bad)


class SplitVisibility(unittest.TestCase):
    def test_selected_split_ignores_sibling_vpedge(self):
        self.assertIsNone(check_visibility(split_fixture(), PATH, sibling=28))
        self.assertIsNone(check_visibility(split_fixture(hide_at=1), PATH, sibling=28))
        for sibling in (None, PATH[1], 127):
            with self.assertRaises(ValueError):
                check_visibility(split_fixture(), PATH, sibling=sibling)

    def test_all_split_ancestors_respect_noshow(self):
        for ordinal in (0, 2, 3):
            with self.subTest(ordinal=ordinal), self.assertRaisesRegex(ValueError, 'hidden'):
                check_visibility(split_fixture(hide_at=ordinal), PATH, sibling=28)

    def test_split_requires_both_links_and_current_feature(self):
        for invalid in ({'main': 28}, {'current': PATH[1]}, {'root_list': (28,)},
                        {'body_list': (64,)}, {'body_list': (PATH[2], PATH[2])},
                        {'root_list': (PATH[1],)}, {'body_list': (PATH[2], 28)},
                        {'root_list': (PATH[1], PATH[1])}, {'duplicate': True},
                        {'bad_selector': True}, {'body_class': 'HybridBody'},
                        {'root_class': 'MechanicalTool'}):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                check_visibility(split_fixture(**invalid), PATH, sibling=28)


if __name__ == '__main__':
    unittest.main()
