"""Fail-closed CATPrtCont visibility for one three-ancestor solid path.

Format reference: cadmpeg, docs/formats/catia.md §§3.6, 7.2–7.4 (CC BY 4.0),
with container/body_metadata.rs for the positional visualization grammar.
"""

import math
from struct import unpack_from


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


def _catalog(reader):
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
    _require(names.count('VPGlobal') == 1, 'missing or ambiguous VPGlobal schema')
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


def _dimension_style(reader, catalog):
    """Consume only the observed non-entity NUM.DIMM line style."""
    at = reader.skip(3)
    _require(reader.data[at:reader.at] == b'\x8d\x84\x8f')
    line = reader.selector()
    _require(line < len(catalog) and catalog[line] == 'VPLine')
    at = reader.skip(12)
    _require(reader.data[at:at+4] == b'\x83\x82\x87\xe6'
             and math.isfinite(unpack_from('<d', reader.data, at+4)[0]))


def _visibility(reader, catalog, count, ancestors, *, extended_visual=False, annotations=()):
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
            if ordinal in ancestors and key == vp_global:
                _require(not seen and flags is not None,
                         'unknown or ambiguous VPGlobal visibility')
                seen = True
                # NoShow overrides the visible BagRep path only when bit 0 is set.
                _require((flags & 0x09) != 0x09, 'hidden CATPrtCont ancestor')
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


def _graph_fields(record, catalog, expected):
    """Read requested scalar/list fields from the bounded paired 7C09 payload."""
    data = record.data
    pos = record.at
    payload = None
    while (pos := data.find(b'\x7c\x0a', pos, record.end)) != -1:
        if pos + 7 <= record.end and pos + unpack_from('<I', data, pos+2)[0] == record.end:
            _require(pos > record.at and payload is None,
                     'missing or ambiguous CATPrtCont part root payload')
            payload = _Reader(data, pos+6, record.end)
        pos += 2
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
        if payload.peek() == 0xfd:
            payload.byte()
            payload.integer('feature')
            field(payload)
            value = None
        else:
            value = payload.integer('feature')
            if payload.peek() == 0x81:
                payload.byte()
                _require(value <= (payload.end - payload.at) // 2)
                refs = []
                for _ in range(value):
                    ref = payload.integer('feature')
                    payload.integer('feature')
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


def check_visibility(prt: bytes, ancestors: list[int], *, sibling=None, datums=None) -> None:
    """Return None for a visible PartBody, or raise ValueError.

    Pass the selected CATPrtCont stream and root-to-leaf BagRep identities.
    The caller must already have verified all BagRep vis bytes are 1 and
    that the allocation slot appears in CATSeeBodyCont.
    """
    _require(isinstance(prt, bytes), 'expected CATPrtCont bytes')
    _require(isinstance(ancestors, list) and len(ancestors) == 3
             and all(type(i) is int and 0 < i < 1 << 32 for i in ancestors)
             and len(set(ancestors)) == 3, 'expected three distinct CATPrtCont ancestors')
    pos = prt.find(b'\x7c\x05')
    _require(pos >= 0)
    stream = _Reader(prt, pos)
    rows = []
    while prt.startswith(b'\x7c\x05', stream.at):
        _require(len(rows) < 16_384, 'CATPrtCont entity limit exceeded')
        rows.append(_entity(stream.frame(5)))
    _require(stream.byte() == 0xde)
    graph = stream.frame(8)
    visual = stream.frame(0x0b)
    _require(stream.byte() == 0xfe)
    catalog = _catalog(stream.frame(2))
    _require(stream.at == stream.end, 'unexpected CATPrtCont trailing data')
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
