"""Synthetic, stdlib-only CATPrtCont visibility tests."""

from pathlib import Path
from struct import pack
import sys
import unittest

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools.catia_cgm import Shell
from tools.catia_visibility import (_PLACED_HEADER, _R21_HEADER, _Reader, _graph_fields, _linked_brp,
                                    _linked_visual, _material_row, _unique_entities, check_visibility)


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


def entity(identity, name, suffix=b'', wide=False, names=NAMES, trailer=b''):
    tag = sel(name, wide=wide, one_based=True, names=names)
    definition = b'\0\x04' + tag + tag + b'\xea' + word(identity) + suffix
    return frame(5, b'\0' + frame(6, definition) + frame(7, b'\xfe') + trailer)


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


def short_sleeve_fixture(*, result=170, profile_owner=101, profile_key=70, relation_fields=False,
                         length_owner=91, styles=None):
    nodes = {1: ('CATCatalogManager', None), 2: ('MechanicalPart', None), 3: ('GSMTool', 2),
             4: ('MechanicalTool', 2), 5: ('DefaultValuesBag', None), 6: ('MechanicalPartProperties', 2),
             45: ('RelationSet', 2), 70: ('PRTSketch', 4), 71: ('SolveManager', 70),
             72: ('SketchSupport', 70), 91: ('ConstraintDYS', 70), 92: ('LENGTH', length_owner),
             93: ('ConstraintDYS', 70), 94: ('LENGTH', 93), 95: ('2DLine', 70),
             96: ('ConstraintDYS', 70), 97: ('2DPoint', 70), 112: ('LENGTH', 113),
             113: ('ConstraintDYS', 70), 189: ('DesignTable', 5), 201: ('String', 2)}

    def series(start, owner, *kinds):
        nodes.update((i, (kind, owner)) for i, kind in enumerate(kinds, start))

    series(7, 6, 'VOLUME', 'AREA', 'MASS')
    for i in (10, 12, 14):
        series(i, 2, 'GSMPlane')
        series(i+1, i, 'GSMInternal')
    series(73, 72, '2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection')
    series(76, 70, '2DPoint', *['2DLine']*4, *['2DPoint']*3, *['ConstraintDYS']*5)
    series(101, 4, 'Shaft')
    series(102, 101, 'Solid', 'Profile', 'ANGLE', 'ANGLE', 'LENGTH', 'LENGTH', 'MFparameter', 'MFparameter')
    nodes[103] = ('Profile', profile_owner)
    series(190, 189, 'Integer', 'Boolean', 'DTTextSheet')
    fields = {2: dict(MainTool=4, CurrentFeature=result, MaterialLiteral=201, _PartProperties=6,
                      _FtrList=(10, 12, 14, 3, 4, 6, 45, 201), _DefaultValuesObject=5, _ReferencePlanes=(10, 12, 14)),
              4: dict(_FtrList=(70, 101, 114, 170), ResultOUT=[170]),
              6: dict(_FtrList=(7, 9, 8), Volume=7, WetArea=8, Mass=9, ResultIN=[4]),
              101: dict(StartAngle=105, EndAngle=104, ThickThin1=106, ThickThin2=107, Profile=103,
                        _FtrList=(102, 104, 105, 103, 106, 107, 108, 109), ResultOUT=102),
              103: dict(ProfileList=(70,))}
    if relation_fields:
        fields[45] = dict(_FtrList=(201,))
    for i, prior in ((114, 101), (170, 114)):
        series(i, 4, 'Thread')
        series(i+1, i, 'Solid', *['LENGTH']*5, 'String', 'String', 'LENGTH', 'Boolean')
        for face in (i+11, i+14):
            series(face, i, 'FeatureRSUR')
            series(face+1, face, 'BrpRsur')
            series(face+2, face+1, 'ShortBrpLocation')
        series(i+17, i, 'MFparameter', 'MFparameter')
        fields[i] = dict(zip(('ResultOUT', 'Diameter', 'Depth', 'Pitch', 'SupportDiameter', 'SupportDepth',
                              'ThreadDescription', 'StandardType', 'InternalDiameter', 'RotationSide',
                              'FaceSupport', 'FaceLimit'), (i+n for n in (*range(1, 12), 14))),
                         ResultIN=[prior], _FtrList=tuple(i+n for n in (*range(1, 12), 14, 17, 18)))
    fields[170]['StandardTable'] = 189
    offsets = dict(vertical_offset=b'\x87\xe6'+bytes(8), center_offset=b'\x87\xe6'+bytes(8),
                   vertical_callout_offset=b'\x87\xe8')
    visuals = {4: dict(VPMesh=bytes.fromhex('8eeb840183aad6')),
               70: dict(VPLine=bytes.fromhex('8eeb8401ffffff'), VPGlobal=bytes.fromhex('8eea84cdff00')),
               **dict.fromkeys((91, 93, 113), offsets)}
    for i, (kind, _) in nodes.items():
        if kind == 'GSMPlane':
            visuals[i] = dict(VPGlobal=bytes.fromhex('8ee9840900'), FromArtToShape=b'\x83\x82')
        elif kind.startswith('2D') or kind == 'SketchSupport':
            visuals[i] = dict(VPGlobal=bytes.fromhex('8eea84c4ff00'), FromArtToShape=b'\x83\x82')
    for i, keys in (styles or {}).items():
        visuals[i] = {key: (b'\x81' if key == 'VPGlobal' else offsets[key]) for key in keys}
    names = tuple(dict.fromkeys((*NAMES, *(kind for kind, _ in nodes.values()),
                                *(k for f in (*fields.values(), *visuals.values()) for k in f))))

    def key(name):
        return sel(name, wide=True, one_based=True, names=names)

    def ref(i):
        return bytes((0x81+i,)) if i < 80 else bytes((0xd1, i))

    def storage(i):
        return b'\x80' + word(0x12340000+i)

    def value(owner, name, data):
        if isinstance(data, tuple):
            return ref(len(data)) + b'\x81' + b''.join(
                ref(i) + (storage(profile_key if owner == 103 else i)
                          if owner in (2, 4, 103) and name != '_ReferencePlanes' else ref(0)) for i in data)
        if isinstance(data, list):
            return b'\xfd' + ref(data[0]) + key('ResultOUT')
        return ref(data)

    entities, graph, visual = [], [], []
    for i, (kind, owner) in sorted(nodes.items()):
        extra_byte = i in (3, 4, 45, 70, 101, 114, 170)
        suffix = bytes(6+extra_byte) + storage(i) + (b'\x03\x82\x3a\x82' if i == 2 else b'\x03\x82')
        entities.append(entity(i, kind, suffix, wide=True, names=names))
        if owner is None:
            head = b'\x04\x01\x82'
        elif i in (3, 4, 101, 103, 114, 170):
            head = b'\x54\x01\x82' + ref(owner) + b'\x83'
        else:
            head = b'\x14\x01\x82' + ref(owner)
        graph.append(frame(9, head + frame(10, b''.join(key(k)+value(i, k, v)
                                                         for k, v in fields.get(i, {}).items()) + b'\xfe')))
        style = visuals.get(i, {})
        visual.append(ref(len(style)) + b''.join(key(k)+v for k, v in style.items()))
    body = (frame(12, b'') + ref(201) + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(graph)) + frame(11, b''.join(visual)) + b'\xfe')
    return _R21_HEADER + word(len(_R21_HEADER)+4+len(body)) + body + catalog(names)


class ShortSleeveVisibility(unittest.TestCase):
    def test_short_graph_is_explicit_and_checks_links_and_secondary_keys(self):
        data = short_sleeve_fixture()
        for flags in ({}, dict(root_style=True)):
            check_visibility(data, [2, 4, 170], r21=True, sleeve=True, short_graph=True, **flags)
        with self.assertRaises(ValueError):
            check_visibility(data, [2, 4, 170], r21=True, sleeve=True)
        for change in (dict(result=114), dict(profile_key=101), dict(profile_owner=114),
                       dict(relation_fields=True), dict(length_owner=93)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                check_visibility(short_sleeve_fixture(**change), [2, 4, 170], r21=True, sleeve=True, short_graph=True)

    def test_offset_fields_belong_to_only_three_constraints(self):
        offsets = ('vertical_offset', 'center_offset', 'vertical_callout_offset')
        for styles in ({91: ()}, {93: offsets[:-1]}, {113: (*offsets, 'VPGlobal')}, {84: offsets}):
            with self.subTest(styles=styles), self.assertRaises(ValueError):
                check_visibility(short_sleeve_fixture(styles=styles), [2, 4, 170],
                                 r21=True, sleeve=True, short_graph=True)


class Visibility(unittest.TestCase):
    def test_sleeve_secondary_keys_belong_to_each_specific_child(self):
        key = 0x12345678
        data = b'\x12' + frame(10, sel('_FtrList') + b'\x83\x81\x84\x80' + word(key)
                               + b'\x85\x80' + word(key+1) + b'\xfe')

        def fields(keys):
            return _graph_fields(_Reader(data, 0, len(data)), NAMES, {'_FtrList': tuple},
                                 exact=True, secondary=keys)

        self.assertEqual(fields({3: key, 4: key+1}), {'_FtrList': (3, 4)})
        for changed in ({3: key+1, 4: key}, {3: key}, {3: key, 4: key}):
            with self.assertRaises(ValueError):
                fields(changed)

    def test_material_identity_follows_both_selectors_not_reference_bytes(self):
        data = bytes.fromhex("000032010000003202000000ea7f0000008012345678008050ea4caf80c0")
        row = (0, [(127, 12), (3229658956, 25)])
        catalog = ['String', 'Material']
        with self.assertRaises(ValueError):
            _unique_entities([row])
        self.assertEqual(_unique_entities([_material_row(data, row, catalog)]), {127: (0, 0, 12)})
        with self.assertRaises(ValueError):
            _material_row(data, row, catalog[::-1])
        with self.assertRaises(ValueError):
            _unique_entities([_material_row(data, (0, row[1][1:]), catalog)])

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


def history_builder(names):
    entities, objects = [], []

    def key(name):
        return sel(name, names=names)

    def ref(i):
        return bytes([0x81+i]) if i < 80 else b'\x80' + word(i)

    def members(*ids, role='_FtrList'):
        return key(role) + ref(len(ids)) + b'\x81' + b''.join(ref(i)+b'\x81' for i in ids)

    def node(name, parent, fields=b''):
        entities.append(entity(len(entities)+1, name, b'\x03\x82', names=names))
        head = b'\x14\x01\x82' + ref(parent) if parent else b'\x04\x01\x82'
        objects.append(frame(9, head + frame(10, fields + b'\xfe')))

    return entities, objects, key, ref, members, node


def fillet_fixture(*, current=19, prior=17, link='ResultOUT', owner=5, output=20, origin=16,
                   terminal_owner=8, scalar=b'\xe6', target=19, flags=1):
    """A Solid -> Pocket -> EdgeFillet history with separate datums."""
    names = NAMES + ('GSMPlane', 'MechanicalPartProperties', 'TTRSSet', 'CATTPSSet',
                     'AxisSystem', 'GSMPoint', 'GSMExtract', 'GSMAssemble', 'Pocket',
                     'EdgeFillet', 'CATMmrTTRS', 'CurrentFeature', '_ReferencePlanes',
                     'ResultIN', 'ResultOUT', 'Profile', 'PRTSketch', 'SketchSupport',
                     'ProfileList', 'AbsoluteAxis', 'OriginElts', 'LENGTH', 'Real')
    entities, objects, key, ref, members, node = history_builder(names)

    node('MechanicalPart', None, key('MainTool') + ref(5) + key('CurrentFeature') + ref(current)
         + members(*range(2, 11)) + members(2, 3, 4, role='_ReferencePlanes'))
    for _ in range(3):
        node('GSMPlane', 1)
    node('HybridBody', 1, members(15, 16, 17, 19))
    node('MechanicalPartProperties', 1)
    node('GSMTool', 1, members(11, 12, 13, 14))
    node('TTRSSet', 1, members(36))
    entities.append(frame(5, b'\x03' + key('CATTPSSet')*2 + b'\xea' + word(9)))
    objects.append(frame(9, b'\x10'))
    node('AxisSystem', 1, members(*range(24, 36)))
    for kind in ('GSMPoint', 'GSMExtract', 'GSMExtract', 'GSMAssemble'):
        node(kind, 7)
    node('Solid', 5)
    node('GSMPoint', 5)
    node('Pocket', 5, members(18, 21, 22) + key('Profile') + ref(21)
         + key('ResultIN') + ref(15) + key('ResultOUT') + ref(18))
    node('Solid', 17)
    node('EdgeFillet', owner, members(20) + key('ResultIN') + b'\xfd' + ref(prior)
         + key(link) + key('ResultOUT') + ref(output))
    node('Solid', 19)
    node('Profile', 17, members(22, role='ProfileList'))
    node('PRTSketch', 17, members(23) + key('AbsoluteAxis') + ref(23))
    node('SketchSupport', 22, members(origin, role='OriginElts'))
    for kind in ['LENGTH']*3 + ['Real']*9:
        node(kind, 10)
    # EA can look like another delimiter inside a finite binary64 field.
    entities.append(frame(5, b'\x03' + key('CATMmrTTRS')*2 + b'\xea' + word(36)
                          + scalar + b'\xea' + word(37) + bytes(3)))
    objects.append(frame(9, b'\x10' + ref(terminal_owner) + ref(1) + key('DisplayField')*2
                         + b'\x81\x81\0'))
    groups = [b'\x81'] * len(objects)
    groups[target-1] = b'\x82' + property_packet(flags)
    return (b''.join(entities) + b'\xde' + frame(8, b''.join(objects))
            + frame(11, b''.join(groups)) + b'\xfe' + catalog(names))


class FilletVisibility(unittest.TestCase):
    def test_feature_result_links_and_owner_must_agree(self):
        def check(**changes):
            check_visibility(fillet_fixture(**changes), [1, 5, 19], datums=(7, 10), mixed=True)

        check()
        for bad in (dict(current=17), dict(prior=15), dict(link='ResultIN'), dict(owner=1),
                    dict(output=18), dict(terminal_owner=9), dict(origin=11),
                    dict(scalar=b'\x81'), dict(flags=2)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check(**bad)
        for ident in (1, 5, 7, 10, 19):
            with self.subTest(hidden=ident), self.assertRaises(ValueError):
                check(target=ident, flags=9)


def placed_fixture(*, current=22, prior=12, output=15, owner=14, origin=20,
                   target=14, packet=None, later='GSMPoint', coord=26, offset=0):
    """Pad and fillet followed by four construction points and three triads."""
    names = NAMES + ('GSMPlane', 'MechanicalPartProperties', 'TTRSSet', 'CATTPSSet',
                     'DefaultValuesBag', 'AxisSystem', 'GSMPoint', 'GSMPointCenter',
                     'EdgeFillet', 'CstEdgeRibbon', 'CurrentFeature', '_ReferencePlanes',
                     '_PartProperties', '_DefaultValuesObject', 'ResultIN', 'ResultOUT',
                     'ConicRatio', 'RibbonList', 'TypeObject', '_Coord', '_Origin',
                     'LENGTH', 'Real', 'CATTPSToleranceWithDRF', 'NUM.DINC', 'TPSTolNumDisplay',
                     'CATTPSCapture', 'TPSManageHideShowBody')
    entities, objects, key, ref, members, node = history_builder(names)

    def annotation(name):
        entities.append(frame(5, b'\x03' + key(name)*2 + b'\xea' + word(len(entities)+1)))
        objects.append(frame(9, b'\x10'))

    node('MechanicalPart', None, key('MainTool') + ref(5) + key('CurrentFeature') + ref(current)
         + key('_PartProperties') + ref(6) + key('_DefaultValuesObject') + ref(23)
         + members(*range(2, 12)) + members(2, 3, 4, role='_ReferencePlanes'))
    for _ in range(3):
        node('GSMPlane', 1)
    node('HybridBody', 1, members(12, 14, 19, 20, 21, 22))
    node('MechanicalPartProperties', 1, key('ResultIN') + ref(5))
    node('TTRSSet', 1)
    for i, point in enumerate((origin, 21, 22)):
        values = range(28+i*12, 40+i*12)
        node('AxisSystem', 1, members(*values) + members(*values, role='_Coord')
             + key('_Origin') + ref(point))
    annotation('CATTPSSet')
    node('Pad', 5, members(13) + key('ResultOUT') + ref(13))
    node('Solid', 12)
    node('EdgeFillet', 5, members(15, 16, 17) + key('ResultIN') + b'\xfd' + ref(prior)
         + key('ResultOUT')*2 + ref(output) + key('ConicRatio') + ref(16)
         + members(17, role='RibbonList'))
    node('Solid', owner)
    node('Real', 14)
    node('CstEdgeRibbon', 14)
    annotation('CATTPSToleranceWithDRF')
    for i in range(4):
        node(later if i == 3 else 'GSMPoint', 5, key('TypeObject') + ref(coord if i == 2 else 24+i))
    node('DefaultValuesBag', None)
    for i in range(4):
        node('GSMPointCenter', 19+i)
    for axis in (8, 9, 10):
        for kind in ['LENGTH']*3 + ['Real']*9:
            node(kind, axis)
    annotation('CATTPSCapture')
    groups = [b'\x81']*len(objects)
    groups[17] = (b'\x82' + key('NUM.DINC') + b'\x8d\x84\x8f' + key('TPSTolNumDisplay')
                  + b'\x83\x82\x87\xe6' + bytes(8))
    groups[-1] = (b'\x83' + key('TPSManageHideShowBody') + b'\x83\x81'
                  + b'\x32' + word(len(names)) + b'\x83\x81')
    groups[target-1] = packet or (b'\x82' + property_packet(1))
    body = (frame(12, b'') + b'\xe3\x1a' + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(objects)) + frame(11, b''.join(groups)) + b'\xfe')
    return _PLACED_HEADER + word(len(_PLACED_HEADER)+4+len(body)+offset) + body + catalog(names)


def drilled_fixture(*, prior=12, origin=19, owner=16, marker=b'\xe2\x2e', hidden=0):
    """Pad, fillet, chamfer, in-work point and its axis system."""
    names = NAMES + ('GSMPlane', 'MechanicalPartProperties', 'TTRSSet', 'CATTPSSet',
                     'DefaultValuesBag', 'AxisSystem', 'GSMPoint', 'GSMPointCenter',
                     'EdgeFillet', 'CstEdgeRibbon', 'Chamfer', 'ChamferRibbon',
                     'CurrentFeature', '_ReferencePlanes', '_PartProperties',
                     '_DefaultValuesObject', 'ResultIN', 'ResultOUT', 'ConicRatio',
                     'RibbonList', 'TypeObject', '_Coord', '_Origin', 'LENGTH', 'Real',
                     '2DPoint', 'TPSManufacturingConsumable', 'VPPoint')
    entities, objects, key, ref, members, node = history_builder(names)
    node('MechanicalPart', None, key('MainTool') + ref(5) + key('CurrentFeature') + ref(19)
         + key('_PartProperties') + ref(6) + key('_DefaultValuesObject') + ref(21)
         + members(*range(2, 10)) + members(2, 3, 4, role='_ReferencePlanes'))
    for _ in range(3):
        node('GSMPlane', 1)
    node('HybridBody', 1, members(10, 12, 16, 19))
    node('MechanicalPartProperties', 1, key('ResultIN') + ref(5))
    node('TTRSSet', 1)
    values = range(22, 34)
    node('AxisSystem', 1, members(*values) + members(*values, role='_Coord') + key('_Origin') + ref(origin))
    entities.append(frame(5, b'\x03' + key('CATTPSSet')*2 + b'\xea' + word(9)))
    objects.append(frame(9, b'\x10'))
    node('Pad', 5, members(11) + key('ResultOUT') + ref(11))
    node('Solid', 10)
    node('EdgeFillet', 5, members(13, 14, 15) + key('ResultIN') + b'\xfd' + ref(10)
         + key('ResultOUT')*2 + ref(13) + key('ConicRatio') + ref(14) + members(15, role='RibbonList'))
    node('Solid', 12)
    node('Real', 12)
    node('CstEdgeRibbon', 12)
    node('Chamfer', 5, members(17, 18) + key('ResultIN') + b'\xfd' + ref(prior)
         + key('ResultOUT')*2 + ref(17) + members(18, role='RibbonList'))
    node('Solid', 16)
    node('ChamferRibbon', owner)
    node('GSMPoint', 5, key('TypeObject') + ref(20))
    node('GSMPointCenter', 19)
    node('DefaultValuesBag', None)
    for kind in ['LENGTH']*3 + ['Real']*9:
        node(kind, 8)
    node('2DPoint', 1)
    groups = [b'\x81']*len(objects)
    groups[-1] = b'\x82' + key('TPSManufacturingConsumable') + b'\x8e\xec\x84\x05\xff\xff\xff\x07'
    groups[18] = b'\x82' + key('VPPoint') + b'\x87\xe6' + bytes(8)
    if hidden:
        groups[hidden-1] = b'\x82' + property_packet(9)
    body = (frame(12, b'') + marker + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(objects)) + frame(11, b''.join(groups)) + b'\xfe')
    return _PLACED_HEADER + word(len(_PLACED_HEADER)+4+len(body)) + body + catalog(names)


class PlacedVisibility(unittest.TestCase):
    def check(self, **kw):
        check_visibility(placed_fixture(**kw), [1, 5, 14], datums=(8, 9, 10), mixed=True)

    def test_feature_chain_is_separate_from_last_datum(self):
        self.check()
        for change in (dict(current=14), dict(prior=13), dict(output=16), dict(owner=12),
                       dict(origin=19), dict(later='Pad'), dict(coord=25), dict(offset=1)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.check(**change)

    def test_chamfer_requires_the_single_axis_dialect_and_visible_output(self):
        def verify(**change):
            check_visibility(drilled_fixture(**change), [1, 5, 16], datums=(8,), mixed=True)

        verify()
        for change in (dict(prior=10), dict(origin=20), dict(owner=12), dict(marker=b'\xe3\x1a')):
            with self.subTest(change=change), self.assertRaises(ValueError):
                verify(**change)
        for ident in (1, 5, 8, 16, 17):
            with self.subTest(hidden=ident), self.assertRaisesRegex(ValueError, 'hidden'):
                verify(hidden=ident)

    def test_result_and_datum_visibility_is_scoped(self):
        hidden = b'\x82' + property_packet(9)
        self.check(target=12, packet=hidden)
        for target in (1, 5, 14, 15, 8, 9, 10):
            with self.subTest(target=target), self.assertRaisesRegex(ValueError, 'hidden'):
                self.check(target=target, packet=hidden)
        for packet in (b'\x82' + property_packet(2), b'\x83' + property_packet(1)*2,
                       b'\x82' + sel('DisplayField') + b'\x81'):
            with self.assertRaises(ValueError):
                self.check(packet=packet)


def planar_fixture(*, main=3, current=15, result=16, owner=3, extra=False, hidden=0,
                   pad=False, profile=15, output=17, sketch_flags=0xcd, socket=False, prior=None):
    names = NAMES + ('DefaultValuesBag', 'MechanicalPartProperties', 'VOLUME', 'AREA', 'MASS',
                     'GSMPlane', 'GSMInternal', 'CurrentFeature', '_DefaultValuesObject',
                     '_PartProperties', '_ReferencePlanes', 'ResultIN', 'Volume', 'WetArea',
                     'Mass', 'TypeObject', 'FromArtToShape')
    if pad or socket:
        names += ('PRTSketch', 'Axis1', 'Limit', 'RelationSymetric', 'Profile', 'LENGTH',
                  'MFparameter', 'Direction', 'ResultOUT', 'EndLimit', 'StartLimit', 'SymRel',
                  'ThickThin1', 'ThickThin2', 'ProfileList', 'VPLine')
    if socket:
        names += ('Pocket', 'SolveManager', 'SketchSupport', '2DAxis_Origin', 'AbsoluteAxis',
                  'Geometries', 'OutputGeoms', 'bloc_children')
        steps = tuple(range(15, 90, 15))
    entities, objects, key, ref, members, node = history_builder(names)
    node('CATCatalogManager', None)
    node('MechanicalPart', None, key('MainTool') + ref(main) + key('CurrentFeature') + ref(current)
         + key('_DefaultValuesObject') + ref(4) + key('_PartProperties') + ref(5)
         + (members(9, 11, 13, 3, 5) if pad or socket else members(9, 11, 13, 3, 5, 15))
         + members(9, 11, 13, role='_ReferencePlanes'))
    node('HybridBody', 2, members(*steps) if socket else members(result))
    node('DefaultValuesBag', None)
    node('MechanicalPartProperties', 2, members(6, 8, 7) + key('ResultIN') + ref(3)
         + key('Volume') + ref(6) + key('WetArea') + ref(7) + key('Mass') + ref(8))
    for kind in ('VOLUME', 'AREA', 'MASS'):
        node(kind, 5)
    for i in (10, 12, 14):
        node('GSMPlane', 2, key('TypeObject') + ref(i))
        node('GSMInternal', i-1)
    if socket:
        for j, i in enumerate(steps):
            ids = (i+1, i+2, i+3, i+4, i+5, i+6, i+7, i+8)
            roles = ('ResultOUT', 'Direction', 'EndLimit', 'StartLimit', 'SymRel', 'Profile',
                     'ThickThin1', 'ThickThin2')
            fields = members(*range(i+1, i+12)) + b''.join(key(k)+ref(v) for k, v in zip(roles, ids))
            if j:
                parent = prior if j == 4 and prior is not None else steps[j-1]
                fields += key('ResultIN') + b'\xfd' + ref(parent) + key('ResultOUT')
            node('Pad' if j < 3 else 'Pocket', 3, fields)
            for kind in ('Solid', 'Axis1', 'Limit', 'Limit', 'RelationSymetric'):
                node(kind, i)
            node('Profile', i, members(i+11, role='ProfileList'))
            for kind in ('LENGTH', 'LENGTH', 'MFparameter', 'MFparameter'):
                node(kind, i)
            node('PRTSketch', i, members(i+12, i+13) + key('SolveManager') + ref(i+12)
                 + key('AbsoluteAxis') + ref(i+13) + key('Geometries') + b'\xfd'
                 + ref(i+12) + key('OutputGeoms') + members(i+14, role='bloc_children'))
            node('SolveManager', i+11)
            node('SketchSupport', i+11)
            node('2DAxis_Origin', i+13)
    elif pad:
        node('PRTSketch', 16)
        node('Pad', 3, members(15, *range(17, 27)) + key('ResultOUT') + ref(output)
             + key('Direction') + ref(18) + key('EndLimit') + ref(19) + key('StartLimit') + ref(20)
             + key('SymRel') + ref(21) + key('Profile') + ref(22)
             + key('ThickThin1') + ref(23) + key('ThickThin2') + ref(24))
        node('Solid', owner)
        for kind in ('Axis1', 'Limit', 'Limit', 'RelationSymetric'):
            node(kind, 16)
        node('Profile', 16, members(profile, role='ProfileList'))
        for kind in ('LENGTH', 'LENGTH', 'MFparameter', 'MFparameter'):
            node(kind, 16)
    else:
        node('GSMTool', 2, members(16) if extra else b'')
        node('Solid', owner)
    groups = [b'\x81']*len(entities)
    shape = key('FromArtToShape') + b'\x83\x82'
    for i in (9, 11, 13):
        groups[i-1] = b'\x83' + key('VPGlobal') + b'\x8e\xe9\x84\x09\0' + shape
    if pad or socket:
        sketch = (b'\x83' + key('VPLine') + b'\x8e\xeb\x84\x01\xff\xff\xff'
                  + key('VPGlobal') + b'\x8e\xea\x84' + bytes([sketch_flags, 255, 0]))
        if socket:
            for i in steps:
                groups[i+10] = sketch
                groups[i+12] = groups[i+13] = b'\x83' + key('VPGlobal') + b'\x8e\xea\x84\xc4\xff\0' + shape
        else:
            groups[14] = sketch
    else:
        groups[14] = b'\x82' + key('VPGlobal') + b'\x8e\xea\x84\xc4\xff\0'
        groups[15] = b'\x82' + shape
    if hidden:
        groups[hidden-1] = b'\x82' + property_packet(9)
    high = bytes([0xd1, len(entities)]) if socket else ref(len(entities))
    body = (frame(12, b'') + high + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(objects)) + frame(11, b''.join(groups)) + b'\xfe')
    return _R21_HEADER + word(len(_R21_HEADER)+4+len(body)) + body + catalog(names)


def box_fixture(*, owner=3, profile=16, output=17, flags=0xc4, sketch_flags=0xcd):
    names = NAMES + ('DefaultValuesBag', 'MechanicalPartProperties', 'VOLUME', 'AREA', 'MASS',
                     'GSMPlane', 'GSMInternal', 'CurrentFeature', '_DefaultValuesObject',
                     '_PartProperties', '_ReferencePlanes', 'ResultIN', 'Volume', 'WetArea',
                     'Mass', 'TypeObject', 'FromArtToShape', 'PRTSketch', 'Axis1', 'Limit',
                     'RelationSymetric', 'Profile', 'LENGTH', 'MFparameter', 'Direction',
                     'ResultOUT', 'EndLimit', 'StartLimit', 'SymRel', 'ThickThin1', 'ThickThin2',
                     'ProfileList', 'VPMesh')
    entities, objects, key, ref, members, node = history_builder(names)
    node('CATCatalogManager', None)
    node('MechanicalPart', None, key('MainTool') + ref(4) + key('CurrentFeature') + ref(17)
         + key('_DefaultValuesObject') + ref(5) + key('_PartProperties') + ref(6)
         + members(10, 12, 14, 3, 4, 6) + members(10, 12, 14, role='_ReferencePlanes'))
    node('GSMTool', 2, members(16))
    node('MechanicalTool', 2, members(17) + key('ResultOUT') + b'\xfd' + ref(output) + key('ResultOUT'))
    node('DefaultValuesBag', None)
    node('MechanicalPartProperties', 2, members(7, 9, 8) + key('ResultIN') + b'\xfd' + ref(4)
         + key('ResultOUT') + key('Volume') + ref(7) + key('WetArea') + ref(8) + key('Mass') + ref(9))
    for kind in ('VOLUME', 'AREA', 'MASS'):
        node(kind, 6)
    for i in (11, 13, 15):
        node('GSMPlane', 2, key('TypeObject') + ref(i))
        node('GSMInternal', i-1)
    node('PRTSketch', owner)
    node('Pad', 4, members(*range(18, 27)) + key('ResultOUT') + ref(18)
         + key('Direction') + ref(19) + key('EndLimit') + ref(20) + key('StartLimit') + ref(21)
         + key('SymRel') + ref(22) + key('Profile') + ref(23)
         + key('ThickThin1') + ref(24) + key('ThickThin2') + ref(25))
    for kind in ('Solid', 'Axis1', 'Limit', 'Limit', 'RelationSymetric'):
        node(kind, 17)
    node('Profile', 17, members(profile, role='ProfileList'))
    for kind in ('LENGTH', 'LENGTH', 'MFparameter'):
        node(kind, 17)
    groups = [b'\x81'] * len(entities)
    for i in (10, 12, 14):
        groups[i-1] = b'\x83' + property_packet(9)[:-1] + b'\0' + key('FromArtToShape') + b'\x83\x82'
    groups[3] = (b'\x83' + key('VPGlobal') + b'\x8e\xea\x84' + bytes([flags, 255, 1])
                 + key('VPMesh') + b'\x8e\xec\x84\3\xc3\xc3\xc3\0')
    groups[15] = b'\x82' + key('VPGlobal') + b'\x8e\xea\x84' + bytes([sketch_flags, 255, 0])
    body = (frame(12, b'') + ref(len(entities)+1) + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(objects)) + frame(11, b''.join(groups)) + b'\xfe')
    return _R21_HEADER + word(len(_R21_HEADER)+4+len(body)) + body + catalog(names)


def thin_fixture(*, current=44, material=60, output=45, solid_owner=44, sketch=16,
                 body_token=None, show_at=None, sketch_flags=0xcd, offset=0.):
    planes = (10, 12, 14)
    sketch_members = (17, 18, *range(22, 36), 39, 43)
    pad_members = (45, 53, 46, 49, 54, 52, 56, 57, 58, 59)
    nodes = {
        1: ('CATCatalogManager', None), 2: ('MechanicalPart', None), 3: ('GSMTool', 2),
        4: ('MechanicalTool', 2), 5: ('DefaultValuesBag', None), 6: ('MechanicalPartProperties', 2),
        7: ('VOLUME', 6), 8: ('AREA', 6), 9: ('MASS', 6), 16: ('PRTSketch', 3),
        17: ('SolveManager', 16), 18: ('SketchSupport', 16), 19: ('2DAxis_Origin', 18),
        20: ('2DAxis_HDirection', 18), 21: ('2DAxis_VDirection', 18),
        38: ('LENGTH', 39), 39: ('ConstraintDYS', 16), 42: ('LENGTH', 43), 43: ('ConstraintDYS', 16),
        44: ('Pad', 4), 45: ('Solid', solid_owner), 46: ('Limit', 44), 47: ('PrismLimitType', 46),
        48: ('LENGTH', 46), 49: ('Limit', 44), 50: ('PrismLimitType', 49), 51: ('LENGTH', 49),
        52: ('Profile', 44), 53: ('Axis1', 44), 54: ('RelationSymetric', 44), 55: ('Boolean', 54),
        56: ('LENGTH', 44), 57: ('LENGTH', 44), 58: ('MFparameter', 44), 59: ('MFparameter', 44),
        60: ('String', 4),
    }
    for i in planes:
        nodes.update({i: ('GSMPlane', 2), i+1: ('GSMInternal', i)})
    for start, end, kind in ((22, 26, '2DLine'), (26, 30, '2DPoint'), (30, 36, 'ConstraintDYS')):
        nodes.update((i, (kind, 16)) for i in range(start, end))
    fields = {
        2: dict(MainTool=4, CurrentFeature=current, _FtrList=(*planes, 3, 4, 6),
                _ReferencePlanes=planes, _PartProperties=6, _DefaultValuesObject=5),
        3: dict(_FtrList=(16,)),
        4: dict(_FtrList=(44, 60), MaterialLiteral=material, ResultOUT=[44, 'ResultOUT']),
        6: dict(_FtrList=(7, 9, 8), ResultIN=[4, 'ResultOUT'], Volume=7, WetArea=8, Mass=9),
        16: dict(_FtrList=sketch_members, SolveManager=17, AbsoluteAxis=18, CurrentAxis=18,
                 bloc_children=(22, 21, 23, 20, 24, 25, 19), Geometries=[17, 'OutputGeoms']),
        18: dict(_FtrList=(19, 20, 21), GenerElts=10),
        44: dict(_FtrList=pad_members, ResultOUT=output, Direction=53, EndLimit=46, StartLimit=49,
                 SymRel=54, Profile=52, ThickThin1=56, ThickThin2=57),
        52: dict(ProfileList=(sketch,)),
        **{i: dict(TypeObject=i+1) for i in planes},
    }
    styles = {4: [('VPMesh', '8eeb8401414141')], 16: [('VPGlobal', f'8eea84{sketch_flags:02x}ff00')]}
    for i in planes:
        styles[i] = [('VPGlobal', '8ee9840900'), ('FromArtToShape', '8382')]
    for i in range(18, 22):
        styles[i] = [('VPGlobal', '8eea84e6ff00' if i == 19 else '8eea84c4ff00'), ('FromArtToShape', '8382')]
    for i in range(22, 30):
        styles[i] = [('VPLine', '8eed8419ffffff0102') if i < 26 else ('VPPoint', '8eec84058c8c8c08'),
                     ('VPGlobal', '8eea84e6ff00')]
    for i in (39, 43):
        styles[i] = [('vertical_callout_offset', '87e8'), ('center_offset', '87e6'+pack('<d', offset).hex()),
                     ('vertical_offset', '87e6'+'00'*8)]
    if show_at is not None:
        styles.setdefault(show_at, []).append(('VPGlobal', '8ee9840900'))
    names = tuple(dict.fromkeys((*NAMES, *(n for n, _ in nodes.values()), 'OutputGeoms',
                                 *(k for f in fields.values() for k in f),
                                 *(k for group in styles.values() for k, _ in group))))

    def key(name):
        return sel(name, names=names)

    def ref(i):
        return bytes((0x81+i,))

    keys = {i: 0x123400+i for i in (3, 4, 6, *planes, 16, 44, 60)}

    def value(role, v):
        if isinstance(v, list):
            return b'\xfd' + ref(v[0]) + key(v[1])
        if isinstance(v, tuple):
            encoded = ref(len(v)) + ref(0)
            for i in v:
                token = 0 if role == '_ReferencePlanes' else keys.get(i, 0)
                if i == 4 and body_token is not None:
                    token = body_token
                encoded += ref(i) + (b'\x80' + word(token) if token else ref(0))
            return encoded
        return ref(v)

    table, graph, visual = [], [], []
    for i, (kind, owner) in sorted(nodes.items()):
        suffix = b'\x03\x82'
        if i in keys:
            suffix = b'\0' * (6 + (i in (3, 4, 16, 44))) + b'\x80' + word(keys[i]) + suffix
        if i == 4:
            suffix = suffix[:-1] + b'\x82\x46\x82'
        table.append(entity(i, kind, suffix, names=names))
        if i == 1:
            head = b'\x01\x34'
        elif owner is None:
            head = b'\x04\x01\x82'
        elif i in (3, 4, *range(16, 36), 39, 43, 44, 46, 49, 52, 53, 58, 59):
            head = b'\x54\x01\x82' + ref(owner) + ref(owner if 17 <= i <= 29 else 2)
        else:
            head = b'\x14\x01\x82' + ref(owner)
        graph.append(frame(9, head + frame(10, b''.join(key(k)+value(k, v) for k, v in fields.get(i, {}).items())
                                          + b'\xfe')))
        props = styles.get(i, ())
        visual.append(ref(len(props)) + b''.join(key(k)+bytes.fromhex(raw) for k, raw in props))
    body = (frame(12, b'') + ref(60) + frame(4, b''.join(table) + b'\xde')
            + frame(8, b''.join(graph)) + frame(11, b''.join(visual)) + b'\xfe')
    return _R21_HEADER + word(len(_R21_HEADER)+4+len(body)) + body + catalog(names)


class PlanarVisibility(unittest.TestCase):
    def test_thin_pad_has_visible_result_and_material_under_its_tool(self):
        def verify(**changes):
            check_visibility(thin_fixture(**changes), [2, 4, 44], sibling=3, r21=True, thin=True)

        verify()
        for changes in (dict(current=45), dict(material=44), dict(output=46), dict(solid_owner=4),
                        dict(sketch=17), dict(body_token=0x123403), dict(sketch_flags=0xc4),
                        dict(show_at=2), dict(show_at=4), dict(show_at=44), dict(show_at=45),
                        dict(offset=float('nan')), dict(offset=100.)):
            with self.subTest(**changes), self.assertRaises(ValueError):
                verify(**changes)

    def test_thin_profile_is_not_a_fallback_or_combinable(self):
        for options in (dict(r21=True), dict(r21=True, box=True), dict(thin=True),
                        dict(r21=True, thin=True, box=True), dict(r21=True, thin=True, sleeve=True)):
            with self.subTest(**options), self.assertRaises(ValueError):
                check_visibility(thin_fixture(), [2, 4, 44], sibling=3, **options)
        with self.assertRaises(ValueError):
            check_visibility(thin_fixture(), [2, 4, 44], sibling=16, r21=True, thin=True)
        with self.assertRaises(ValueError):
            check_visibility(box_fixture(), [2, 4, 17], sibling=3, r21=True, thin=True)

    def test_box_uses_hidden_sketch_in_separate_group_and_visible_tool(self):
        def verify(**changes):
            check_visibility(box_fixture(**changes), [2, 4, 17], sibling=3, r21=True, box=True)
        verify()
        for changes in (dict(owner=17), dict(profile=18), dict(output=18), dict(flags=0xcd),
                        dict(sketch_flags=0xc4)):
            with self.subTest(**changes), self.assertRaises(ValueError):
                verify(**changes)

    def test_socket_requires_every_result_link_and_hidden_profile(self):
        def verify(current=75, **kw):
            data = planar_fixture(socket=True, current=current, **kw)
            check_visibility(data, [2, 3, 75], r21=True, socket=True)

        verify()
        for options in (dict(current=60), dict(prior=45), dict(main=4), dict(sketch_flags=0xc4),
                        dict(hidden=3), dict(hidden=15), dict(hidden=60), dict(hidden=76)):
            with self.assertRaises(ValueError):
                verify(**options)

    def test_pad_owns_its_solid_and_consumes_one_hidden_sketch(self):
        def verify(current=16, owner=16, **changes):
            data = planar_fixture(pad=True, current=current, owner=owner, **changes)
            check_visibility(data, [2, 3, 16], r21=True)

        verify()
        for bad in (dict(current=15), dict(result=17), dict(owner=15), dict(output=15),
                    dict(profile=17), dict(sketch_flags=0xc4), dict(hidden=16), dict(hidden=17)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify(**bad)

    def test_only_the_empty_tool_can_be_current(self):
        def verify(**changes):
            check_visibility(planar_fixture(**changes), [2, 3, 16], sibling=15, r21=True)

        verify()
        for bad in (dict(main=15), dict(current=16), dict(result=15), dict(owner=15), dict(extra=True),
                    dict(hidden=2), dict(hidden=3), dict(hidden=16), dict(hidden=15)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify(**bad)


def tool_fixture(*, current=10, output=64, prior=52, storage=2000, final=66,
                 first_axis=17, target=0, flags=9, base=1):
    """Pad, pocket, four linked user features and seven grouped triads."""
    names = NAMES + ('GSMPlane', 'MechanicalPartProperties', 'TTRSSet', 'CATTPSSet',
                     'DefaultValuesBag', 'AxisSystem', 'GSMProject', 'GSMIntersect',
                     'CurrentFeature', '_ReferencePlanes', '_PartProperties', '_DefaultValuesObject',
                     'ResultIN', 'ResultOUT', 'ToolList', 'Pocket', 'UdfFeature', 'UdfShapeIn',
                     'UdfInputSpec1', 'UdfInputSpec2', 'UdfInputSpec3', '_Elts', 'Support',
                     'ToIntersect2', 'UdfComponents', 'UdfActivity', 'UdfParameters', 'UdfOutputs',
                     'Assemble', 'Boolean', 'LENGTH', 'Real', '_Coord')
    entities, objects, key, ref, members, node = history_builder(names)

    def field(i, name):
        return b'\xfd' + ref(i) + key(name)

    node('MechanicalPart', None, key('MainTool') + ref(5) + key('CurrentFeature') + ref(current)
         + key('_PartProperties') + ref(11) + key('_DefaultValuesObject') + ref(16)
         + members(*range(2, 16)) + members(2, 3, 4, role='_ReferencePlanes'))
    for _ in range(3):
        node('GSMPlane', 1)
    node('MechanicalTool', 1, members(24, 26, 28, 40, 52, 64) + key('ResultOUT') + ref(output))
    for values in ((), (first_axis, 18, 19, 20, 21), (), (), ()):
        node('GSMTool', 1, members(*values) if values else b'')
    node('MechanicalPartProperties', 1, key('ResultIN') + field(5, 'ResultOUT'))
    node('GSMTool', 1, members(22, 23))
    node('GSMTool', 1)
    node('TTRSSet', 1)
    entities.append(frame(5, b'\x03' + key('CATTPSSet')*2 + b'\xea' + word(15)))
    objects.append(frame(9, b'\x10'))
    node('DefaultValuesBag', None)
    for i in range(7):
        values = range(76+12*i, 88+12*i)
        node('AxisSystem', 7 if i < 5 else 12, members(*values) + members(*values, role='_Coord'))
    node('Pad', 5, members(25) + key('ResultOUT') + ref(25))
    node('Solid', 24)
    node('Pocket', 5, members(27) + key('ResultIN') + field(24, 'ResultOUT') + key('ResultOUT') + ref(27))
    node('Solid', 26)
    for i in (28, 40, 52, 64):
        source = field(26, 'ResultOUT') if i == 28 else ref(prior if i == 64 else i-12)
        component = ref(1) + b'\x81' + ref(i+1) + ref(storage)
        node('UdfFeature', 5, key('UdfShapeIn') + source
             + key('UdfInputSpec1') + field(i+4, '_Elts') + key('UdfInputSpec2') + field(i+5, 'Support')
             + key('UdfInputSpec3') + field(i+6, 'ToIntersect2') + key('UdfComponents') + component
             + key('UdfActivity') + ref(i+7) + key('UdfParameters') + ref(4) + b'\x81'
             + b''.join(b'\x05' + ref(i+j) + ref(0) for j in range(8, 12)) + key('UdfOutputs') + component)
        node('Assemble', i, members(i+2, i+3) + members(i+3, role='ToolList')
             + key('ResultIN') + field(i, 'UdfShapeIn') + key('ResultOUT') + ref(final if i == 64 else i+2))
        entities[-1] = entity(i+1, 'Assemble', bytes(7) + ref(2000) + b'\x03\x82', names=names)
        node('Solid', i+1)
        node('HybridBody', i+1, members(i+4, i+5, i+6))
        for kind in ('AxisSystem', 'GSMProject', 'GSMIntersect'):
            node(kind, i+3)
        node('Boolean', i)
        entities[-1] = entity(i+7, 'Boolean', b'\x03\x82', names=names,
                              trailer=b'\x84\x92\x81\x32\xe1\0\0\0\x81\x81\xdb')
        for _ in range(4):
            node('LENGTH', i+3)
    for axis in range(17, 24):
        for kind in ['LENGTH']*3 + ['Real']*9:
            node(kind, axis)
    groups = [b'\x81']*len(objects)
    visible = {5: 1, 6: 9, 7: 1, 8: 9, 9: 1, 10: 9, 12: 1, 13: 9, 64: 0xc4, 65: 1}
    visible.update({i: 0xc4 if i == 21 else 0xc5 for i in range(17, 24)})
    if target:
        visible[target] = flags
    for ident, value in visible.items():
        groups[ident-1] = b'\x82\x32' + word(names.index('VPGlobal')+base) + b'\x8e\xe9\x84' + bytes([value, 0])
    body = (frame(12, b'') + b'\x80' + word(len(objects)) + frame(4, b''.join(entities) + b'\xde')
            + frame(8, b''.join(objects)) + frame(11, b''.join(groups)) + b'\xfe')
    return _PLACED_HEADER + word(len(_PLACED_HEADER)+4+len(body)) + body + catalog(names)


class ToolVisibility(unittest.TestCase):
    def check(self, **changes):
        check_visibility(tool_fixture(**changes), [1, 5, 64], mixed=True,
                         datums=(7, 17, 18, 19, 20, 21, 9, 12, 22, 23))

    def test_selected_mechanical_tool_is_not_the_current_construction_set(self):
        self.check()
        self.check(current=13)
        for bad in (dict(current=5), dict(output=52), dict(prior=40), dict(storage=2001),
                    dict(final=54), dict(first_axis=22), dict(base=0)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.check(**bad)

    def test_tool_checks_all_three_construction_sets_and_wrapped_result(self):
        for ident in (1, 5, 7, 9, 12, *range(17, 24), 64, 65, 66):
            with self.subTest(hidden=ident), self.assertRaises(ValueError):
                self.check(target=ident)
        with self.assertRaises(ValueError):
            self.check(target=10, flags=1)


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


class LinkedVisibility(unittest.TestCase):
    @staticmethod
    def brp_fixture(faces=17):
        # Synthetic allocation addresses and feature cookies, not captured CAD bytes.
        class Layout(Shell):
            def __init__(self):
                if faces == 26:
                    self.faces, self.edges, self.vertex_count, self.loop_count = 26, 72, 48, 30
                self.records = {}
                self.senses = dict.fromkeys(range(200, 200+faces), 1)
                self.carriers = dict.fromkeys(self.senses, 900)

            def add(self, addr, kind, *targets, flag=3):
                relative = bytearray([128+len(targets)])
                for target in targets:
                    delta = target-addr-1 if target > addr else addr-target
                    if delta < 64:
                        relative.append(4*delta + (3 if target > addr else 1))
                    else:
                        relative.append((8 if delta >= 256 else 4) + (2 if target > addr else 0))
                        relative.extend(delta.to_bytes(2 if delta >= 256 else 1, 'little'))
                self.records[addr] = flag, kind, bytes(relative)

        layout = Layout()
        keys = {k: word(k*234) for k in (3, 5, 7, 27, 28)}
        prefix = pack('<HBII', 13, 1, 40, 5)
        owners = b''
        children = b''

        def row(kind, i, body):
            return pack('<HII', kind, i, len(body)) + body

        def add_datum(face, plane):
            layout.add(face, 95, 1, face+1, flag=131 if plane else 3)
            edges = range(face+2, face+6)
            layout.add(face+1, 98, *(target for edge in edges for target in (1, edge)), 1)
            for edge in edges:
                layout.add(edge, 94)
            return edges

        for i, feature, body, first, cookie in ((1, 3, 3, 2, '800e0800'), (7, 5, 41, 8, 'c0aa0800'),
                                               (13, 7, 79, 14, 'd0d10800'), (30, 27, 121, 31, '585c0a00'),
                                               (40, 28, 191, 42, 'd89a0a00')):
            if feature < 9:
                face = body+2
                layout.add(body, 91, body+1, flag=19)
                layout.add(body+1, 97, face)
                targets = (face, *add_datum(face, True))
                locators = (bytes(10), *(b'\0\0\0\5\0\1\0\0\0' + bytes((label,)) + bytes(5)
                                         for label in b'2345'))
            elif feature == 27:
                axes = (123, 132, 141)
                layout.add(body, 91, body+1, flag=19)
                layout.add(body+1, 97, *axes)
                targets = []
                for face in axes:
                    edges = add_datum(face, False)
                    targets.extend((face, edges[1], edges[2]))
                locators = tuple(b'\0\0\0\5\0\1\0\0\0' + bytes((label,)) + b'\0\0\1\0\0'
                                 for label in b'145267389')
            else:
                layout.add(191, 91, 192, flag=19)
                layout.add(192, 101, 193)
                layout.add(193, 96, 194)
                layout.add(194, 97, *layout.senses)
                for face in layout.senses:
                    layout.add(face, 95, layout.carriers[face])
                targets = tuple(reversed(layout.senses))
                locators = tuple(b'\0\0\0\4\0' + word(number) + b'\0\0\1\1\0' + word(68 if faces == 26 else 59)
                                 for number in range(faces, 0, -1))
            n = len(targets)
            if faces == 26 and feature >= 27:
                cookie = '60b40900'
            owners += row(2, i, b'\0' + keys[feature] + bytes.fromhex(cookie) + b'\4\0' + word(feature)
                          + bytes((feature >= 27,)) + word(n) + b''.join(map(word, range(first, first+n)))
                          + b'\0\0\1\0\4\0' + word(body) + bytes(6))
            for j, (locator, target) in enumerate(zip(locators, targets, strict=True)):
                children += row(3, first+j, word(i) + locator + b'\1\0\4\0' + word(target) + b'\0')
        def ending_entry(kind, number, addr, label):
            value = pack('<HHIIH', 1, 4, addr, 1, len(label)) + label
            return row(kind, number, value)

        if faces == 26:
            entries = ending_entry(5, 29, 14, b'0') + ending_entry(5, 68, 3, b'28')
            footer = pack('<HI', 1, 29)
        else:
            entries = ending_entry(5, 59, 3, b'28') + ending_entry(5, 84, 14, b'0')
            footer = pack('<HI', 1, 84)
        trailer = word(0) + word(2) + entries + footer + bytes(4)
        return prefix + owners + word(24+faces) + children + trailer, layout, keys

    def test_brp_refuses_every_changed_byte_and_wrong_roster(self):
        brp, layout, keys = self.brp_fixture()
        _linked_brp(brp, layout, keys)
        for i, byte in enumerate(brp):
            with self.subTest(offset=i), self.assertRaises(ValueError):
                _linked_brp(brp[:i] + bytes((byte ^ 1,)) + brp[i+1:], layout, keys)
        for changed in (brp[:-1], brp + bytes(1)):
            with self.assertRaises(ValueError):
                _linked_brp(changed, layout, keys)
        for feature in keys:
            with self.subTest(feature=feature), self.assertRaises(ValueError):
                _linked_brp(brp, layout, keys | {feature: word(0)})
        layout.senses = dict(reversed(tuple(layout.senses.items())))
        with self.assertRaises(ValueError):
            _linked_brp(brp, layout, keys)

    VISUAL_NAMES = ('VPGlobal', 'FromArtToShape', 'VPMesh', 'VPLine', 'FeatureForColor')

    @classmethod
    def visual_fixture(cls, names, faces=17, *, hidden=False):
        groups = [b'\x81'] * (28+3*faces+(faces == 26))

        def group(k, *packets):
            groups[k-1] = bytes((0x81+len(packets),)) + b''.join(
                sel(cls.VISUAL_NAMES[i], names=names) + bytes.fromhex(raw) for i, raw in packets)

        for k in (3, 5, 7):
            group(k, (0, '8ee9840900'), (1, '8382'))
        group(9, (0, '8ee9840000'), (2, '8eeb840183aad6'))
        group(27, (3, '8ee9840801'), (0, '8eea84cdff00'))
        solid = ((1, '8382'), (2, '8ee88400'))
        if faces == 17 or hidden:
            solid = ((0, '8ee9840900' if hidden else '8ee9840100'), *solid)
        group(28, *solid)
        for k in range(29, 29+3*faces, 3):
            group(k, (4, '81'), (2, '8eeb8401d2d2ff'))
        return b''.join(groups)

    def test_linked_visual_uses_exact_compact_packets(self):
        names = self.VISUAL_NAMES
        features = range(29, 78, 3)
        raw = self.visual_fixture(names)
        _linked_visual(_Reader(raw), names, range(1, 80), features)
        for i, byte in enumerate(raw):
            for bit in range(8):
                with self.subTest(offset=i, bit=bit), self.assertRaises(ValueError):
                    _linked_visual(_Reader(raw[:i] + bytes((byte ^ (1 << bit),)) + raw[i+1:]),
                                   names, range(1, 80), features)

    @classmethod
    def prt_fixture(cls, keys, *, current=9, feature_parent=28, locator_num=None, locator_token=0,
                    root_extra=b'', tool_key=28, faces=17, material_ref=107, material_owner=2,
                    material_label='A2‐70', material_cookie=None, native_result_key=28, hidden=False):
        names = NAMES + cls.VISUAL_NAMES[1:] + (
            'GSMPlane', 'GSMInternal', 'DefaultValuesBag', 'MechanicalPartProperties', 'AxisSystem',
            'VOLUME', 'AREA', 'MASS', 'LENGTH', 'Real', 'FeatureRSUR', 'BrpRsur', 'ShortBrpLocation',
            '_PartProperties', '_DefaultValuesObject', '_ReferencePlanes', 'CurrentFeature', 'TypeObject',
            'ResultOUT', 'Volume', 'WetArea', 'Mass', 'ResultIN', '_Coord', 'Label', '_Support',
            '_Label', '_SpecList', 'String', 'Material', 'MaterialLiteral', 'A2‐70')
        if material_label not in names:
            names += (material_label,)
        table, graph = [], []
        if locator_num is None:
            locator_num = faces
        material = faces == 26

        def key(name):
            return sel(name, names=names)

        def ref(i):
            return bytes((0x81+i,)) if i < 80 else bytes((0xd1, i))

        def scalar(name, value):
            return key(name) + ref(value)

        def members(name, ids, tokens=()):
            return key(name) + ref(len(ids)) + b'\x81' + b''.join(
                ref(i) + (b'\x80' + word(i*43) if i in tokens else b'\x81') for i in ids)

        def node(kind, parent, fields=b'', *, store=False, loc=None):
            k = len(table)+1
            suffix = b'\x80' + word(k*21) + b'\x92'
            if k in (27, 28):
                suffix += b'\x82'
            suffix += b'\x80' + word(k*43)
            if k in keys:
                suffix += b'\x80' + keys[k]
            if kind == 'FeatureRSUR':
                suffix = suffix[:6] + ref((k-29)//3+1) + suffix[7:]
            suffix += b'\x03\x82'
            if material and k in (2, 107):
                is_literal = k == 107
                material_key = word(107*43)
                storage = word(0x707070)
                tag = key(kind) + key('Material' if is_literal else kind)
                prefix = b'\x02' if is_literal else b'\0'
                binding = material_key if is_literal else word(107*43+1)
                runtime = b'\x81\x03\x82' if is_literal else b'\0\x82\x3a\x82'
                definition = frame(6, b'\0\0' + tag + b'\xea' + word(k) + suffix[:6]
                                   + b'\x80' + binding + b'\x80' + storage + runtime)
                attrs = b'\xfe' if is_literal else (
                    key('MaterialLiteral') + bytes.fromhex('82e8c01737fefe')
                    + key('_PartProperties') + ref(11) + bytes.fromhex('e8c01737fefe')
                    + key('_FtrList') + b'\x80' + (material_key if material_cookie is None else word(material_cookie))
                    + bytes.fromhex('e8f41a37fefe'))
                trailer = (b'\x84\x93\x82' + key('String') + key(material_label) + b'\x81\x49') if is_literal else b''
                table.append(frame(5, prefix + definition + frame(7, attrs) + trailer))
            elif material and k == 9:
                tag = key(kind)
                attrs = (key('_FtrList') + b'\x80' + word(28*43) + bytes.fromhex('e8f41a37fefe')
                         + key('ResultOUT') + b'\x80' + word(native_result_key*43) + bytes.fromhex('e8d81737fefefe'))
                table.append(frame(5, b'\0' + frame(6, b'\0\0' + tag*2 + b'\xea' + word(k) + suffix)
                                   + frame(7, attrs)))
            elif loc is None:
                table.append(entity(k, kind, suffix, names=names))
            else:
                tag = key(kind)
                address = f'2(E,*{loc:X})'.encode('ascii')
                value = (key('_Label') + b'\xa3\xe8\xe0\x0a\x37' + ref(len(address)) + b'\x81' + address + b'\xfe'
                         + key('_SpecList') + b'\x82\xe9\xe0\x17\x08\x37\xfe\xfe\xfe')
                table.append(frame(5, b'\0' + frame(6, b'\0\x04' + tag*2 + b'\xea' + word(k) + suffix)
                                   + frame(7, value) + b'\x80' + word(k*21-1) + b'\x92'))
            head = (b'\x04\x01\x82' if parent is None else
                    bytes((0x54 if store else 0x14, 1, 0x82)) + ref(parent) + (b'\x83' if store else b''))
            graph.append(frame(9, (b'\x01\x34' if k == 1 else head) + frame(10, fields + b'\xfe')))

        node('CATCatalogManager', None)
        root = (3, 5, 7, 9, 11, 27) + ((107,) if material else ())
        literal = scalar('MaterialLiteral', material_ref) if material else b''
        node('MechanicalPart', None, literal + scalar('_PartProperties', 11) + members('_FtrList', root, root)
             + scalar('_DefaultValuesObject', 10) + members('_ReferencePlanes', (3, 5, 7))
             + scalar('CurrentFeature', current) + scalar('MainTool', 9) + root_extra)
        for k in (3, 5, 7):
            node('GSMPlane', 2, scalar('TypeObject', k+1), store=True)
            node('GSMInternal', k)
        node('MechanicalTool', 2, members('_FtrList', (28,), (tool_key,)) + scalar('ResultOUT', 28))
        node('DefaultValuesBag', None)
        node('MechanicalPartProperties', 2, members('_FtrList', (12, 14, 13)) + scalar('Volume', 12)
             + scalar('WetArea', 13) + scalar('Mass', 14) + key('ResultIN') + b'\xfd' + ref(9) + key('ResultOUT'),
             store=True)
        for kind in ('VOLUME', 'AREA', 'MASS'):
            node(kind, 11, store=True)
        axis = range(15, 27)
        for k in axis:
            node('LENGTH' if k < 18 else 'Real', 27)
        node('AxisSystem', 2, members('_Coord', axis, (18, 22, 26)) + members('_FtrList', axis), store=True)
        features = range(29, 29+3*faces, 3)
        node('Solid', 9, members('_FtrList', features), store=True)
        for number, k in enumerate(features, 1):
            node('FeatureRSUR', feature_parent if number == faces else 28, scalar('Label', k+1), store=True)
            node('BrpRsur', k, scalar('_Support', k+2))
            spec = members('_SpecList', (28,)) if not locator_token else key('_SpecList') + b'\x82\x81\x9d\x82'
            node('ShortBrpLocation', k+1, spec, loc=number if number != faces else locator_num)
        if material:
            node('String', material_owner)
        body = (frame(12, b'') + ref(len(table)) + frame(4, b''.join(table) + b'\xde')
                + frame(8, b''.join(graph)) + frame(11, cls.visual_fixture(names, faces, hidden=hidden)) + b'\xfe')
        return _R21_HEADER[:-1] + b'\5' + word(len(_R21_HEADER)+4+len(body)) + body + catalog(names)

    def test_linked_graph_requires_current_tool_and_each_locator_parent_and_token(self):
        brp, layout, keys = self.brp_fixture()

        def check(**changes):
            return check_visibility(self.prt_fixture(keys, **changes), [2, 9, 28], r21=True, linked=(brp, layout))

        self.assertIsNone(check())
        for changed in (dict(current=28), dict(feature_parent=27), dict(locator_num=16), dict(locator_token=1),
                        dict(root_extra=b'\xfe'), dict(tool_key=27)):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                check(**changed)

    def test_linked_26_inherited_show_material_and_locator_joins(self):
        brp, layout, keys = self.brp_fixture(26)
        prt = self.prt_fixture(keys, faces=26)

        def check(data=prt, brp_data=brp, shell=layout):
            return check_visibility(data, [2, 9, 28], r21=True, linked=(brp_data, shell))

        self.assertIsNone(check())
        self.assertIsNone(check(self.prt_fixture(keys, faces=26, material_label='Synthetic alloy β')))
        for change in (dict(current=28), dict(feature_parent=27), dict(locator_num=25), dict(locator_token=1),
                       dict(tool_key=27), dict(material_ref=106), dict(material_owner=9),
                       dict(material_label=''), dict(material_label='   '), dict(material_label='a\nb'),
                       dict(material_cookie=0), dict(native_result_key=27), dict(hidden=True)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                check(self.prt_fixture(keys, faces=26, **change))
        old_brp, old_layout, _ = self.brp_fixture()
        for data, brp_data, shell in ((self.prt_fixture(keys), brp, layout), (prt, old_brp, old_layout),
                                      (prt, old_brp, layout), (prt, brp[:-1], layout)):
            with self.assertRaises(ValueError):
                check(data, brp_data, shell)
        # Mutate each serialized BRP byte, covering owners, ordinal and address pairs, and trailer.
        for i, byte in enumerate(brp):
            with self.subTest(offset=i), self.assertRaises(ValueError):
                _linked_brp(brp[:i] + bytes((byte ^ 1,)) + brp[i+1:], layout, keys)
        layout.senses = dict(reversed(tuple(layout.senses.items())))
        with self.assertRaises(ValueError):
            check()

    def test_linked_profile_cannot_use_another_visibility_path(self):
        brp, layout, _ = self.brp_fixture()
        for options in (dict(linked=(brp, layout)), dict(r21=True, linked=(brp, object())),
                        dict(r21=True, linked=(brp, layout), sleeve=True),
                        dict(r21=True, linked=(bytearray(brp), layout))):
            with self.subTest(options=tuple(options)), self.assertRaisesRegex(ValueError, 'invalid linked CATIA'):
                check_visibility(fixture(), [2, 9, 28], **options)


if __name__ == '__main__':
    unittest.main()
