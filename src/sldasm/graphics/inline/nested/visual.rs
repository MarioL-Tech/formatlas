//! Bounded v14000 VisualStates grammar for one all-visible nested display state.
use super::super::super::{fields, string, uint, word};

type Node = (usize, String, usize);
const ROWS: usize = 13;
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

    fn matches(&self, feature: usize, node: &Node, depth: usize) -> bool {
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
            && (depth == 0 || kind == 0)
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

    fn extension(&mut self, stamp: usize) -> Option<()> {
        fields(&mut self.data, &[0])?;
        self.prefix(EMPTY)?;
        self.prefix(END)?;
        fields(&mut self.data, &[101])?;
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

    fn tail(&mut self, properties: usize) -> Option<()> {
        // The v14000 tail has six feature records: two triples with distinct
        // unit flags and one shared visual attribute per triple. As in
        // part::single_state, these feature IDs are not component swIDs.
        // Their stamps likewise do not join the instance creation stamps.
        fields(&mut self.data, &[6])?;
        let mut previous = usize::MAX;
        for flag in [1u8, 0] {
            let mut visual = 0;
            for j in 0..3 {
                self.fresh("moCompFeature_c")?;
                self.fresh("moUnitComponent_c")?;
                self.prefix(&[0; 31])?;
                self.prefix(&[flag])?;
                self.prefix(&[0; 11])?;
                self.prefix(&[255; 16])?;
                self.prefix(&[0; 20])?;
                let id = uint(&mut self.data)?;
                let stamp = uint(&mut self.data)?;
                if id == 0 || id >= previous || stamp == 0 {
                    return None;
                }
                previous = id;
                fields(&mut self.data, &[2, 1, 2])?;
                self.reference(properties)?;
                if j == 0 {
                    visual = self.fresh(VISUAL)?;
                    fields(&mut self.data, &[1, flag as usize, 6, 1, 0])?;
                } else {
                    self.reference(visual)?;
                }
                fields(&mut self.data, &[2, 2])?;
                self.reference(properties)?;
                self.reference(visual)?;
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
) -> Option<()> {
    let root_stamp = expected.first()?.first()?.2;
    if bytes.len() > 64 * 1024
        || root_stamp == 0
        || expected.len() != ROWS
        || groups.len() != ROWS
        || groups.iter().filter(|&&group| group).count() != 3
        || expected.iter().filter(|chain| chain.len() == 1).count() != 6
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
    fields(&mut a.data, &[0, 0, 0, ROWS])?;
    let (mut properties, mut visual) = (0, 0);
    let mut seen = [false; ROWS];
    for row in 0..ROWS {
        let (features, depth) = a.context()?;
        let i = expected.iter().position(|chain| {
            chain.len() == depth
                && chain
                    .iter()
                    .enumerate()
                    .all(|(j, node)| a.matches(features[j], node, j))
        })?;
        if std::mem::replace(&mut seen[i], true) {
            return None;
        }
        a.extension(root_stamp)?;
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
    a.tail(properties)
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
