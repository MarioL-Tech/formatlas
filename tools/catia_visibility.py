"""Fail-closed CATPrtCont visibility for one three-ancestor solid path.

Format reference: cadmpeg, docs/formats/catia.md §§3.6, 7.2–7.4 (CC BY 4.0),
with container/body_metadata.rs for the positional visualization grammar.
"""

import math
from struct import pack, unpack_from
from typing import NamedTuple

if __package__:
    from .catia_cgm import Shell, references
else:
    from catia_cgm import Shell, references


_CATALOG_PREFIX = ('CATCatalogManager', 'catalogManager', 'catalogLinks', '')
_SOLID_CLASSES = {'Solid', 'Pad', 'Thread'}


def _require(condition, message='invalid CATPrtCont metadata'):
    if not condition:
        raise ValueError(message)


class _Reader:
    def __init__(self, data, at=0, end=None):
        self.data = data
        self.at = at
        self.end = len(data) if end is None else end

    def skip(self, size):
        start = self.at
        _require(0 <= size <= self.end - start)
        self.at += size
        return start

    def peek(self):
        return self.data[self.at] if self.at < self.end else -1

    def byte(self):
        return self.data[self.skip(1)]

    def word(self):
        return unpack_from('<I', self.data, self.skip(4))[0]

    def frame(self, kind):
        start = self.skip(2)
        _require(self.data[start:start+2] == bytes((0x7c, kind)))
        end = start + self.word()
        payload = _Reader(self.data, self.at, end)
        self.skip(end - self.at)
        return payload

    def integer(self, mode):
        tag = self.byte()
        if tag == 0x80 and mode != 'catalog':
            return self.word()
        base = 0x81 if mode == 'feature' else 0x80
        if base <= tag <= 0xd0:
            return tag - base
        _require(0xd1 <= tag <= 0xe4)
        return (tag - 0xd1) * 256 + self.byte() + (mode != 'feature')

    def selector(self, *, feature=False, extended_visual=False):
        tag = self.byte()
        if tag == 0x32:
            return self.word() - feature
        _require(0x34 <= tag <= (0xfd if feature or extended_visual else 0x7f))
        return tag - 0x34


def _entity(record):
    lead = record.byte()
    nested = lead in (0, 2)
    if nested:
        definition = record.frame(6)
        record.frame(7)
    else:
        _require(lead == 3 and not record.data.startswith(b'\x7c\x06', record.at, record.end))
        definition = record
    start = definition.at
    candidates = []
    while definition.at < definition.end:
        at = definition.at
        tag = definition.byte()
        remaining = definition.end - definition.at
        if tag == 0x32 and remaining >= 4:
            definition.skip(4)
        elif tag == 0xfe and remaining >= 17 and definition.peek() == 0xf6:
            definition.skip(17)
        elif tag == 0xea and remaining >= 4:
            identity = unpack_from('<I', definition.data, definition.at)[0]
            if identity:
                # Refuse unusually ambiguous inputs without growing unbounded lists.
                _require(len(candidates) < 64, 'CATPrtCont delimiter limit exceeded')
                candidates.append((identity, at))
    _require(candidates)
    return start if nested else None, candidates


def _unique_entities(rows):
    # The greedy least and greatest increasing assignments bound every valid
    # assignment componentwise. They must match, including delimiter offsets.
    least = []
    lower = 0
    for _, options in rows:
        pick = min((pair for pair in options if pair[0] > lower), default=None)
        _require(pick is not None, 'unresolved CATPrtCont entity table')
        least.append(pick)
        lower = pick[0]
    upper = 1 << 32
    for (_, options), pick in zip(reversed(rows), reversed(least)):
        greatest = max((pair for pair in options if pair[0] < upper), default=None)
        _require(greatest == pick, 'ambiguous CATPrtCont entity table')
        upper = pick[0]
    return {ident: (i, start, delimiter)
            for i, ((start, _), (ident, delimiter)) in enumerate(zip(rows, least))}


def _catalog(reader, *, required='VPGlobal'):
    count = reader.integer('catalog') - 1
    _require(len(_CATALOG_PREFIX) <= count <= reader.end - reader.at)
    names = []
    for _ in range(count):
        width = reader.byte()
        size = width - 1 if width else reader.word()
        start = reader.skip(size)
        try:
            names.append(reader.data[start:reader.at].decode('utf-8'))
        except UnicodeDecodeError:
            raise ValueError('invalid CATPrtCont schema text') from None
    _require(reader.at == reader.end and tuple(names[:4]) == _CATALOG_PREFIX)
    _require(names.count(required) == 1, f'missing or ambiguous {required} schema')
    return names


def _visual_value(reader):
    tag = reader.byte()
    if tag == 0x81:
        pass
    elif 0x83 <= tag <= 0x86:
        reader.integer('visual')
    elif tag == 0x87:
        sub = reader.byte()
        _require(0xe6 <= sub <= 0xe9)
        if sub == 0xe6:
            reader.skip(8)
    elif tag in (0x8c, 0x8f):
        reader.selector()
    elif tag == 0xe5:
        reader.skip(reader.word())
    elif tag == 0x8e:
        sub = reader.byte()
        if 0xe8 <= sub <= 0xef and reader.peek() == 0x84:
            reader.byte()
            return reader.data[reader.skip(sub - 0xe7)]
        if sub == 0xe5:
            reader.skip(reader.word())
        else:
            _require(sub == 0xee)
            reader.skip(8)
    else:
        raise ValueError('unsupported CATPrtCont visualization value')
    return None


def _dimension_style(reader, catalog, style='VPLine', *, one_based=False):
    """Consume a scoped numeric annotation's nested style selector and value."""
    at = reader.skip(3)
    _require(reader.data[at:reader.at] == b'\x8d\x84\x8f')
    if one_based:
        _require(reader.peek() == 0x32)
    line = reader.selector() - one_based
    _require(0 <= line < len(catalog) and catalog[line] == style)
    at = reader.skip(12)
    _require(reader.data[at:at+4] == b'\x83\x82\x87\xe6'
             and math.isfinite(unpack_from('<d', reader.data, at+4)[0]))


def _visibility(reader, catalog, count, ancestors, *, extended_visual=False, annotations=(),
                strict_flags=False):
    vp_global = catalog.index('VPGlobal')
    for ordinal in range(count):
        properties = reader.integer('visual') - 1
        _require(0 <= properties <= (reader.end - reader.at) // 2)
        seen = False
        for _ in range(properties):
            key = reader.selector(extended_visual=extended_visual)
            # Equal to the catalog population is the documented absent-schema sentinel.
            _require(key <= len(catalog))
            if reader.peek() == 0x8d and ordinal in annotations:
                _require(key < len(catalog) and catalog[key] == 'NUM.DIMM        ')
                _dimension_style(reader, catalog)
                continue
            flags = _visual_value(reader)
            if key == vp_global and (strict_flags or ordinal in ancestors):
                _require(not seen and flags is not None
                         and (not strict_flags or flags in (0, 1, 9)),
                         'unknown or ambiguous VPGlobal visibility')
                seen = True
                # NoShow overrides the visible BagRep path only when bit 0 is set.
                _require(ordinal not in ancestors or (flags & 0x09) != 0x09,
                         'hidden CATPrtCont ancestor')
    _require(reader.at == reader.end, 'CATPrtCont visualization count mismatch')


def _class_name(prt, info, catalog):
    _, start, delimiter = info
    _require(start is not None, 'missing CATPrtCont ancestor definition')
    definition = _Reader(prt, start, delimiter)
    _require(definition.byte() in (0, 1, 8, 16) and not definition.byte() & ~0x0c)
    index = definition.selector(feature=True)
    second = definition.selector(feature=True)
    _require(0 <= index < len(catalog) and 0 <= second < len(catalog)
             and definition.at == definition.end)
    return catalog[index]


def _graph_payload(record):
    """Locate the unique length-closing payload of a paired 7C09 record."""
    data = record.data
    pos = record.at
    payload = None
    while (pos := data.find(b'\x7c\x0a', pos, record.end)) != -1:
        if pos + 7 <= record.end and pos + unpack_from('<I', data, pos+2)[0] == record.end:
            _require(pos > record.at and payload is None,
                     'missing or ambiguous CATPrtCont part root payload')
            payload = _Reader(data, pos+6, record.end)
        pos += 2
    return payload


class _FieldOf(NamedTuple):
    owner: int
    field: str


def _graph_fields(record, catalog, expected, *, payload=None, exact=False, secondary=None):
    """Read requested scalar/list/field-of values without leaving unparsed segments."""
    data = record.data
    payload = _graph_payload(record) if payload is None else payload
    _require(payload is not None and data[record.end-1] == 0xfe)

    def field(reader):
        idx = reader.selector(feature=True)
        _require(0 <= idx < len(catalog))
        return catalog[idx]

    fields = {}
    # Leave the final FE outside the token reader; escaped values cannot eat it.
    payload.end -= 1
    while payload.at < payload.end and payload.peek() != 0xfe:
        key = field(payload)
        _require(not exact or key in expected, 'unexpected CATPrtCont field')
        if payload.peek() == 0xfd:
            payload.byte()
            value = _FieldOf(payload.integer('feature'), field(payload))
        else:
            value = payload.integer('feature')
            if payload.peek() == 0x81:
                payload.byte()
                _require(value <= (payload.end - payload.at) // 2)
                refs = []
                for _ in range(value):
                    ref = payload.integer('feature')
                    token = payload.integer('feature')
                    if secondary is not None:
                        _require(token == (0 if key == '_ReferencePlanes' else
                                           secondary.get((key, ref), secondary.get(ref, 0))))
                    if expected.get(key) is tuple:
                        refs.append(ref)
                value = tuple(refs)
        if key in expected:
            _require(key not in fields and type(value) is expected[key],
                     'unknown or ambiguous CATPrtCont graph field')
            fields[key] = value
    _require(data.count(0xfe, payload.at, record.end) == record.end - payload.at)
    return fields


def _main_tool(record, catalog):
    return _graph_fields(record, catalog, {'MainTool': int}).get('MainTool')


def _mixed_terminal_row(source, graph, options, catalog):
    """Disambiguate the terminal inline CATMmrTTRS field, not arbitrary EA bytes."""
    _require(source.byte() == 3 and graph.byte() == 0x10,
             'unsupported CATPrtCont terminal ambiguity')
    display = source.selector(feature=True)
    kind = source.selector(feature=True)
    _require(0 <= display < len(catalog) and 0 <= kind < len(catalog)
             and catalog[kind] == 'CATMmrTTRS', 'unsupported CATPrtCont terminal ambiguity')
    delimiter = source.at
    _require(source.byte() == 0xea)
    identity = source.word()
    _require((identity, delimiter) in options)

    # §7.3.1: parse the corresponding inline object and its declared fields.
    owner = graph.integer('feature')
    count = graph.integer('feature')
    _require(0 < count <= min(256, (graph.end - graph.at) // 5))
    schemas = set()
    for _ in range(count):
        start = graph.at
        pair = tuple(graph.selector(feature=True) for _ in range(2))
        _require(all(0 <= index < len(catalog) for index in pair))
        schemas.add(graph.data[start:graph.at])
        group_counts = []
        for _ in range(2):
            items = graph.byte() - 0x81
            _require(0 <= items <= graph.end - graph.at)
            group_counts.append(items)
            for _ in range(items):
                if graph.peek() == 0xfe:
                    graph.byte()
                elif graph.peek() == 0xe5:
                    graph.byte()
                    graph.skip(graph.word())
                    _require(graph.byte() == 0x81)
                else:
                    graph.integer('feature')
        _require(graph.byte() == (2 if group_counts[0] else 0) + (4 if group_counts[1] else 0))
    _require(graph.at == graph.end)

    # Lossless inline declaration token walk (§7.3.1). Only an EA inside a
    # complete finite binary64 operand is removed by this narrow extension.
    unresolved = {at for _, at in options if at != delimiter}
    data = source.data
    while source.at < source.end:
        start = source.at
        width = 5 if source.peek() == 0x32 else 1
        if start + width < source.end:
            pair_width = width + (5 if data[start + width] == 0x32 else 1)
            if data[start:start+pair_width] in schemas:
                source.skip(pair_width)
                continue
        tag = source.byte()
        if tag in (0x32, 0x80):
            source.skip(4)
        elif tag == 0xe6:
            operand = source.skip(8)
            _require(math.isfinite(unpack_from('<d', data, operand)[0]))
            unresolved.difference_update(range(operand, source.at))
        elif tag == 0xe5:
            source.skip(source.word())
        elif tag == 0xfe and source.peek() == 0xf6:
            source.skip(17)
        elif 0xd1 <= tag <= 0xe4:
            source.skip(1)
        elif tag == 0x8e and start + 3 <= source.end and 0xe8 <= data[start+1] <= 0xef and data[start+2] == 0x84:
            source.skip(2 + data[start+1] - 0xe7)
    _require(not unresolved, 'ambiguous CATPrtCont inline delimiter outside scalar')
    return (identity, delimiter), owner


def _owned_payload(prt, info, source, graph, parent, *, tool=False, dimension=False, styled=False,
                   sleeve_root=False, thin_tool=False):
    """Bind a compact class's paired 7C09 payload to its separator head."""
    entity = _Reader(prt, source.at, source.end)
    _require(entity.byte() in (0, 2))
    definition = entity.frame(6)
    _require(info[2] + 7 <= definition.end)
    payload = _graph_payload(graph)
    _require(payload is not None, 'missing CATPrtCont feature payload')
    head = _Reader(prt, graph.at, payload.at-6)
    lead = head.byte()
    _require(head.byte() == 1)
    start = head.at
    if tool:
        head.integer('feature')
    else:
        head.byte()
    runtime = prt[start:head.at]
    tag = definition.end - len(runtime) - 1
    if styled:
        prefix = b'\x82\x3a' if parent is None else b'\x82\x56'
        _require(prt[tag-2:tag+1] == (b'\3' if sleeve_root else b'\0') + prefix
                 and lead == (4 if parent is None else 0x14)
                 and prt[tag+1:definition.end] == runtime)
        tag -= 2
        runtime = prefix + runtime
    if thin_tool:
        # The Thin Pad's MechanicalTool definition prefixes the runtime token.
        _require(lead == 0x54 and prt[tag-2:tag+1] == b'\x03\x82\x46')
        tag -= 2
        runtime = b'\x82\x46' + runtime
    _require(tag >= info[2]+5 and prt[tag] in ((0, 3) if tool else (3,))
             and prt[tag+1:definition.end] == runtime, 'mismatched CATPrtCont runtime class')
    if dimension:
        _require(lead == 0x1c and head.integer('feature') == 0xffffffff
                 and head.integer('feature') == parent and payload.at+1 == payload.end
                 and payload.peek() == 0xfe)
    elif parent is None:
        _require(lead == 4, 'invalid CATPrtCont part root head')
    else:
        _require(lead in (0x14, 0x54) and head.integer('feature') == parent,
                 'invalid CATPrtCont feature owner')
        if lead == 0x54:
            head.integer('feature')  # Storage is not an owner reference.
    _require(head.at == head.end, 'unexpected CATPrtCont owner head data')
    return payload


def _mixed_fields(prt, info, source, graph, catalog, parent, expected, *, exact=False):
    payload = _owned_payload(prt, info, source, graph, parent)
    return _graph_fields(graph, catalog, expected, payload=payload, exact=exact)


_PLACED_HEADER = (b'OSMX\xa7\x82\x00G\x00\x00\x00NOTHING-CNEXTINFOS-UpdateVersion-StreamBlock-'
                  b'SafeEarlyBlock-StrongEarly\x0cV5R29SP3HF0\xe7\x04LS=0')


def _placed_visibility(reader, catalog, entities, inline_class, required, *, drilled):
    """The annotation capture is not a show/hide directive on the main body."""
    tolerances = {'CATTPSToleranceWithDRF', 'CATTPSToleranceWithoutDRF'}
    widths = {'FromArtToShape': (2, 3)}
    scalars = {'center_offset', 'vertical_offset'}
    if drilled:
        widths['vertical_callout_offset'] = (2, 4, 6, 7, 8)
        scalars.update(('VPPoint', 'TPSManageViewMode'))
    else:
        widths.update(VPPoint=(2, 4, 6, 7, 8), vertical_callout_offset=(5, 8))
        scalars.update(('TPSExtLineLength', 'NumericalFormatProperty'))

    def take(packet):
        start = reader.skip(len(packet))
        _require(reader.data[start:reader.at] == packet)

    for ident in entities:  # Serialized order, including all annotation rows.
        count = reader.integer('visual') - 1
        _require(0 <= count <= (reader.end-reader.at)//2)
        keys = set()
        for _ in range(count):
            index = reader.selector(extended_visual=True)
            _require(index <= len(catalog))
            key = catalog[index] if index < len(catalog) else None
            _require(key not in keys)
            keys.add(key)
            if key == 'VPGlobal' or key in widths:
                take(b'\x8e')
                size = reader.byte() - 0xe7
                take(b'\x84')
                _require(1 <= size <= 8)
                flags = reader.data[reader.skip(size)]
                if key == 'VPGlobal':
                    _require(flags in (0, 1, 9) and not (flags == 9 and ident in required),
                             'hidden or unknown CATPrtCont visibility')
                else:
                    _require(size in widths[key])
            elif key == 'VPLine':
                take(b'\x83\x82')
            elif key in scalars:
                if key == 'TPSManageViewMode':
                    _require(inline_class(ident) in tolerances | {'CATTPSDatum', 'CATTPSText'})
                take(b'\x87')
                tag = reader.byte()
                _require(tag == 0xe6 or (tag == 0xe8 and key != 'VPPoint'))
                if tag == 0xe6:
                    _require(math.isfinite(unpack_from('<d', reader.data, reader.skip(8))[0]))
            elif drilled and key == 'TPSManufacturingConsumable':
                _require(_class_name(reader.data, entities[ident], catalog) == '2DPoint')
                take(b'\x8e\xec\x84\x05')
                _require(reader.data[reader.skip(4):reader.at] in (b'\x8c\x8c\x8c\x08', b'\xff\xff\xff\x07'))
            elif drilled and key == 'TPSDisplayParallelOnScreen':
                _require(inline_class(ident) == 'CATTPSDimension')
                take(b'\x83\x82')
            elif drilled and key == 'TPSTolNumDisplay':
                _require(inline_class(ident) == 'CATTPSToleranceWithoutDRF')
                take(b'\x83\x81')
            elif drilled and key == 'TPSExtLineLength':
                _require(inline_class(ident) in tolerances)
                take(b'\x86\x80')
                _require(reader.word() == 21011)
            elif not drilled and key == 'NUM.DINC':
                _require(inline_class(ident) in tolerances)
                _dimension_style(reader, catalog, 'TPSTolNumDisplay')
            elif not drilled and key == 'TPSManageViewMode':
                _require(inline_class(ident) in tolerances | {'CATTPSReferenceFrame'})
                take(b'\x86\x80')
                _require(reader.word() in (20111, 21011, 30111))
            elif key in ('TPSManageHideShowBody', None):
                _require(inline_class(ident) == 'CATTPSCapture')
                take(b'\x83\x81')
            else:
                raise ValueError('unsupported placed CATPrtCont visualization property')
        if 'TPSManageHideShowBody' in keys or None in keys:
            _require(keys == {'TPSManageHideShowBody', None})
    _require(reader.at == reader.end)


def _tool_visual(reader, catalog, entities, expected):
    """This tool layout uses wide, one-based keys throughout the style block."""
    tags = {
        0x8e: {'VPGlobal', 'VPPoint', 'VPLine', 'VPEdge', 'VPMesh'},
        0x83: {'FromArtToShape', 'Chirality1', 'Chirality2', 'OneSemanticOrientation',
               'gsm_tool_aggregated', 'TPSDisplayParallelOnScreen', 'TPSManageHideShowBody',
               'TPSManageViewMode', 'TPSManufacturingConsumable', 'TPSZoomableOnScreen', 'VisuFlag'},
        0x87: {'vertical_callout_offset', 'center_offset', 'vertical_offset', 'TPSExtLineLength'},
        0x86: {'TPSTolNumDisplay'}, 0x8f: {'CDS'}, 0x81: {'FeatureForAttributes'},
        0x8c: {'SelectingFeatureForColorUuid'}, 0x8d: {'NumericalFormatProperty'},
    }
    global_index = catalog.index('VPGlobal')
    for ident in entities:
        count = reader.integer('visual') - 1
        _require(0 <= count <= 16)
        seen = set()
        flags = None
        for _ in range(count):
            _require(reader.peek() == 0x32)
            index = reader.selector()
            # A competing zero-based VPGlobal would make the mapping ambiguous.
            _require(1 <= index <= len(catalog) and index != global_index)
            key = catalog[index-1]
            tag = reader.peek()
            _require(key in tags.get(tag, ()) and key not in seen)
            seen.add(key)
            if tag == 0x8d:
                _dimension_style(reader, catalog, 'NUM.DINC', one_based=True)
                continue
            start = reader.at
            value = _visual_value(reader)
            if tag == 0x8e:
                _require(value is not None)
            if key == 'VPGlobal':
                _require(reader.at-start in (5, 6))
                flags = value
            if tag == 0x87 and reader.at-start == 10:
                _require(math.isfinite(unpack_from('<d', reader.data, start+2)[0]))
        if ident in expected:
            _require(flags == expected[ident], 'missing or conflicting tool visibility')
    _require(reader.at == reader.end)


def _tool_output(payload, catalog, previous):
    """One user-defined operation wraps one Assemble, not a second part."""
    def key(name):
        i = payload.selector(feature=True)
        _require(0 <= i < len(catalog) and catalog[i] == name)

    def ref():
        return payload.integer('feature')

    def component():
        _require(ref() == 1 and payload.byte() == 0x81)
        return ref(), ref()

    key('UdfShapeIn')
    if isinstance(previous, _FieldOf):
        _require(payload.byte() == 0xfd and ref() == previous.owner)
        key(previous.field)
    else:
        _require(ref() == previous)
    inputs = []
    for i, field in enumerate(('_Elts', 'Support', 'ToIntersect2'), 1):
        key(f'UdfInputSpec{i}')
        _require(payload.byte() == 0xfd)
        inputs.append(ref())
        key(field)
    key('UdfComponents')
    assembly = component()
    key('UdfActivity')
    activity = ref()
    key('UdfParameters')
    _require(ref() == 4 and payload.byte() == 0x81)
    params = set()
    for _ in range(4):
        _require(payload.byte() == 5)
        params.add(ref())
        _require(ref() == 0)
    key('UdfOutputs')
    _require(component() == assembly and len(params) == 4
             and payload.byte() == 0xfe and payload.at == payload.end)
    return assembly, activity, tuple(inputs), params


def _check_tool(prt, rows, sources, graph, visual, catalog, ancestors, datums, high):
    """The mechanical tool names its result directly; CurrentFeature is not a solid."""
    entities = _unique_entities(rows)
    objects = [graph.frame(9) for _ in rows]
    _require(entities and graph.at == graph.end and all(r.at < r.end for r in objects)
             and max(entities) <= high <= max(entities)+10)

    def cls(ident):
        _require(ident in entities)
        return _class_name(prt, entities[ident], catalog)

    def owned(ident, parent):
        _require(ident in entities)
        info = entities[ident]
        i = info[0]
        return _owned_payload(prt, info, sources[i], objects[i], parent, tool=True)

    def fields(ident, parent, *, exact=True, **schema):
        payload = owned(ident, parent)
        values = _graph_fields(objects[entities[ident][0]], catalog, schema, payload=payload, exact=exact)
        children = values.get('_FtrList', ())
        _require(len(set(children)) == len(children) and all(j in entities for j in children))
        return values

    part, body, result = ancestors
    _require(tuple(map(cls, ancestors)) == ('MechanicalPart', 'MechanicalTool', 'UdfFeature'))
    root = fields(part, None, _FtrList=tuple, MainTool=int, CurrentFeature=int, _PartProperties=int,
                  _DefaultValuesObject=int, _ReferencePlanes=tuple, bloc_children=tuple, PartAlgoConfigs=tuple)
    top = root['_FtrList']
    _require(len(top) == 14 and top[3] == root['MainTool'] == body and top[:3] == root['_ReferencePlanes']
             and top[9] == root['_PartProperties'] and root['CurrentFeature'] in (top[8], top[11])
             and cls(root['_DefaultValuesObject']) == 'DefaultValuesBag'
             and tuple(map(cls, top[:13])) == ('GSMPlane',)*3 + ('MechanicalTool',) + ('GSMTool',)*5
             + ('MechanicalPartProperties', 'GSMTool', 'GSMTool', 'TTRSSet'))
    ordinal, start, end = entities[top[-1]]
    annotation = _Reader(prt, sources[ordinal].at, end)
    _require(start is None and annotation.byte() == 3)
    alias, kind = (annotation.selector(feature=True) for _ in range(2))
    _require(0 <= alias < len(catalog) and 0 <= kind < len(catalog)
             and catalog[kind] == 'CATTPSSet' and annotation.at == annotation.end)
    for group in (top[4], top[6], top[8], top[11]):
        refs = fields(group, part, _FtrList=tuple).get('_FtrList', ())
        _require(all(cls(j) in ('GSMPlane', 'GSMPoint', 'GSMLine', 'PRTSketch', 'AxisSystem') for j in refs))
    _require(fields(top[9], part, exact=False, ResultIN=_FieldOf)['ResultIN'] == _FieldOf(body, 'ResultOUT'))
    tool = fields(body, part, _FtrList=tuple, ResultOUT=int)
    members = tool['_FtrList']
    _require(5 <= len(members) <= 512 and members[-1] == tool['ResultOUT'] == result)
    previous = None
    for ident in members[:-4]:
        kind = cls(ident)
        if kind == 'PRTSketch':
            continue
        _require(kind in ('Pad', 'Stiffener', 'RectPattern', 'Pocket', 'Shaft', 'Hole', 'EdgeFillet', 'Groove'))
        item = fields(ident, body, exact=False, _FtrList=tuple, ResultIN=_FieldOf, ResultOUT=int)
        _require(item.get('ResultIN') == previous and (previous or kind == 'Pad')
                 and item['_FtrList'][0] == item['ResultOUT'] and cls(item['ResultOUT']) == 'Solid')
        fields(item['ResultOUT'], ident)
        previous = _FieldOf(ident, 'ResultOUT')
    _require(previous and cls(previous.owner) == 'Pocket')
    for operation in members[-4:]:
        _require(cls(operation) == 'UdfFeature')
        (assemble, storage), activity, inputs, params = _tool_output(owned(operation, body), catalog, previous)
        _require(cls(assemble) == 'Assemble' and cls(activity) == 'Boolean')
        # Both counted component references must also match the storage
        # key in the Assemble definition, not just its entity number.
        index, _, delimiter = entities[assemble]
        source = sources[index]
        definition = _Reader(prt, source.at+1, source.end).frame(6)
        _require(delimiter+17 <= definition.end and prt[delimiter+12] == 0x80
                 and unpack_from('<I', prt, delimiter+13)[0] == storage)
        fields(activity, operation)
        flag = sources[entities[activity][0]]
        _require(prt[flag.at:flag.end].endswith(b'\x84\x92\x81\x32\xe1\0\0\0\x81\x81\xdb'))
        item = fields(assemble, operation, _FtrList=tuple, ToolList=tuple, ResultIN=_FieldOf, ResultOUT=int)
        solid, hybrid = item['_FtrList']
        _require(item['ResultIN'] == _FieldOf(operation, 'UdfShapeIn') and item['ResultOUT'] == solid
                 and item['ToolList'] == (hybrid,) and cls(solid) == 'Solid' and cls(hybrid) == 'HybridBody')
        fields(solid, assemble)
        children = fields(hybrid, assemble, _FtrList=tuple)['_FtrList']
        _require(children[:3] == inputs and tuple(map(cls, inputs)) == ('AxisSystem', 'GSMProject', 'GSMIntersect')
                 and all(cls(p) == 'LENGTH' for p in params))
        for child in inputs:
            owned(child, hybrid)
        previous = operation

    # Only the two axis groups and the empty group are shown. The
    # in-work construction set is hidden in both supported revisions.
    expected = {part: None, body: 1, result: 0xc4, assemble: 1, solid: None,
                top[4]: 9, top[6]: 9, top[8]: 9, top[11]: 9}
    for group, owner, axes in ((datums[0], top[5], datums[1:6]), (datums[6], top[7], ()),
                               (datums[7], top[10], datums[8:])):
        _require(group == owner and fields(group, part, _FtrList=tuple).get('_FtrList', ()) == axes)
        expected[group] = 1
        for axis in axes:
            _require(cls(axis) == 'AxisSystem')
            item = fields(axis, group, _FtrList=tuple, _Coord=tuple, _Origin=int,
                          _XAxis=int, _YAxis=int, _ZAxis=int)
            refs = item['_FtrList']
            _require(item['_Coord'] == refs[:12] and tuple(map(cls, refs[:12])) == ('LENGTH',)*3 + ('Real',)*9)
            for ref in refs:
                owned(ref, axis)
            if len(refs) == 12:
                _require(len(item) == 2)
            else:
                _require(len(item) == 5 and cls(item['_Origin']) == 'GSMPoint'
                         and refs[12:] == (item['_XAxis'], item.get('_YAxis', item.get('_ZAxis')))
                         and all(cls(j) == 'FeatureREDGE' for j in refs[12:]))
            expected[axis] = 0xc4 if axis == datums[5] else 0xc5
    _tool_visual(visual, catalog, entities, expected)


def _check_placed(prt, rows, sources, graph, visual, catalog, ancestors, datums):
    """Follow the main body's result chain, not its later in-work datum."""
    entities = _unique_entities(rows)
    objects = [graph.frame(9) for _ in rows]
    _require(graph.at == graph.end and all(r.at < r.end for r in objects))
    part, body, result = ancestors
    roster = {'_FtrList': tuple}

    def cls(ident):
        _require(ident in entities)
        return _class_name(prt, entities[ident], catalog)

    def inline_class(ident):
        _require(ident in entities)
        ordinal, start, end = entities[ident]
        definition = _Reader(prt, sources[ordinal].at, end)
        _require(start is None and definition.byte() == 3)
        alias, kind = (definition.selector(feature=True) for _ in range(2))
        _require(0 <= alias < len(catalog) and 0 <= kind < len(catalog)
                 and definition.at == definition.end)
        return catalog[kind]

    def fields(ident, parent, expected, *, exact=False):
        _require(ident in entities)
        info = entities[ident]
        i = info[0]
        values = _mixed_fields(prt, info, sources[i], objects[i], catalog, parent, expected, exact=exact)
        children = values.get('_FtrList', ())
        _require(len(set(children)) == len(children) and all(j in entities for j in children))
        return values

    drilled = len(datums) == 1
    terminal = 'Chamfer' if drilled else 'EdgeFillet'
    _require(tuple(map(cls, ancestors)) == ('MechanicalPart', 'HybridBody', terminal))
    root = fields(part, None, dict(roster, MainTool=int, CurrentFeature=int, _PartProperties=int,
                                   _DefaultValuesObject=int, _ReferencePlanes=tuple), exact=True)
    top = root.get('_FtrList', ())
    _require(len(top) == 7+len(datums) and top[3] == root.get('MainTool') == body and top[6:-1] == datums
             and root.get('_ReferencePlanes') == top[:3] and root.get('_PartProperties') == top[4]
             and cls(root.get('_DefaultValuesObject')) == 'DefaultValuesBag'
             and tuple(map(cls, top[:-1])) == ('GSMPlane',)*3 + ('HybridBody', 'MechanicalPartProperties',
                 'TTRSSet') + ('AxisSystem',)*len(datums) and inline_class(top[-1]) == 'CATTPSSet')
    _require(fields(top[4], part, {'ResultIN': int}).get('ResultIN') == body)
    members = fields(body, part, roster, exact=True).get('_FtrList', ())
    point_count = 1 if drilled else 4
    _require(point_count+2 <= len(members) <= 512 and members[-point_count-1] == result
             and members[-1] == root.get('CurrentFeature') and not set(top).intersection(members))
    previous = output = None
    for ident in members[:-point_count]:
        kind = cls(ident)
        if kind == 'GSMPlane':
            plane = fields(ident, body, dict(roster, TypeObject=int), exact=True)
            _require(cls(plane.get('TypeObject')) == 'GSMPlaneOffset')
            fields(plane['TypeObject'], ident, {})
            continue
        _require(kind in ('Pad', 'Pocket', 'Hole', 'RectPattern', 'EdgeFillet', 'Chamfer'))
        item = fields(ident, body, dict(roster, ResultIN=_FieldOf, ResultOUT=int, ConicRatio=int,
                                       RibbonList=tuple), exact=kind == 'EdgeFillet' or ident == result)
        children = item.get('_FtrList', ())
        output = item.get('ResultOUT')
        _require(children and children[0] == output and cls(output) == 'Solid')
        fields(output, ident, {}, exact=True)
        if previous is None:
            _require(kind == 'Pad' and 'ResultIN' not in item)
        else:
            _require(item.get('ResultIN') == _FieldOf(previous, 'ResultOUT'))
        if kind == 'EdgeFillet':
            ratio = item.get('ConicRatio')
            ribbons = item.get('RibbonList', ())
            _require(ratio in children and cls(ratio) == 'Real' and ribbons
                     and len(set(ribbons)) == len(ribbons) and set(ribbons) <= set(children)
                     and all(cls(j) == 'CstEdgeRibbon' for j in ribbons))
        if drilled and ident == result:
            ribbons = item.get('RibbonList', ())
            _require(cls(previous) == 'EdgeFillet' and 'ConicRatio' not in item and len(ribbons) == 1
                     and ribbons[0] in children and cls(ribbons[0]) == 'ChamferRibbon')
            fields(ribbons[0], ident, roster)
        previous = ident
    _require(previous == result)

    # Only construction points may follow the saved material result.
    for point in members[-point_count:]:
        _require(cls(point) == 'GSMPoint')
        datum = fields(point, body, dict(roster, TypeObject=int), exact=True)
        point_class = cls(datum.get('TypeObject'))
        _require(point_class == 'GSMPointCenter' or (not drilled and point_class == 'GSMPointCoord'))
        fields(datum['TypeObject'], point, {})
    for axis, point in zip(datums, members[-len(datums):]):
        data = fields(axis, part, dict(roster, _Coord=tuple, _Origin=int, _XAxis=int, _YAxis=int), exact=True)
        refs = data.get('_FtrList', ())
        _require(len(refs) in (12, 14) and data.get('_Origin') == point and data.get('_Coord') == refs[:12]
                 and tuple(map(cls, refs[:12])) == ('LENGTH',)*3 + ('Real',)*9)
        if len(refs) == 14:
            _require(not drilled)
            _require((data.get('_XAxis'), data.get('_YAxis')) == refs[12:]
                     and all(cls(i) == 'FeatureREDGE' for i in refs[12:]))
        else:
            _require('_XAxis' not in data and '_YAxis' not in data)
        for ref in refs:
            fields(ref, axis, {})
    _placed_visibility(visual, catalog, entities, inline_class, {*ancestors, *datums, output}, drilled=drilled)


def _check_mixed(prt, rows, sources, graph, visual, catalog, ancestors, datums):
    objects = [graph.frame(9) for _ in rows]
    _require(graph.at == graph.end and all(r.at < r.end for r in objects),
             'CATPrtCont graph count mismatch')
    _require(rows, 'missing CATPrtCont entity table')
    start, options = rows[-1]
    _require(start is None)
    terminal, owner = _mixed_terminal_row(sources[-1], objects[-1], options, catalog)
    rows[-1] = (None, [terminal])
    entities = _unique_entities(rows)
    root_id, body_id, result_id = ancestors
    tool, axes = datums
    roster = {'_FtrList': tuple}

    def cls(ident):
        _require(ident in entities, 'unresolved CATPrtCont feature identity')
        return _class_name(prt, entities[ident], catalog)

    def fields(ident, parent, expected=roster):
        info = entities[ident]
        ordinal = info[0]
        return _mixed_fields(prt, info, sources[ordinal], objects[ordinal], catalog, parent, expected)

    _require(tuple(cls(i) for i in (*ancestors, *datums)) ==
             ('MechanicalPart', 'HybridBody', 'EdgeFillet', 'GSMTool', 'AxisSystem'),
             'not a supported mixed CATPrtCont solid path')
    root = fields(root_id, None, dict(roster, MainTool=int, CurrentFeature=int, _ReferencePlanes=tuple))
    _require(root.get('MainTool') == body_id and root.get('CurrentFeature') == result_id,
             'mixed CATPrtCont main body or current feature mismatch')
    members = root.get('_FtrList', ())
    _require(len(members) == len(set(members)) == 9 and all(i in entities for i in members)
             and root_id not in members and result_id not in members
             and members[3] == body_id and members[5] == tool and members[8] == axes
             and root.get('_ReferencePlanes') == members[:3]
             and tuple(cls(i) for i in (*members[:3], members[4], members[6])) ==
             ('GSMPlane', 'GSMPlane', 'GSMPlane', 'MechanicalPartProperties', 'TTRSSet'),
             'unexpected mixed CATPrtCont root membership')
    pmi = members[7]
    pmi_info = entities[pmi]
    pmi_source = sources[pmi_info[0]]
    inline = _Reader(prt, pmi_source.at, pmi_info[2])
    _require(pmi_info[1] is None and inline.byte() == 3)
    annotation_alias, annotation_class = (inline.selector(feature=True) for _ in range(2))
    _require(0 <= annotation_alias < len(catalog) and 0 <= annotation_class < len(catalog)
             and catalog[annotation_class] == 'CATTPSSet' and inline.at == inline.end,
             'invalid mixed CATPrtCont annotation set')
    ttrs = fields(members[6], root_id).get('_FtrList', ())
    _require(owner == members[6] and ttrs and ttrs[-1] == terminal[0]
             and len(set(ttrs)) == len(ttrs)
             and all(i in entities for i in ttrs), 'unresolved CATPrtCont TTRS membership')
    for ident in (*members[:3], members[4]):
        fields(ident, root_id)
    axis_members = fields(axes, root_id).get('_FtrList', ())
    _require(len(axis_members) == len(set(axis_members)) == 12
             and tuple(cls(i) for i in axis_members) == ('LENGTH',)*3 + ('Real',)*9,
             'unexpected mixed CATPrtCont axis membership')
    for ident in axis_members:
        _require(not fields(ident, axes), 'unexpected mixed CATPrtCont axis member roster')

    # Design-history members are distinct from the *empty saved-scene* BagRep.
    datum_members = fields(tool, root_id).get('_FtrList', ())
    _require(len(datum_members) == len(set(datum_members)) == 4
             and tuple(cls(i) for i in datum_members) == ('GSMPoint', 'GSMExtract', 'GSMExtract', 'GSMAssemble'),
             'unexpected mixed CATPrtCont geometrical set membership')
    for ident in datum_members:
        fields(ident, tool)

    history = fields(body_id, root_id).get('_FtrList', ())
    _require(len(history) == len(set(history)) == 4 and history[-1] == result_id
             and tuple(cls(i) for i in history) == ('Solid', 'GSMPoint', 'Pocket', 'EdgeFillet')
             and not set(history).intersection((*members, *datum_members, root_id)),
             'unexpected mixed CATPrtCont body history')
    seed, point, pocket, fillet = history
    _require(not fields(seed, body_id), 'unexpected mixed CATPrtCont seed membership')
    fields(point, body_id)
    pocket_fields = fields(pocket, body_id, dict(roster, ResultIN=int, ResultOUT=int, Profile=int))
    fillet_fields = fields(fillet, body_id, dict(roster, ResultIN=_FieldOf, ResultOUT=int))
    _require(pocket_fields.get('ResultIN') == seed
             and fillet_fields.get('ResultIN') == _FieldOf(pocket, 'ResultOUT'),
             'broken mixed CATPrtCont solid result chain')
    for ident, feature in ((pocket, pocket_fields), (fillet, fillet_fields)):
        output = feature.get('ResultOUT')
        children = feature.get('_FtrList', ())
        _require(children and children[0] == output and cls(output) == 'Solid'
                 and len(set(children)) == len(children) and all(i in entities for i in children),
                 'missing or ambiguous mixed CATPrtCont feature output')
        fields(output, ident)

    profile = pocket_fields.get('Profile')
    _require(profile in pocket_fields['_FtrList'] and cls(profile) == 'Profile')
    sketches = fields(profile, pocket, {'ProfileList': tuple}).get('ProfileList', ())
    _require(len(sketches) == 1 and sketches[0] in pocket_fields['_FtrList']
             and cls(sketches[0]) == 'PRTSketch', 'unresolved mixed CATPrtCont pocket profile')
    sketch = fields(sketches[0], pocket, dict(roster, AbsoluteAxis=int))
    support = sketch.get('AbsoluteAxis')
    _require(sketch.get('_FtrList', ()).count(support) == 1 and cls(support) == 'SketchSupport')
    _require(fields(support, sketches[0], {'OriginElts': tuple}).get('OriginElts') == (point,),
             'mixed CATPrtCont point is not the sketch support origin feature')

    annotations = {ordinal for ordinal, start, _ in entities.values() if start is None}
    visible = {entities[ident][0] for ident in (*ancestors, *datums)}
    _visibility(visual, catalog, len(rows), visible, annotations=annotations, strict_flags=True)


_R21_HEADER = (b'OSMX\xa4\x82\x00G\x00\x00\x00NOTHING-CNEXTINFOS-UpdateVersion-StreamBlock-'
               b'SafeEarlyBlock-StrongEarly&V5R21SP0HF0 built on 04-14-2011.20.00\xe7\x04')


def _pad_output(body, kinds, fields, owned, *, sketch_group=None):
    """Follow one Pad to its owned Solid and back to the single hidden sketch."""
    def only(kind):
        ident, = (i for i, name in kinds.items() if name == kind)
        return ident

    pad, solid, profile, sketch = map(only, ('Pad', 'Solid', 'Profile', 'PRTSketch'))
    output = fields(pad, body, _FtrList=tuple, Direction=int, ResultOUT=int, EndLimit=int,
                    Profile=int, StartLimit=int, SymRel=int, ThickThin1=int, ThickThin2=int)
    members = output.pop('_FtrList', ())
    if sketch_group is None:
        _require(len(members) == 11 and sketch in members)
    else:
        _require(len(members) == 9 and sketch not in members)
        owned(sketch, sketch_group)
    _require(len(members) == len(set(members))
             and output.get('ResultOUT') == solid and output.get('Profile') == profile
             and output.get('Direction') == only('Axis1') and output.get('SymRel') == only('RelationSymetric')
             and len(set(output.values())) == 8 and set(output.values()) <= set(members))
    for role, name in (('EndLimit', 'Limit'), ('StartLimit', 'Limit'),
                       ('ThickThin1', 'LENGTH'), ('ThickThin2', 'LENGTH')):
        _require(kinds.get(output[role]) == name)
    _require(all(kinds.get(i) == 'MFparameter' for i in set(members)-set(output.values())-{sketch}))
    for i in members:
        owned(i, pad)
    for i, kind in kinds.items():
        if kind in ('SolveManager', 'SketchSupport', '2DLine', '2DPoint', '2DCircle', 'ConstraintDYS'):
            owned(i, sketch)
        elif kind in ('2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection'):
            owned(i, only('SketchSupport'))
    fields(solid, pad)
    _require(fields(profile, pad, ProfileList=tuple).get('ProfileList') == (sketch,))
    return pad, sketch


def _socket_history(body, kinds, fields, owners):
    """Three successive Pads and two Pockets, each with its own hidden profile."""
    steps = tuple(i for i, k in kinds.items() if k in ('Pad', 'Pocket'))
    _require(tuple(map(kinds.get, steps)) == ('Pad',)*3 + ('Pocket',)*2)
    children = {}
    for i, owner in owners.items():
        children.setdefault(owner, set()).add(i)
    _require(children.get(body) == set(steps))
    roles = dict(Direction='Axis1', ResultOUT='Solid', EndLimit='Limit', Profile='Profile',
                 StartLimit='Limit', SymRel='RelationSymetric', ThickThin1='LENGTH', ThickThin2='LENGTH')
    prior = None
    for step in steps:
        output = fields(step, body, _FtrList=tuple, ResultIN=_FieldOf, **dict.fromkeys(roles, int))
        members = output.pop('_FtrList')
        _require(output.pop('ResultIN', None) == (_FieldOf(prior, 'ResultOUT') if prior else None)
                 and len(set(members)) == len(members) and set(members) == children[step]
                 and set(output) == set(roles) and len(set(output.values())) == len(roles)
                 and all(kinds.get(output[k]) == role for k, role in roles.items())
                 and set(output.values()) <= set(members))
        fields(output['ResultOUT'], step)
        sketch, = fields(output['Profile'], step, ProfileList=tuple)['ProfileList']
        _require(kinds[sketch] == 'PRTSketch' and sketch in members)
        rest = set(members) - set(output.values()) - {sketch}
        _require(len(rest) in (1, 2) and all(kinds[i] == 'MFparameter' for i in rest))
        profile = fields(sketch, step, _FtrList=tuple, SolveManager=int, AbsoluteAxis=int,
                         Geometries=_FieldOf, bloc_children=tuple, CurrentAxis=int)
        solver, axis = profile['SolveManager'], profile['AbsoluteAxis']
        _require(set(profile['_FtrList']) == children[sketch]
                 and len(profile['_FtrList']) == len(children[sketch])
                 and solver in children[sketch] and kinds[solver] == 'SolveManager'
                 and profile['Geometries'] == _FieldOf(solver, 'OutputGeoms')
                 and axis in children[sketch] and kinds[axis] == 'SketchSupport'
                 and profile.get('CurrentAxis', axis) == axis
                 and set(profile['bloc_children']) <= children[sketch] | children[axis])
        prior = step
    return steps


def _check_r21(prt, rows, sources, graph, visual, catalog, ancestors, sibling, high, socket, box=False):
    """One direct Solid with empty sibling, a single Pad, or a linked socket history."""
    entities = _unique_entities(rows)
    classes = ('CATCatalogManager', 'MechanicalPart', 'HybridBody', 'DefaultValuesBag',
               'MechanicalPartProperties', 'VOLUME', 'AREA', 'MASS') + ('GSMPlane', 'GSMInternal')*3
    kinds = {i: _class_name(prt, info, catalog) for i, info in entities.items()}
    if box:
        classes = classes[:2] + ('GSMTool', 'MechanicalTool') + classes[3:]
    _require(tuple(kinds.values())[:len(classes)] == classes)
    base = list(entities)[:len(classes)]
    if box:
        _require(not socket and sibling == base.pop(2) and high == max(entities)+1)
    _, part, body, defaults, properties, volume, area, mass, *construction = base
    objects = [graph.frame(9) for _ in rows]
    _require(graph.at == graph.end and all(r.at < r.end for r in objects))

    def fields(ident, parent, **schema):
        info = entities[ident]
        i = info[0]
        return _mixed_fields(prt, info, sources[i], objects[i], catalog, parent, schema, exact=True)

    planes = tuple(construction[::2])
    children = (*planes, body, properties)
    if socket:
        _require(sibling is None and high == max(entities))
        parents = {
            'HybridBody': ('Pad', 'Pocket'),
            'PRTSketch': ('SolveManager', 'SketchSupport', '2DLine', '2DPoint', '2DCircle',
                          'ConstraintDYS', 'FeatureFSUR'),
            'SketchSupport': ('2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection'),
            'ConstraintDYS': ('CstAttr_Dimension', 'CstAttr_DimensionAxis', 'LENGTH'),
            'FeatureFSUR': ('BrpRsur',), 'BrpRsur': ('ShortBrpLocation',),
            'RelationSymetric': ('Boolean',), 'Limit': ('PrismLimitType', 'LENGTH'),
        }
        parents['Pad'] = parents['Pocket'] = ('PRTSketch', 'Solid', 'Limit', 'Profile', 'Axis1',
                                               'RelationSymetric', 'LENGTH', 'MFparameter')
        owners = {}
        for ident in list(entities)[len(classes):]:
            info = entities[ident]
            i = info[0]
            obj = objects[i]
            dimension = kinds[ident].startswith('CstAttr_')
            head = _Reader(prt, obj.at+3, obj.end)
            if dimension:
                head.integer('feature')
            parent = head.integer('feature')
            _require(kinds[ident] in parents.get(kinds[parent], ()))
            _owned_payload(prt, info, sources[i], obj, parent, dimension=dimension)
            owners[ident] = parent
        steps = _socket_history(body, kinds, fields, owners)
        current = result = steps[-1]
    elif sibling is None or box:
        _require(box or high == max(entities))
        allowed = {'PRTSketch', 'SolveManager', 'SketchSupport', '2DAxis_Origin', '2DAxis_HDirection',
                   '2DAxis_VDirection', '2DLine', '2DPoint', '2DCircle', 'ConstraintDYS', 'LENGTH',
                   'Pad', 'Solid', 'Limit', 'PrismLimitType', 'Profile', 'Axis1', 'RelationSymetric',
                   'Boolean', 'MFparameter'}
        _require(set(list(kinds.values())[len(classes):]) <= allowed)
        def owned(ident, parent):
            i = entities[ident][0]
            _owned_payload(prt, entities[ident], sources[i], objects[i], parent)

        result, sketch = _pad_output(body, kinds, fields, owned, sketch_group=sibling)
        if box:
            children = (*planes, sibling, body, properties)
            _require(fields(sibling, part, _FtrList=tuple) == {'_FtrList': (sketch,)})
        current = result
    else:
        _require(high == 16 and tuple(kinds.values()) == classes + ('GSMTool', 'Solid'))
        current, result = list(entities)[-2:]
        _require(current == sibling)
        children += (sibling,)
        fields(result, body)
        fields(sibling, part)
    _require(ancestors == [part, body, result])
    root = fields(part, None, MainTool=int, CurrentFeature=int, _FtrList=tuple,
                  _DefaultValuesObject=int, _PartProperties=int, _ReferencePlanes=tuple)
    _require(root == dict(MainTool=body, CurrentFeature=current, _FtrList=children,
                          _DefaultValuesObject=defaults, _PartProperties=properties, _ReferencePlanes=planes))
    if box:
        _require(fields(body, part, _FtrList=tuple, ResultOUT=_FieldOf) ==
                 dict(_FtrList=(result,), ResultOUT=_FieldOf(result, 'ResultOUT')))
    else:
        _require(fields(body, part, _FtrList=tuple).get('_FtrList') == (steps if socket else (result,)))
    for plane, internal in zip(planes, construction[1::2]):
        _require(fields(plane, part, TypeObject=int).get('TypeObject') == internal)
    values = fields(properties, part, _FtrList=tuple, ResultIN=_FieldOf if box else int,
                    Volume=int, WetArea=int, Mass=int)
    source = _FieldOf(body, 'ResultOUT') if box else body
    _require(values == dict(_FtrList=(volume, mass, area), ResultIN=source, Volume=volume, WetArea=area, Mass=mass))

    # The box's tool has an appearance but no show override (C4).
    # The hidden sketch's CD is local, not a flag on the Pad.
    for ident, kind in kinds.items():
        expected = []
        if ident in planes:
            expected.append(('VPGlobal', b'\x8e\xe9\x84\x09\0'))
        if box and ident == body:
            expected = [('VPGlobal', b'\x8e\xea\x84\xc4\xff\1'), ('VPMesh', b'\x8e\xec\x84\3\xc3\xc3\xc3\0')]
        if not box and ident == sibling:
            expected.append(('VPGlobal', b'\x8e\xea\x84\xc4\xff\0'))
        if ident in planes or (sibling and not box and ident == result):
            expected.append(('FromArtToShape', b'\x83\x82'))
        if kind == 'PRTSketch':
            if not box:
                expected.append(('VPLine', b'\x8e\xeb\x84\x01\xff\xff\xff'))
            expected.append(('VPGlobal', b'\x8e\xea\x84\xcd\xff\0'))
        if kind in ('SketchSupport', '2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection',
                    '2DLine', '2DPoint', '2DCircle', 'ConstraintDYS'):
            count = visual.integer('visual')-1
            _require(count in (0, 3) if kind == 'ConstraintDYS' else count == 2)
            seen = set()
            for _ in range(count):
                index = visual.selector(extended_visual=True)
                _require(index < len(catalog) and catalog[index] not in seen)
                seen.add(catalog[index])
                if kind == 'ConstraintDYS':
                    _require(catalog[index] in ('vertical_offset', 'center_offset', 'vertical_callout_offset')
                             and visual.peek() == 0x87)
                else:
                    _require(catalog[index] in ('VPGlobal', 'FromArtToShape', 'VPLine', 'VPPoint')
                             and visual.peek() == (0x83 if catalog[index] == 'FromArtToShape' else 0x8e))
                _visual_value(visual)
            _require(kind == 'ConstraintDYS' or 'VPGlobal' in seen)
            continue
        _require(visual.integer('visual') == 1+len(expected))
        for key, packet in expected:
            index = visual.selector(extended_visual=box or sibling is None)
            _require(index < len(catalog) and catalog[index] == key
                     and prt[visual.skip(len(packet)):visual.at] == packet)
    _require(visual.at == visual.end)


def _thin_visibility(prt, rows, sources, graph, visual, catalog, ancestors, high):
    """R21 Thin Pad with a hidden sketch in the sibling and material in the body."""
    _require(ancestors == [2, 4, 44] and high == 60 and len(rows) == 56)
    entities = _unique_entities(rows)
    roster = (
        'CATCatalogManager MechanicalPart GSMTool MechanicalTool DefaultValuesBag '
        'MechanicalPartProperties VOLUME AREA MASS GSMPlane GSMInternal GSMPlane GSMInternal '
        'GSMPlane GSMInternal PRTSketch SolveManager SketchSupport 2DAxis_Origin '
        '2DAxis_HDirection 2DAxis_VDirection'.split()
        + ['2DLine']*4 + ['2DPoint']*4 + ['ConstraintDYS']*6
        + 'LENGTH ConstraintDYS LENGTH ConstraintDYS Pad Solid Limit PrismLimitType LENGTH '
          'Limit PrismLimitType LENGTH Profile Axis1 RelationSymetric Boolean LENGTH LENGTH '
          'MFparameter MFparameter String'.split()
    )
    _require(tuple(entities) == (*range(1, 36), 38, 39, *range(42, 61))
             and [_class_name(prt, info, catalog) for info in entities.values()] == roster)
    objects = [graph.frame(9) for _ in rows]
    _require(graph.at == graph.end)
    _require(prt[objects[0].at:objects[0].end] == b'\x01\x34\x7c\x0a\x07\0\0\0\xfe')

    # The root/tool rosters and the Profile repeat each child's definition key.
    secondary = {}
    for k in (3, 4, 6, 10, 12, 14, 16, 44, 60):
        i, _, delimiter = entities[k]
        at = delimiter + 11 + (k in (3, 4, 16, 44))
        secondary[k] = _Reader(prt, at, sources[i].end).integer('feature')
        _require(secondary[k] != 0)

    owners = {
        None: (2, 5), 2: (3, 4, 6, 10, 12, 14), 3: (16,), 4: (44, 60),
        6: (7, 8, 9), 10: (11,), 12: (13,), 14: (15,),
        16: (17, 18, *range(22, 36), 39, 43), 18: (19, 20, 21), 39: (38,), 43: (42,),
        44: (45, 46, 49, 52, 53, 54, 56, 57, 58, 59), 46: (47, 48), 49: (50, 51), 54: (55,),
    }
    payloads = {}
    for parent, children in owners.items():
        for k in children:
            info = entities[k]
            i = info[0]
            obj = objects[i]
            payload = _owned_payload(prt, info, sources[i], obj, parent, thin_tool=k == 4)
            _require(prt[payload.end-1] == 0xfe)
            stored = 16 <= k <= 35 or k in (3, 4, 39, 43, 44, 46, 49, 52, 53, 58, 59)
            _require(prt[obj.at] == (4 if parent is None else 0x54 if stored else 0x14))
            if stored:
                storage = parent if 17 <= k <= 29 else 2
                _require(prt[payload.at-7] == 0x81 + storage)
            payloads[k] = payload

    def match(k, **expected):
        payload = payloads[k]
        schema = {name: type(value) for name, value in expected.items()}
        _require(_graph_fields(objects[entities[k][0]], catalog, schema, payload=payload,
                               exact=True, secondary=secondary) == expected)
        _require(payload.at == payload.end)

    planes = (10, 12, 14)
    match(2, MainTool=4, CurrentFeature=44, _FtrList=(*planes, 3, 4, 6),
          _DefaultValuesObject=5, _PartProperties=6, _ReferencePlanes=planes)
    match(3, _FtrList=(16,))
    match(4, _FtrList=(44, 60), MaterialLiteral=60, ResultOUT=_FieldOf(44, 'ResultOUT'))
    match(6, _FtrList=(7, 9, 8), ResultIN=_FieldOf(4, 'ResultOUT'), Volume=7, WetArea=8, Mass=9)
    for k in planes:
        match(k, TypeObject=k+1)
    match(16, _FtrList=owners[16], SolveManager=17, AbsoluteAxis=18, CurrentAxis=18,
          bloc_children=(22, 21, 23, 20, 24, 25, 19), Geometries=_FieldOf(17, 'OutputGeoms'))
    match(18, _FtrList=(19, 20, 21), GenerElts=10)
    match(44, _FtrList=(45, 53, 46, 49, 54, 52, 56, 57, 58, 59), ResultOUT=45,
          Direction=53, EndLimit=46, StartLimit=49, SymRel=54, Profile=52, ThickThin1=56, ThickThin2=57)
    match(45)
    match(52, ProfileList=(16,))
    match(60)
    _thin_visual(visual, catalog, entities)


def _thin_visual(visual, catalog, entities):
    hidden_plane = (('VPGlobal', '8ee9840900'), ('FromArtToShape', '8382'))
    axis = ('VPGlobal', '8eea84c4ff00')
    sketch_element = ('VPGlobal', '8eea84e6ff00')
    styles = {4: (('VPMesh', '8eeb8401414141'),), 16: (('VPGlobal', '8eea84cdff00'),)}
    styles.update((k, hidden_plane) for k in (10, 12, 14))
    styles.update((k, (sketch_element if k == 19 else axis, ('FromArtToShape', '8382'))) for k in range(18, 22))
    styles.update((k, (('VPLine', '8eed8419ffffff0102'), sketch_element)) for k in range(22, 26))
    styles.update((k, (('VPPoint', '8eec84058c8c8c08'), sketch_element)) for k in range(26, 30))

    def take(name, raw):
        i = visual.selector(extended_visual=True)
        _require(i < len(catalog) and catalog[i] == name and catalog.count(name) == 1)
        packet = bytes.fromhex(raw)
        at = visual.skip(len(packet))
        _require(visual.data[at:visual.at] == packet)

    for k in entities:
        if k in (39, 43):
            _require(visual.integer('visual') == 4)
            take('vertical_callout_offset', '87e8')
            for name in ('center_offset', 'vertical_offset'):
                take(name, '87e6')
                _require(abs(unpack_from('<d', visual.data, visual.skip(8))[0]) < 100)
        else:
            expected = styles.get(k, ())
            _require(visual.integer('visual') == 1+len(expected))
            for name, raw in expected:
                take(name, raw)
    _require(visual.at == visual.end)


def _material_row(prt, row, catalog):
    # The final String has exactly two class selectors. A later EA can
    # be part of the serialized reference following the identity.
    start, options = row
    _require(start is not None)
    prefix = _Reader(prt, start, len(prt))
    _require(prefix.byte() == prefix.byte() == 0)
    for name in ('String', 'Material'):
        index = prefix.selector(feature=True)
        _require(0 <= index < len(catalog) and catalog[index] == name)
    return start, [pair for pair in options if pair[1] == prefix.at]


def _chamfer_visibility(prt, rows, sources, graph, visual, catalog, ancestors, high, compact, root_style):
    if root_style:
        _require(len(rows) == 88)
        rows = [*rows[:-1], _material_row(prt, rows[-1], catalog)]
    entities = _unique_entities(rows)
    objects = [graph.frame(9) for _ in rows]
    _require(graph.at == graph.end)
    if root_style:
        _require(not compact and (high, max(entities), len(rows)) == (127, 127, 88))
    elif compact:
        _require((high, max(entities), len(rows)) == (126, 109, 88))
    else:
        _require(high == max(entities))
    kinds = {i: _class_name(prt, info, catalog) if info[1] is not None else None
             for i, info in entities.items()}
    path = ('MechanicalPart', 'MechanicalTool', 'PRTSketch', 'Pad', 'Solid', 'Chamfer', 'Solid')
    features = [i for i in entities if kinds[i] in path]
    _require(tuple(kinds[i] for i in features) == path)
    root, tool, sketch, pad, first, chamfer, solid = features
    _require(ancestors == [root, tool, chamfer])

    def fields(i, parent, **schema):
        j = entities[i][0]
        payload = _owned_payload(prt, entities[i], sources[j], objects[j], parent,
                                 tool=True, styled=not compact and i == (root if root_style else tool))
        return _graph_fields(objects[j], catalog, schema, payload=payload)

    if root_style:
        _require(kinds[high] == 'String')
        fields(high, root)
        fields(sketch, tool)
        _require(fields(root, None, MainTool=int, CurrentFeature=int, _FtrList=tuple) ==
                 dict(MainTool=tool, CurrentFeature=chamfer, _FtrList=(3, 5, 7, tool, 11, 20, high)))
    else:
        _require(fields(root, None, MainTool=int, CurrentFeature=int) ==
                 dict(MainTool=tool, CurrentFeature=chamfer if compact else tool))
    result = fields(tool, root, ResultOUT=_FieldOf, _FtrList=tuple)
    roster = (sketch, pad, chamfer)
    if not compact and not root_style:
        _require(kinds[high] == 'String')
        roster += (high,)
    _require(result['ResultOUT'] == _FieldOf(chamfer, 'ResultOUT') and result['_FtrList'] == roster)
    _require(fields(pad, tool, ResultOUT=int) == dict(ResultOUT=first))
    _require(fields(chamfer, tool, ResultIN=_FieldOf, ResultOUT=int) ==
             dict(ResultIN=_FieldOf(pad, 'ResultOUT'), ResultOUT=solid))
    fields(first, pad)
    fields(solid, chamfer)

    # This R21 profile has fixed 81-style packets, not the 84-style
    # overrides of the other readers. Admit no other path properties.
    edge = [('VPEdge', b'\x8e\xe9\x81\1\0')]
    styles = {pad: edge, chamfer: edge, tool: [
        ('VPEdge', b'\x8e\xe9\x81\x23\0'), ('VPMesh', b'\x8e\xed\x81\x19\0\0\0\1\2'),
        ('PointVisuAttr', b'\x8e\xec\x81\3\x83\xaa\xd6\xff')]}
    if compact or root_style:
        styles[pad] = styles[chamfer] = [('VPMesh', b'\x8e\xe9\x81\1\0')]
        styles[tool] = [('VPMesh', b'\x8e\xe9\x81\x23\0'), ('VPEdge', b'\x8e\xec\x81\3\x83\xaa\xd6\xff'),
                        ('PointVisuAttr', b'\x8e\xed\x81\x19\0\0\0\1\2')]
    for i, kind in kinds.items():
        count = visual.integer('visual') - 1
        _require(0 <= count <= 5)
        if i in features and i != sketch:
            expected = styles.get(i, [])
            _require(count == len(expected))
            for key, packet in expected:
                _require(catalog[visual.selector(extended_visual=True)] == key
                         and prt[visual.skip(len(packet)):visual.at] == packet)
            continue
        for _ in range(count):
            index = visual.selector(extended_visual=True)
            _require(index <= len(catalog))
            key = catalog[index] if index < len(catalog) else None
            if kind in ('ConstraintDYS', 'MFparameter'):
                _require(key in ('vertical_offset', 'center_offset', 'vertical_callout_offset')
                         and visual.peek() == 0x87)
            elif key == 'VPGlobal':
                _require(kind in ('GSMPlane', '2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection')
                         and prt[visual.skip(2):visual.at] == b'\x83\x82')
                continue
            else:
                _require(kind in ('GSMPlane', 'PRTSketch', '2DCircle') and visual.peek() == 0x86
                         and (key in ('MeshVisuAttr1', 'MeshVisuAttr', 'EdgeVisuAttr', 'FromArtToShape')
                              or (key is None and i == sketch)))
            _visual_value(visual)
    _require(visual.at == visual.end)


def _sleeve_visibility(prt, rows, sources, graph, visual, catalog, ancestors, high, short_graph):
    """R21 Shaft and two linked Thread outputs, with an empty GSM sibling."""
    if short_graph:
        sketch, shaft, first_thread, last_thread, table, material = 70, 101, 114, 170, 189, 201
        extra, keyed, expected_size = (45, material), (45,), (201, 96)
    else:
        sketch, shaft, first_thread, last_thread, table, material = 16, 66, 89, 164, 183, 187
        extra, keyed, expected_size = (44, 49, material, 193), (44, 49), (205, 120)
    solid, profile, end, start, thin1, thin2, param1, param2 = range(shaft+1, shaft+9)
    _require(ancestors == [2, 4, last_thread] and (high, len(rows)) == expected_size)
    entities = _unique_entities(rows)
    objects = [graph.frame(9) for _ in rows]
    kinds = {k: _class_name(prt, info, catalog) for k, info in entities.items()}
    active = ('MechanicalPart', 'GSMTool', 'MechanicalTool', 'PRTSketch', 'Shaft', 'Thread', 'Solid')
    _require(graph.at == graph.end and [(k, kind) for k, kind in kinds.items() if kind in active] ==
             [(2, 'MechanicalPart'), (3, 'GSMTool'), (4, 'MechanicalTool'), (sketch, 'PRTSketch'),
              (shaft, 'Shaft'), (solid, 'Solid'), (first_thread, 'Thread'), (first_thread+1, 'Solid'),
              (last_thread, 'Thread'), (last_thread+1, 'Solid')])
    _require(kinds.get(1) == 'CATCatalogManager' and kinds.get(5) == 'DefaultValuesBag'
             and kinds.get(6) == 'MechanicalPartProperties' and kinds.get(profile) == 'Profile'
             and kinds.get(table) == 'DesignTable' and kinds.get(material) == 'String')
    allowed = {
        'MechanicalPart': ('GSMTool', 'MechanicalTool', 'String', 'GSMPlane', 'MechanicalPartProperties',
                           'RelationSet', 'ParameterSet'),
        'MechanicalTool': ('PRTSketch', 'Thread', 'Shaft'),
        'MechanicalPartProperties': ('VOLUME', 'AREA', 'MASS'),
        'DefaultValuesBag': ('DesignTable',), 'DesignTable': ('Integer', 'Boolean', 'DTTextSheet'),
        'GSMPlane': ('GSMInternal',), 'ParameterSet': ('LENGTH',), 'ConstraintDYS': ('LENGTH',),
        'RelationSet': ('RelationExpFct',), 'RelationExpFct': ('Boolean', 'Formula'),
        'PRTSketch': ('ConstraintDYS', 'SolveManager', '2DLine', 'SketchSupport', '2DPoint'),
        'SketchSupport': ('2DAxis_HDirection', '2DAxis_VDirection', '2DAxis_Origin'),
        'Shaft': ('MFparameter', 'Solid', 'LENGTH', 'ANGLE', 'Profile'),
        'Thread': ('MFparameter', 'String', 'Boolean', 'Solid', 'LENGTH', 'FeatureRSUR'),
        'FeatureRSUR': ('BrpRsur',), 'BrpRsur': ('ShortBrpLocation',),
    }
    children = {k: set() for k in entities}
    for k, (i, _, _) in entities.items():
        if k == 1:
            continue
        obj = objects[i]
        head = _Reader(prt, obj.at+3, obj.end)
        parent = None if k in (2, 5) else head.integer('feature')
        if parent is not None:
            _require(kinds[k] in allowed.get(kinds.get(parent), ()))
            children[parent].add(k)
        _owned_payload(prt, entities[k], sources[i], obj, parent,
                       styled=k == 2, sleeve_root=k == 2)
        if k in (3, 4, shaft, profile, first_thread, last_thread):
            # Profile 103's owner takes two bytes, moving the storage marker.
            offset = 5 if short_graph and k == profile else 4
            _require(prt[obj.at+offset] == 0x83)

    # The root/tool rosters and the Profile repeat a key from each
    # child definition. Reference-plane and operation lists use zero.
    secondary = {}
    for child in (*children[2], *children[4]):
        i, _, delimiter = entities[child]
        offset = (18 if not short_graph and child == material else
                  6 + (child in (3, 4, *keyed, sketch, shaft, first_thread, last_thread)))
        pos = delimiter + 5 + offset
        _require(pos+5 <= sources[i].end and prt[pos] == 0x80)
        secondary[child] = unpack_from('<I', prt, pos+1)[0]

    def match(k, **expected):
        obj = objects[entities[k][0]]
        schema = {name: type(value) for name, value in expected.items()}
        _require(_graph_fields(obj, catalog, schema, exact=True, secondary=secondary) == expected)
        if '_FtrList' in expected:
            _require(children[k] == set(expected['_FtrList']))

    planes = (10, 12, 14)
    match(2, MainTool=4, CurrentFeature=last_thread, MaterialLiteral=material, _PartProperties=6,
          _FtrList=(*planes, 3, 4, 6, *extra), _DefaultValuesObject=5, _ReferencePlanes=planes)
    match(3)
    _require(not children[3])
    match(4, _FtrList=(sketch, shaft, first_thread, last_thread), ResultOUT=_FieldOf(last_thread, 'ResultOUT'))
    match(6, _FtrList=(7, 9, 8), Volume=7, WetArea=8, Mass=9, ResultIN=_FieldOf(4, 'ResultOUT'))
    match(shaft, StartAngle=start, ThickThin1=thin1, EndAngle=end, Profile=profile, ResultOUT=solid, ThickThin2=thin2,
          _FtrList=(solid, end, start, profile, thin1, thin2, param1, param2))
    match(profile, ProfileList=(sketch,))
    for k, previous in ((first_thread, shaft), (last_thread, first_thread)):
        names = ('ResultOUT', 'Diameter', 'Depth', 'Pitch', 'SupportDiameter', 'SupportDepth',
                 'ThreadDescription', 'StandardType', 'InternalDiameter', 'RotationSide', 'FaceSupport', 'FaceLimit')
        values = {name: k+j for j, name in zip((*range(1, 12), 14), names)}
        if k == last_thread:
            values['StandardTable'] = table
        match(k, ResultIN=_FieldOf(previous, 'ResultOUT'), _FtrList=tuple(k+j for j in (*range(1, 12), 14, 17, 18)),
              **values)
    for k in (solid, first_thread+1, last_thread+1):
        match(k)
    if short_graph:
        relation, = keyed
        _require(kinds.get(relation) == 'RelationSet' and not children[relation])
        match(relation)
        # Bind the remaining owned rows, not just the operation rosters.
        expected_children = {5: {table}, table: {190, 191, 192},
                             sketch: {*range(71, 73), *range(76, 89), 91, 93, 95, 96, 97, 113},
                             72: {73, 74, 75}, 91: {92}, 93: {94}, 113: {112}}
        for k in planes:
            expected_children[k] = {k+1}
        for k in (first_thread, last_thread):
            for offset in (11, 12, 14, 15):
                expected_children[k+offset] = {k+offset+1}
        nonleaves = {2, 4, 6, shaft, first_thread, last_thread, *expected_children}
        _require(all(children.get(k) == refs for k, refs in expected_children.items())
                 and all(not refs for k, refs in children.items() if k not in nonleaves)
                 and all(kinds.get(k) == 'ConstraintDYS' for k in (91, 93, 113)))

    for k, kind in kinds.items():
        count = visual.integer('visual')-1
        _require(0 <= count <= 4)
        fields = {}
        for _ in range(count):
            index = visual.selector(extended_visual=True)-1
            _require(0 <= index < len(catalog) and catalog[index] not in fields)
            start = visual.at
            _visual_value(visual)
            fields[catalog[index]] = prt[start:visual.at]
        if k == 4:
            _require(fields == dict(VPMesh=bytes.fromhex('8eeb840183aad6')))
        elif k == sketch:
            _require(fields == dict(VPLine=bytes.fromhex('8eeb8401ffffff'), VPGlobal=bytes.fromhex('8eea84cdff00')))
        elif kind == 'GSMPlane':
            _require(fields == dict(VPGlobal=bytes.fromhex('8ee9840900'), FromArtToShape=b'\x83\x82'))
        elif kind == 'RelationExpFct':
            _require(fields == dict(CATCkeRelationVersion=b'\x84\x82'))
        elif kind == 'ConstraintDYS':
            offsets = {'vertical_offset', 'center_offset', 'vertical_callout_offset'}
            if short_graph:
                _require(set(fields) == (offsets if k in (91, 93, 113) else set()))
            else:
                _require(not fields or set(fields) == offsets | {'VPGlobal'})
        elif kind in ('2DPoint', '2DLine', 'SketchSupport', '2DAxis_Origin', '2DAxis_HDirection', '2DAxis_VDirection'):
            _require(count == 2 and 'VPGlobal' in fields and set(fields) <= {'VPGlobal', 'VPLine', 'VPPoint', 'FromArtToShape'})
        else:
            _require(not fields)
    _require(visual.at == visual.end)


def _linked_visibility(prt, rows, sources, graph, visual, catalog, ancestors, high, linked):
    """Closed R21 graph for the imported Solid28 and its numbered color locators."""
    _, layout = linked
    faces = getattr(layout, 'faces', 17)  # Existing callers may supply a minimal 17-face Shell.
    _require(faces in (17, 26), 'unsupported linked CATIA face count')
    material = 107 if faces == 26 else None
    _require(ancestors == [2, 9, 28] and high == len(rows) == 28+3*faces+bool(material))
    if material:
        _require(len(set(catalog)) == len(catalog), 'ambiguous linked CATPrtCont catalog')
    entities = _unique_entities(rows)
    objects = [graph.frame(9) for _ in rows]
    _require(tuple(entities) == tuple(range(1, high+1)) and graph.at == graph.end)
    _require(objects[0].data[objects[0].at:objects[0].end] == b'\x01\x34\x7c\x0a\x07\0\0\0\xfe')
    face_features = tuple(range(29, 29+3*faces, 3))
    root_children = (3, 5, 7, 9, 11, 27) + ((material,) if material else ())
    secondary = {}
    for child in (*root_children, 28, 18, 22, 26):
        i, _, delimiter = entities[child]
        pos = delimiter + (12 if child in (27, 28) else 11)
        _require(pos+5 <= sources[i].end and prt[pos] == 0x80)
        secondary[child] = unpack_from('<I', prt, pos+1)[0]
        _require(secondary[child] != 0)

    def match(k, kind, parent, *, storage=False, keys=(), **expected):
        info = entities[k]
        obj = objects[info[0]]
        _require(_class_name(prt, info, catalog) == kind)
        payload = _owned_payload(prt, info, sources[info[0]], obj, parent, tool=True,
                                 styled=material is not None and k == 2)
        lead = 4 if parent is None else 0x54 if storage else 0x14
        _require(prt[obj.at] == lead and (not storage or prt[payload.at-7] == 0x83))
        schema = {name: type(value) for name, value in expected.items()}
        tokens = {key: secondary[key[-1] if isinstance(key, tuple) else key] for key in keys}
        _require(_graph_fields(obj, catalog, schema, payload=payload, exact=True, secondary=tokens) == expected
                 and payload.at == payload.end)

    _require(_class_name(prt, entities[1], catalog) == 'CATCatalogManager')
    match(2, 'MechanicalPart', None, keys=root_children, _PartProperties=11, _FtrList=root_children,
          _DefaultValuesObject=10, _ReferencePlanes=(3, 5, 7), CurrentFeature=9, MainTool=9,
          **({'MaterialLiteral': material} if material else {}))
    if material:
        match(material, 'String', 2)
        _linked_material(prt, sources, entities, catalog, material, secondary[material], secondary[28])
    for plane in (3, 5, 7):
        match(plane, 'GSMPlane', 2, storage=True, TypeObject=plane+1)
        match(plane+1, 'GSMInternal', plane)
    match(9, 'MechanicalTool', 2, keys=(28,), _FtrList=(28,), ResultOUT=28)
    match(10, 'DefaultValuesBag', None)
    match(11, 'MechanicalPartProperties', 2, storage=True, _FtrList=(12, 14, 13),
          Volume=12, WetArea=13, Mass=14, ResultIN=_FieldOf(9, 'ResultOUT'))
    for k, kind in enumerate(('VOLUME', 'AREA', 'MASS'), 12):
        match(k, kind, 11, storage=True)
    axis_children = tuple(range(15, 27))
    for k in axis_children:
        match(k, 'LENGTH' if k < 18 else 'Real', 27)
    # The axis keys are repeated by _Coord, but not by its _FtrList.
    match(27, 'AxisSystem', 2, storage=True, keys=tuple(('_Coord', k) for k in (18, 22, 26)),
          _FtrList=axis_children, _Coord=axis_children)
    match(28, 'Solid', 9, storage=True, _FtrList=face_features)
    for number, k in enumerate(face_features, 1):
        match(k, 'FeatureRSUR', 28, storage=True, Label=k+1)
        match(k+1, 'BrpRsur', k, _Support=k+2)
        match(k+2, 'ShortBrpLocation', k+1, _SpecList=(28,))
        _require(prt[entities[k][2]+11] == 0x81+number)
        location = sources[entities[k+2][0]]
        label = f'2(E,*{number:X})'.encode('ascii')
        packet = _Reader(prt, location.at, location.end)
        packet.byte()
        packet.frame(6)
        value = packet.frame(7)
        for name, raw in (('_Label', b'\xa3\xe8\xe0\x0a\x37' + bytes((0x81+len(label), 0x81)) + label + b'\xfe'),
                          ('_SpecList', b'\x82\xe9\xe0\x17\x08\x37\xfe\xfe\xfe')):
            selector = value.byte()-0x34
            start = value.skip(len(raw))
            _require(0 <= selector < len(catalog) and catalog[selector] == name and catalog.count(name) == 1
                     and prt[start:value.at] == raw)
        _require(value.at == value.end)
        at = entities[k+2][2]+5
        _require(prt[at] == 0x80 and packet.end-packet.at == 6 and prt[packet.at] == 0x80
                 and unpack_from('<I', prt, packet.at+1)[0]+1 == unpack_from('<I', prt, at+1)[0]
                 and prt[packet.at+5] == prt[at+5])

    _linked_visual(visual, catalog, entities, face_features, inherited_solid=material is not None)
    owner_keys = {}
    for k in (3, 5, 7, 27, 28):
        i, _, delimiter = entities[k]
        at = delimiter + (16 if k < 9 else 17)
        _require(at+5 <= sources[i].end and prt[at] == 0x80)
        owner_keys[k] = prt[at+1:at+5]
    _linked_brp(*linked, owner_keys)


def _linked_material(prt, sources, entities, catalog, material, key, solid_key):
    """Check the material literal and the keyed references in the paired definitions."""
    def source(k):
        i, _, delimiter = entities[k]
        row = _Reader(prt, sources[i].at, sources[i].end)
        return row, delimiter

    def name(reader):
        index = reader.selector(feature=True)
        _require(0 <= index < len(catalog))
        return catalog[index]

    def named(reader, expected):
        _require(name(reader) == expected and catalog.count(expected) == 1)

    def expect(reader, raw):
        start = reader.skip(len(raw))
        _require(prt[start:reader.at] == raw, 'invalid CATPrtCont material')

    literal, delimiter = source(material)
    expect(literal, b'\x02')
    definition = literal.frame(6)
    expect(definition, b'\0\0')
    named(definition, 'String')
    named(definition, 'Material')
    _require(definition.at == delimiter)
    bindings = _Reader(prt, delimiter+11, definition.end)
    expect(bindings, b'\x80' + pack('<I', key) + b'\x80')
    storage = bindings.word()
    _require(storage != 0 and key < 0xffffffff)
    expect(bindings, b'\x81\x03')
    bindings.byte()  # Runtime already bound to the graph head by match().
    _require(bindings.at == bindings.end)
    attrs = literal.frame(7)
    expect(attrs, b'\xfe')
    _require(attrs.at == attrs.end)
    expect(literal, b'\x84\x93\x82')
    named(literal, 'String')
    # The label is data, not a style packet or an owner key. No material is rendered here.
    label = name(literal)
    _require(label.strip() and label.isprintable(), 'invalid CATPrtCont material label')
    expect(literal, b'\x81\x49')
    _require(literal.at == literal.end)

    root, delimiter = source(2)
    expect(root, b'\0')
    definition = root.frame(6)
    expect(_Reader(prt, delimiter+11, definition.end), b'\x80' + pack('<I', key+1) + b'\x80' + pack('<I', storage))
    attrs = root.frame(7)
    named(attrs, 'MaterialLiteral')
    expect(attrs, b'\x82\xe8\xc0\x17\x37\xfe\xfe')
    named(attrs, '_PartProperties')
    attrs.integer('feature')
    expect(attrs, b'\xe8\xc0\x17\x37\xfe\xfe')
    named(attrs, '_FtrList')
    expect(attrs, b'\x80' + pack('<I', key) + b'\xe8\xf4\x1a\x37\xfe\xfe')

    tool, _ = source(9)
    expect(tool, b'\0')
    tool.frame(6)
    attrs = tool.frame(7)
    native_key = b'\x80' + pack('<I', solid_key)
    named(attrs, '_FtrList')
    expect(attrs, native_key + b'\xe8\xf4\x1a\x37\xfe\xfe')
    named(attrs, 'ResultOUT')
    expect(attrs, native_key + b'\xe8\xd8\x17\x37\xfe\xfe\xfe')
    _require(attrs.at == attrs.end)


def _linked_visual(visual, catalog, entities, face_features, *, inherited_solid=False):
    # With material the Solid inherits show from the tool; its appearance
    # packets are otherwise identical. Only RSURs may carry face graphics.
    expected = {k: (('VPGlobal', '8ee9840900'), ('FromArtToShape', '8382')) for k in (3, 5, 7)}
    expected[9] = (('VPGlobal', '8ee9840000'), ('VPMesh', '8eeb840183aad6'))
    expected[27] = (('VPLine', '8ee9840801'), ('VPGlobal', '8eea84cdff00'))
    expected[28] = (('FromArtToShape', '8382'), ('VPMesh', '8ee88400'))
    if not inherited_solid:
        expected[28] = (('VPGlobal', '8ee9840100'), *expected[28])
    expected.update((k, (('FeatureForColor', '81'), ('VPMesh', '8eeb8401d2d2ff'))) for k in face_features)
    for k in entities:
        props = expected.get(k, ())
        _require(visual.byte() == 0x81 + len(props))
        for name, raw in props:
            index = visual.selector(feature=True) if visual.peek() != 0x32 else -1
            _require(0 <= index < len(catalog) and catalog[index] == name and catalog.count(name) == 1)
            raw = bytes.fromhex(raw)
            at = visual.skip(len(raw))
            _require(visual.data[at:visual.at] == raw)
    _require(visual.at == visual.end)


def _linked_brp(data, layout, owner_keys):
    """Bind CATMFBRP owners and their children to this profile's allocation graph."""
    def links(addr, kind, flag=3):
        return references(addr, layout.record(addr, kind, flag))[0]

    faces = getattr(layout, 'faces', 17)
    _require(faces in (17, 26), 'unsupported linked CATIA face count')
    profile26 = faces == 26
    axis_marker, solid_marker = (0x09b460, 0x09b460) if profile26 else (0x0a5c58, 0x0a9ad8)
    # owner row, CATPrtCont feature, CGM body, first child row, count, owner marker
    owners = ((1, 3, 3, 2, 5, 0x080e80), (7, 5, 41, 8, 5, 0x08aac0),
              (13, 7, 79, 14, 5, 0x08d1d0), (30, 27, 121, 31, 9, axis_marker),
              (40, 28, 191, 42, faces, solid_marker))
    reader = _Reader(data)

    def expect(raw):
        start = reader.skip(len(raw))
        _require(data[start:reader.at] == raw, 'invalid CATMFBRP owner or locator')

    def row(kind, ident, raw):
        expect(pack('<HII', kind, ident, len(raw)))
        expect(raw)

    try:
        expect(pack('<HBII', 13, 1, 40, len(owners)))
        for owner, feature, body, first, n, marker in owners:
            row(2, owner, b'\0' + owner_keys[feature] + pack('<IHIBI', marker, 4, feature, feature >= 27, n)
                + pack(f'<{n}I', *range(first, first+n)) + pack('<2xHHI6x', 1, 4, body))
        expect(pack('<I', sum(owner[4] for owner in owners)))

        for owner, feature, body, first, n, _ in owners:
            (child,) = links(body, 91, 19)
            if feature == 28:
                _require(child == 192 and links(child, 101) == [193] and links(193, 96) == [194])
                roster = links(194, 97)
                _require(len(roster) == len(set(roster)) == n and tuple(roster) == tuple(layout.senses))
                for j, face in enumerate(reversed(roster)):
                    _require(links(face, 95)[0] == layout.carriers[face])
                    row(3, first+j, pack('<I3xHI2xBHIHHIB', owner, 4, n-j, 1, 1, 68 if profile26 else 59,
                                         1, 4, face, 0))
                continue
            faces = links(child, 97)
            if feature < 9:
                (face,) = faces
                _, loop = links(face, 95, 131)
                trim = links(loop, 98)
                _require(len(trim) == 9)
                addresses = [face, *trim[1::2]]
                labels = b'2345'
            else:
                _require(len(faces) == 3 and len(set(faces)) == 3)
                addresses = []
                for face in faces:
                    _, loop = links(face, 95)
                    trim = links(loop, 98)
                    _require(len(trim) == 9)
                    addresses.extend((face, trim[3], trim[5]))
                labels = b'145267389'
            _require(len(addresses) == len(set(addresses)) == n)
            for j, address in enumerate(addresses):
                if feature < 9 and j == 0:
                    locator = bytes(10)
                else:
                    if feature < 9 or j % 3:
                        layout.record(address, 94)
                    label = labels[j-1 if feature < 9 else j]
                    locator = pack('<3xHIB2xHx', 5, 1, label, feature == 27)
                row(3, first+j, pack('<I', owner) + locator + pack('<HHIB', 1, 4, address, 0))
        trailer = ('000000000200000005001d0000000f000000010004000e00000001000000010030'
                   '050044000000100000000100040003000000010000000200323801001d00000000000000' if profile26 else
                   '000000000200000005003b0000001000000001000400030000000100000002003238'
                   '0500540000000f000000010004000e0000000100000001003001005400000000000000')
        expect(bytes.fromhex(trailer))
        _require(reader.at == reader.end, 'unexpected CATMFBRP trailing data')
    except (IndexError, KeyError) as error:
        raise ValueError('missing CATMFBRP allocation') from error


def check_visibility(prt: bytes, ancestors: list[int], *, sibling=None, datums=None,
                     mixed=False, r21=False, socket=False, chamfer=False, compact=False, box=False,
                     root_style=False, sleeve=False, linked=None, thin=False, short_graph=False) -> None:
    """Return None for a visible PartBody, or raise ValueError.

    Pass the selected CATPrtCont stream and root-to-leaf BagRep identities.
    The caller must already have verified all BagRep vis bytes are 1 and
    that the allocation slot appears in CATSeeBodyCont. For mixed=True, the
    caller must also verify the saved datum groups and axis triads. Use
    thin=True only for the R21 Thin Pad with the separate sketch sibling.
    Use short_graph=True for the second R21 sleeve layout.
    For linked=(CATMFBRP bytes, Shell), the caller selects slot 191 and verifies
    the scene and display geometry separately. The material-bearing linked
    profile is selected only when the verified Shell has 26 faces.
    """
    _require(isinstance(prt, bytes), 'expected CATPrtCont bytes')
    _require(isinstance(ancestors, list) and len(ancestors) == 3
             and all(type(i) is int and 0 < i < 1 << 32 for i in ancestors)
             and len(set(ancestors)) == 3, 'expected three distinct CATPrtCont ancestors')
    if short_graph:
        _require(r21 and sleeve and not any((mixed, socket, chamfer, compact, box, thin))
                 and linked is None and datums is None and sibling is None, 'invalid short sleeve profile')
    if thin:
        _require(r21 and not any((mixed, socket, chamfer, compact, box, root_style, sleeve))
                 and linked is None and datums is None and type(sibling) is int and sibling == 3,
                 'invalid thin CATIA profile')
    if linked is not None:
        _require(r21 and not any((mixed, socket, chamfer, compact, box, root_style, sleeve))
                 and sibling is None and datums is None and isinstance(linked, tuple) and len(linked) == 2
                 and isinstance(linked[0], bytes) and isinstance(linked[1], Shell), 'invalid linked CATIA profile')
    tool = mixed and isinstance(datums, tuple) and len(datums) == 10
    placed = mixed and isinstance(datums, tuple) and len(datums) in (1, 3, 10)
    if r21:
        header = _R21_HEADER[:-1] + b'\5' if chamfer or linked is not None else _R21_HEADER
        _require(not mixed and datums is None and prt.startswith(header))
        stream = _Reader(prt, len(_R21_HEADER))
        catalog_at = stream.word()
        stream.frame(12)
        wide_high = socket or chamfer or sleeve or (linked is not None and getattr(linked[1], 'faces', 17) == 26)
        _require(stream.peek() == 0xd1 if wide_high else 0x81 <= stream.peek() <= 0xd0)
        high = stream.integer('feature')
        table = stream.frame(4)
    elif placed:
        _require(prt.startswith(_PLACED_HEADER) or (tool and prt.startswith(
            _PLACED_HEADER.replace(b'V5R29SP3HF0', b'V5R31SP5HF0'))))
        stream = _Reader(prt, len(_PLACED_HEADER))
        catalog_at = stream.word()
        stream.frame(12)
        if tool:
            _require(stream.byte() == 0x80)
            high = stream.word()
        else:
            marker = b'\xe2\x2e' if len(datums) == 1 else b'\xe3\x1a'
            _require(prt[stream.skip(2):stream.at] == marker)
        table = stream.frame(4)
    else:
        pos = prt.find(b'\x7c\x05')
        _require(pos >= 0)
        stream = table = _Reader(prt, pos)
    rows = []
    entity_frames = []
    while prt.startswith(b'\x7c\x05', table.at, table.end):
        _require(len(rows) < 16_384, 'CATPrtCont entity limit exceeded')
        frame = table.frame(5)
        if mixed or r21:
            entity_frames.append(_Reader(prt, frame.at, frame.end))
        rows.append(_entity(frame))
    _require(table.byte() == 0xde and (not (placed or r21) or table.at == table.end))
    graph = stream.frame(8)
    visual = stream.frame(0x0b)
    _require(stream.byte() == 0xfe and (not (placed or r21) or stream.at == catalog_at))
    catalog = _catalog(stream.frame(2))
    _require(stream.at == stream.end, 'unexpected CATPrtCont trailing data')
    if r21:
        if thin:
            return _thin_visibility(prt, rows, entity_frames, graph, visual, catalog, ancestors, high)
        if linked is not None:
            return _linked_visibility(prt, rows, entity_frames, graph, visual, catalog, ancestors, high, linked)
        if sleeve:
            return _sleeve_visibility(prt, rows, entity_frames, graph, visual, catalog, ancestors, high, short_graph)
        if chamfer:
            return _chamfer_visibility(prt, rows, entity_frames, graph, visual, catalog, ancestors, high,
                                       compact, root_style)
        return _check_r21(prt, rows, entity_frames, graph, visual, catalog, ancestors, sibling, high, socket, box)
    if mixed:
        _require(sibling is None and isinstance(datums, tuple) and len(datums) in (1, 2, 3, 10)
                 and all(type(i) is int and 0 < i < 1 << 32 for i in datums)
                 and len(set((*ancestors, *datums))) == 3+len(datums), 'expected mixed CATPrtCont datums')
        if tool:
            return _check_tool(prt, rows, entity_frames, graph, visual, catalog, ancestors, datums, high)
        check = _check_placed if placed else _check_mixed
        check(prt, rows, entity_frames, graph, visual, catalog, ancestors, datums)
        return
    entities = _unique_entities(rows)
    _require(all(ident in entities for ident in ancestors), 'unknown CATPrtCont ancestor')
    chain = [entities[ident] for ident in ancestors]
    part, body, result = [_class_name(prt, info, catalog) for info in chain]
    split = sibling is not None
    if split:
        _require(body == 'MechanicalTool' and result == 'Split' and sibling not in ancestors
                 and sibling in entities and _class_name(prt, entities[sibling], catalog) == 'MechanicalTool',
                 'invalid CATPrtCont split feature or empty sibling')
    _require(part == 'MechanicalPart' and (split or (result in _SOLID_CLASSES
             and body in ('MechanicalTool', 'HybridBody'))), 'not a supported CATPrtCont solid path')
    annotations = set()
    if datums is not None:
        tool, axes = datums
        _require(not split and body == 'HybridBody' and result == 'Solid'
                 and tool in entities and axes in entities
                 and _class_name(prt, entities[tool], catalog) == 'GSMTool'
                 and _class_name(prt, entities[axes], catalog) == 'AxisSystem')
        annotations = {ordinal for ordinal, start, _ in entities.values() if start is None}
    _visibility(visual, catalog, len(rows), {info[0] for info in chain},
                extended_visual=split, annotations=annotations)
    _, body_id, result_id = ancestors
    root_ord, body_ord, _ = [info[0] for info in chain]
    for ordinal in range(len(rows)):
        record = graph.frame(9)
        _require(record.at < record.end)
        if ordinal == root_ord and split:
            fields = _graph_fields(record, catalog,
                                   {'MainTool': int, 'CurrentFeature': int, '_FtrList': tuple})
            _require(fields.get('MainTool') == body_id and fields.get('CurrentFeature') == result_id
                     and fields.get('_FtrList', ()).count(body_id) == 1
                     and fields['_FtrList'].count(sibling) == 1,
                     'Split does not select the CATPrtCont main body and current feature')
        elif ordinal == root_ord and datums is not None:
            fields = _graph_fields(record, catalog,
                                   {'MainTool': int, 'CurrentFeature': int, '_FtrList': tuple})
            _require(fields.get('MainTool') == body_id and fields.get('CurrentFeature') == tool
                     and all(fields.get('_FtrList', ()).count(i) == 1 for i in (tool, axes, body_id)))
        elif ordinal == root_ord and body == 'HybridBody':
            # §7.3.2: a HybridBody is a main body only when MainTool selects it.
            _require(_main_tool(record, catalog) == body_id,
                     'HybridBody is not the selected CATPrtCont main body')
        if ordinal == body_ord and split:
            fields = _graph_fields(record, catalog, {'_FtrList': tuple})
            _require(fields.get('_FtrList', ()).count(result_id) == 1
                     and sibling not in fields['_FtrList'],
                     'Split is not a CATPrtCont feature of the selected body')
        if ordinal == body_ord and datums is not None:
            fields = _graph_fields(record, catalog, {'_FtrList': tuple})
            _require(fields.get('_FtrList') == (result_id,), 'unexpected main body membership')
    _require(graph.at == graph.end, 'CATPrtCont graph count mismatch')
