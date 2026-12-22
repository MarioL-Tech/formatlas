//! Bounded VisualStates grammars for one all-visible display state.
use super::super::super::{fields, string, uint, word};
use super::Profile;

type Node = (usize, String, usize);
const DISPLAY: &str = "Display State-1";
const PART_DISPLAY: &str = "<Default>_Display State 1";
const TEXT: &str = "moCStringHandle_c";
const FEATURE: &str = "moExtFeature_c";
const LABEL: &str = "visStateDisplayStateAttribute_c";
const VISUAL: &str = "visStateVisualStateAttribute_c";
const EMPTY: &[u8] = b"\xff\xfe\xff\x00";
const END: &[u8] = b"\xff\xff\xff\xff";

// CArchive numbering interleaves class definitions and object instances.
enum Slot {
    Class(&'static str),
    Object(&'static str),
    Text(String),
    Feature {
        id: usize,
        name: usize,
        stamp: usize,
        kind: u8,
    },
    Label {
        scope: usize,
        group: bool,
    },
}

impl Slot {
    fn object_kind(&self) -> Option<&'static str> {
        Some(match self {
            Self::Class(_) => return None,
            Self::Object(kind) => kind,
            Self::Text(_) => TEXT,
            Self::Feature { .. } => FEATURE,
            Self::Label { .. } => LABEL,
        })
    }
}

struct Archive<'a> {
    data: &'a [u8],
    owners: &'a super::HashMap<usize, &'a str>,
    slots: Vec<Slot>,
}

impl Archive<'_> {
    fn prefix(&mut self, p: &[u8]) -> Option<()> {
        self.data = self.data.strip_prefix(p)?;
        Some(())
    }

    fn add(&mut self, value: Slot) -> Option<usize> {
        let i = self.slots.len();
        if i >= 128 {
            return None;
        }
        self.slots.push(value);
        Some(i)
    }

    fn object(&mut self, want: &'static str) -> Option<(usize, bool)> {
        let tag = word(&mut self.data)?;
        match tag {
            0xffff => {
                if word(&mut self.data)? != 1
                    || word(&mut self.data)? != want.len()
                    || self
                        .slots
                        .iter()
                        .any(|slot| matches!(slot, Slot::Class(k) if *k == want))
                {
                    return None;
                }
                self.prefix(want.as_bytes())?;
                self.add(Slot::Class(want))?;
            }
            0x8000..=0xfffe => match self.slots.get(tag & 0x7fff)? {
                Slot::Class(kind) if *kind == want => (),
                _ => return None,
            },
            _ => {
                return (tag != 0 && self.slots.get(tag)?.object_kind()? == want)
                    .then_some((tag, false));
            }
        }
        Some((self.add(Slot::Object(want))?, true))
    }

    fn fresh(&mut self, want: &'static str) -> Option<usize> {
        let (i, fresh) = self.object(want)?;
        fresh.then_some(i)
    }

    fn reference(&mut self, i: usize) -> Option<()> {
        (word(&mut self.data)? == i).then_some(())
    }

    fn text(&mut self) -> Option<usize> {
        let (i, fresh) = self.object(TEXT)?;
        if fresh {
            self.slots[i] = Slot::Text(string(&mut self.data)?);
        }
        Some(i)
    }

    fn document(&mut self, context: bool) -> Option<usize> {
        // A saved path can predate a rename. Match the context's model
        // and creation stamp, never resolve the path. Auxiliary extension
        // records may even retain the original untitled model label.
        self.text()?;
        let model = self.text()?;
        self.prefix(&[3, 0, 0])?;
        let stamp = uint(&mut self.data)?;
        let file = *self.owners.get(&stamp)?;
        let Slot::Text(model) = &self.slots[model] else {
            return None;
        };
        (!context || file.rsplit_once('.')?.0 == model).then_some(stamp)
    }

    fn feature(&mut self) -> Option<usize> {
        let (i, fresh) = self.object(FEATURE)?;
        if fresh {
            let stamp = self.document(true)?;
            for _ in 0..3 {
                self.prefix(EMPTY)?;
            }
            self.prefix(&[0])?;
            self.prefix(EMPTY)?;
            self.prefix(END)?;
            let kind = *self.data.split_off_first()?;
            if kind > 1 {
                return None;
            }
            let id = uint(&mut self.data)?;
            let name = self.text()?;
            self.prefix(&[0; 2])?;
            self.prefix(END)?;
            self.slots[i] = Slot::Feature {
                id,
                name,
                stamp,
                kind,
            };
        }
        Some(i)
    }

    fn matches(&self, feature: usize, node: &Node, root_feature: bool) -> bool {
        let Slot::Feature {
            id,
            name,
            stamp,
            kind,
        } = self.slots[feature]
        else {
            return false;
        };
        id == node.0
            && stamp == node.2
            && (root_feature || kind == 0)
            && matches!(&self.slots[name], Slot::Text(text) if *text == node.1)
    }

    fn context(&mut self) -> Option<([usize; 2], usize)> {
        self.fresh("moContextChainComponent_c")?;
        self.prefix(&[0; 2])?;
        self.fresh("moReferenceChain_c")?;
        self.prefix(&[1, 0])?;
        self.fresh("moExtFeatureList_c")?;
        let depth = uint(&mut self.data)?;
        if !(1..=2).contains(&depth) {
            return None;
        }
        let mut features = [0; 2];
        for f in &mut features[..depth] {
            *f = self.feature()?;
        }
        Some((features, depth))
    }

    fn extension(&mut self, stamp: usize, profile: Profile) -> Option<()> {
        fields(&mut self.data, &[0])?;
        self.prefix(EMPTY)?;
        self.prefix(END)?;
        fields(
            &mut self.data,
            &[if profile == Profile::Pair { 203 } else { 101 }],
        )?;
        self.fresh("moExtObject_c")?;
        (self.document(false)? == stamp).then_some(())?;
        for _ in 0..3 {
            self.prefix(EMPTY)?;
        }
        self.prefix(&[0; 10])?;
        fields(&mut self.data, &[1])?;
        self.prefix(END)?;
        self.prefix(EMPTY)?;
        self.prefix(END)?;
        fields(&mut self.data, &[0, 0, 0])
    }

    fn label(&mut self, depth: usize, group: bool) -> Option<()> {
        let (i, fresh) = self.object(LABEL)?;
        if fresh {
            let scope = uint(&mut self.data)?;
            let group = match string(&mut self.data)?.as_str() {
                DISPLAY => true,
                PART_DISPLAY => false,
                _ => return None,
            };
            fields(&mut self.data, &[1])?;
            self.slots[i] = Slot::Label { scope, group };
        }
        let scope = if depth == 1 { 1 } else { 3 };
        matches!(self.slots[i], Slot::Label { scope: s, group: g } if s == scope && g == group)
            .then_some(())
    }

    fn tail(&mut self, properties: usize, profile: Option<Profile>) -> Option<()> {
        // The nested layout has two triples with two bindings per feature.
        // The compact layouts have a single binding, a shared attribute
        // for the three planes and at most one preceding feature. These
        // are feature IDs, not component IDs.
        let nested = profile == Some(Profile::Nested);
        let extra = match profile {
            Some(Profile::Nested) => 3,
            Some(Profile::Pair) => 1,
            Some(Profile::Repeated) | None => 0,
        };
        fields(&mut self.data, &[extra + 3])?;
        let mut previous = usize::MAX;
        let mut plane_stamp = None;
        for (flag, count) in [(1u8, extra), (0, 3)] {
            let mut visual = 0;
            for j in 0..count {
                self.fresh("moCompFeature_c")?;
                self.fresh("moUnitComponent_c")?;
                self.prefix(&[0; 31])?;
                self.prefix(&[if nested { flag } else { 0 }])?;
                self.prefix(&[0; 11])?;
                self.prefix(&[255; 16])?;
                self.prefix(if profile.is_some() { &[0; 20] } else { &[0; 8] })?;
                let id = uint(&mut self.data)?;
                let stamp = uint(&mut self.data)?;
                if id == 0 || id >= previous || stamp == 0 {
                    return None;
                }
                if !nested
                    && flag == 0
                    && (id != 5 - j || stamp != *plane_stamp.get_or_insert(stamp))
                {
                    return None;
                }
                previous = id;
                fields(&mut self.data, &[if nested { 2 } else { 1 }, 1, 2])?;
                self.reference(properties)?;
                if j == 0 {
                    visual = self.fresh(VISUAL)?;
                    fields(&mut self.data, &[1, flag as usize, 6, 1, 0])?;
                } else {
                    self.reference(visual)?;
                }
                if nested {
                    fields(&mut self.data, &[2, 2])?;
                    self.reference(properties)?;
                    self.reference(visual)?;
                }
            }
        }
        fields(&mut self.data, &[0, 0])?;
        self.data.is_empty().then_some(())
    }
}

pub(super) fn check(
    bytes: &[u8],
    expected: &[Vec<Node>],
    groups: &[bool],
    owners: &super::HashMap<usize, &str>,
    profile: Profile,
) -> Option<()> {
    let (rows, assembly_count, top) = match profile {
        Profile::Pair => (2, 0, 2),
        Profile::Repeated => (3, 0, 3),
        Profile::Nested => (13, 3, 6),
    };
    let root_stamp = expected.first()?.first()?.2;
    if bytes.len() > 64 * 1024
        || root_stamp == 0
        || expected.len() != rows
        || groups.len() != rows
        || groups.iter().filter(|&&group| group).count() != assembly_count
        || expected.iter().filter(|chain| chain.len() == 1).count() != top
        || expected.iter().zip(groups).any(|(chain, &group)| {
            !(1..=2).contains(&chain.len())
                || chain[0].2 != root_stamp
                || (group && chain.len() != 1)
                || (chain.len() == 2
                    && !expected
                        .iter()
                        .zip(groups)
                        .any(|(parent, &g)| g && parent.as_slice() == &chain[..1]))
        })
    {
        return None;
    }
    let mut a = Archive {
        data: bytes,
        owners,
        slots: vec![Slot::Class("")],
    };
    fields(&mut a.data, &[14000, 0])?;
    a.fresh("visStateKeyData_c")?;
    fields(&mut a.data, &[5, 0, 1, 0, 1, 1, 1, 1])?;
    (string(&mut a.data)? == DISPLAY).then_some(())?;
    fields(&mut a.data, &[0, 0, 0, rows])?;
    let (mut properties, mut visual) = (0, 0);
    let mut seen = vec![false; rows];
    for row in 0..rows {
        let (features, depth) = a.context()?;
        let i = expected.iter().position(|chain| {
            chain.len() == depth
                && chain.iter().enumerate().all(|(j, node)| {
                    a.matches(features[j], node, profile == Profile::Nested && j == 0)
                })
        })?;
        if std::mem::replace(&mut seen[i], true) {
            return None;
        }
        a.extension(root_stamp, profile)?;
        fields(&mut a.data, &[1, 1, 3])?;
        if row == 0 {
            properties = a.fresh("visStateVisualPropertiesAttribute_c")?;
            fields(&mut a.data, &[1])?;
            a.prefix(&[0; 2])?;
            visual = a.fresh(VISUAL)?;
            fields(&mut a.data, &[1, 1, 6, 0, 1])?;
        } else {
            a.reference(properties)?;
            a.reference(visual)?;
        }
        a.label(depth, groups[i])?;
    }
    a.tail(properties, Some(profile))
}

// The unlinked 11000 archive has a shorter feature and extension
// grammar. Reconcile the two opaque fields with CMgr by occurrence ID;
// they are not visibility bits. Every occurrence must share the same
// shown attribute, not just a state label or a similar feature name.
pub(in crate::sldasm::graphics::inline) fn unlinked_state(
    bytes: &[u8],
    layout: &super::Layout,
    tree: &super::Tree,
    mut bindings: super::super::unlinked::Bindings,
) -> Option<()> {
    let owners = super::HashMap::from([(layout.created, layout.file.as_str())]);
    let mut a = Archive {
        data: bytes,
        owners: &owners,
        slots: vec![Slot::Class("")],
    };
    fields(&mut a.data, &[11000, 0])?;
    a.fresh("visStateKeyData_c")?;
    fields(&mut a.data, &[5, 0, 1, 0, 1, 1, 1, 1])?;
    (string(&mut a.data)? == DISPLAY).then_some(())?;
    fields(&mut a.data, &[0, 0, 0, tree.rows.len()])?;
    let (mut properties, mut visual, mut label) = (0, 0, 0);
    let mut handles = None;
    for i in 0..tree.rows.len() {
        a.fresh("moContextChainComponent_c")?;
        a.prefix(&[0, 0])?;
        a.fresh("moReferenceChain_c")?;
        a.prefix(&[1, 0])?;
        a.fresh("moExtFeatureList_c")?;
        fields(&mut a.data, &[1])?;
        a.fresh(FEATURE)?;
        let pair = (a.text()?, a.text()?);
        if *handles.get_or_insert(pair) != pair
            || !matches!(&a.slots[pair.0], Slot::Text(s) if s.is_empty())
            || !matches!(&a.slots[pair.1], Slot::Text(s) if *s == layout.flat.name)
        {
            return None;
        }
        a.prefix(&[3, 0, 0])?;
        fields(&mut a.data, &[layout.created])?;
        for _ in 0..3 {
            a.prefix(EMPTY)?;
        }
        a.prefix(END)?;
        let byte = *a.data.split_off_first()?;
        let id = uint(&mut a.data)?;
        let (expected, extension) = bindings.remove(&id)?;
        let index = layout.flat.parts.iter().position(|p| p.id as usize == id)?;
        a.fresh(TEXT)?;
        if byte != expected || string(&mut a.data)? != tree.rows.get(index)?.name {
            return None;
        }
        a.prefix(&[0; 2])?;
        a.prefix(END)?;
        fields(&mut a.data, &[0])?;
        a.prefix(EMPTY)?;
        a.prefix(END)?;
        fields(&mut a.data, &[203])?;
        a.fresh("moExtObject_c")?;
        a.reference(pair.0)?;
        a.reference(pair.1)?;
        a.prefix(&[3, 0, 0])?;
        fields(&mut a.data, &[layout.created])?;
        a.prefix(EMPTY)?;
        a.prefix(EMPTY)?;
        a.prefix(&[0])?;
        super::take(&mut a.data, 8)?; // opaque extension payload
        fields(&mut a.data, &[1])?;
        a.prefix(END)?;
        a.prefix(EMPTY)?;
        a.prefix(END)?;
        fields(&mut a.data, &extension)?;
        fields(&mut a.data, &[1, 1, 3])?;
        if i == 0 {
            properties = a.fresh("visStateVisualPropertiesAttribute_c")?;
            fields(&mut a.data, &[1])?;
            a.prefix(&[0; 2])?;
            visual = a.fresh(VISUAL)?;
            fields(&mut a.data, &[1, 1, 6, 0, 1])?;
            label = a.fresh(LABEL)?;
            fields(&mut a.data, &[1])?;
            (string(&mut a.data)? == PART_DISPLAY).then_some(())?;
            fields(&mut a.data, &[1])?;
        } else {
            a.reference(properties)?;
            a.reference(visual)?;
            a.reference(label)?;
        }
    }
    bindings.is_empty().then_some(())?;
    a.tail(properties, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(data: &mut Vec<u8>, kind: &str) {
        data.extend([255, 255, 1, 0, kind.len() as u8, 0]);
        data.extend(kind.as_bytes());
    }

    fn text(data: &mut Vec<u8>, value: &str) {
        let units: Vec<_> = value.encode_utf16().collect();
        data.extend([255, 254, 255, units.len() as u8]);
        data.extend(units.into_iter().flat_map(u16::to_le_bytes));
    }

    #[test]
    fn archive_distinguishes_class_tags_and_object_references() {
        let mut data = Vec::new();
        definition(&mut data, TEXT);
        text(&mut data, "instance");
        data.extend([1, 128]); // create another instance of class 1
        text(&mut data, "other");
        data.extend([2, 0, 1, 0, 2, 128, 4, 0]); // valid, class, object, forward
        let mut a = Archive {
            data: &data,
            owners: &super::super::HashMap::new(),
            slots: vec![Slot::Class("")],
        };
        assert_eq!(a.text(), Some(2));
        assert_eq!(a.text(), Some(3));
        assert_eq!(a.text(), Some(2));
        assert_eq!(a.text(), None);
        assert_eq!(a.text(), None);
        assert_eq!(a.text(), None);
        assert!(a.data.is_empty());
    }

    #[test]
    fn compact_tail_shares_one_plane_attribute_and_stamp() {
        let mut data = 3u32.to_le_bytes().to_vec();
        let mut stamps = Vec::new();
        for id in (3u32..=5).rev() {
            if id == 5 {
                definition(&mut data, "moCompFeature_c");
                definition(&mut data, "moUnitComponent_c");
            } else {
                data.extend([2, 128, 4, 128]);
            }
            data.extend([0; 43]);
            data.extend([255; 16]);
            data.extend([0; 20]);
            data.extend(id.to_le_bytes());
            stamps.push(data.len());
            data.extend([17u32, 1, 1, 2].into_iter().flat_map(u32::to_le_bytes));
            data.extend([1, 0]);
            if id == 5 {
                definition(&mut data, VISUAL);
                data.extend([1u32, 0, 6, 1, 0].into_iter().flat_map(u32::to_le_bytes));
            } else {
                data.extend([7, 0]);
            }
        }
        data.extend([0; 8]);
        let check = |data: &[u8], profile| {
            Archive {
                data,
                owners: &super::super::HashMap::new(),
                slots: vec![Slot::Class(""), Slot::Object("properties")],
            }
            .tail(1, Some(profile))
        };
        assert_eq!(check(&data, Profile::Repeated), Some(()));
        assert_eq!(check(&data, Profile::Pair), None);
        assert_eq!(check(&data, Profile::Nested), None);
        for index in stamps.into_iter().chain([data.len() - 10, data.len() - 1]) {
            let mut changed = data.clone();
            changed[index] ^= 1;
            assert_eq!(check(&changed, Profile::Repeated), None);
        }
    }

    #[test]
    fn display_references_keep_target_kind_and_context_depth() {
        let mut data = Vec::new();
        definition(&mut data, LABEL);
        data.extend(3u32.to_le_bytes());
        text(&mut data, PART_DISPLAY);
        data.extend(1u32.to_le_bytes());
        data.extend([2, 0, 2, 0, 2, 0]);
        let mut a = Archive {
            data: &data,
            owners: &super::super::HashMap::new(),
            slots: vec![Slot::Class("")],
        };
        assert_eq!(a.label(2, false), Some(()));
        assert_eq!(a.label(2, false), Some(()));
        assert_eq!(a.label(1, false), None);
        assert_eq!(a.label(2, true), None);
        assert!(a.data.is_empty());
    }
}
