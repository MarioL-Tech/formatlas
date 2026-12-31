//! The gear and servo block have three successive body atoms. Relate each one
//! to its extrusion and to the active configuration, not the order of
//! the history folder or the last edit time.
use super::{Entry, Stamps, fields, string, uint, word};

pub(in crate::sldasm) struct Compound<'a> {
    pub block_update: Option<usize>,
    pub path: &'a str,
    pub manager: Vec<u8>,
    pub header: Vec<u8>,
}

const FLAGS: usize = 0x8040_0080;

// Unlike the gear, the block's document timestamp is later than the
// last feature edit. Bind it to the Default map and the final cut atom.
pub(in crate::sldasm) fn block_update(data: &[u8], stamps: &Stamps) -> Option<usize> {
    let mut data = data.strip_prefix(b"\xff\xff\x01\0\x0e\0moBCModeInfo_c\xff\xfe\xff\0")?;
    fields(&mut data, &[stamps.created])?;
    data = data.strip_prefix(b"\xff\xfe\xff\0\0\0\0\0\0\0\x01\0\0\0")?;
    let default = |data: &mut &[u8]| (string(data)? == "Default").then_some(());
    for _ in 0..2 {
        default(&mut data)?;
        string(&mut data)?; // Material labels, not mass or visibility.
        fields(&mut data, &[1])?;
    }
    default(&mut data)?;
    fields(&mut data, &[0])?;
    default(&mut data)?;
    data = data.strip_prefix(b"\xff\xff\0\0\x0f\0su_CStringArray\0\0")?;
    let updated = uint(&mut data)?;
    fields(&mut data, &[1])?;
    default(&mut data)?;
    data = data.strip_prefix(b"\xff\xfe\xff\0")?;
    fields(&mut data, &[0, 4, 1, 1])?;
    default(&mut data)?;
    fields(&mut data, &[1, 1, 103])?;
    if string(&mut data)? != "Cut-Extrude1" {
        return None;
    }
    fields(&mut data, &[1])?;
    default(&mut data)?;
    fields(&mut data, &[1, 1, 103, 1, stamps.modified, 1])?;
    for values in [&[FLAGS, 1][..], &[0, 0xbff0_0000, 1], &[0, 1], &[0]] {
        default(&mut data)?;
        fields(&mut data, values)?;
    }
    data.is_empty().then_some(updated)
}

impl Compound<'_> {
    pub(super) fn last_edit(&self) -> usize {
        // The block's cut sketch was edited after the cut. In the gear
        // it was the second boss that changed last.
        if self.block_update.is_some() { 4 } else { 3 }
    }

    pub(super) fn verify(&self, header: &[u8], stamps: &Stamps, ops: &[Entry]) -> Option<()> {
        let [first, base, second, boss, third, cut] = ops else {
            return None;
        };
        let edits = if self.block_update.is_some() {
            [first, base, second, boss, cut, third]
        } else {
            [base, first, second, third, cut, boss]
        };
        if base.name != "Boss-Extrude1"
            || boss.name != "Boss-Extrude2"
            || cut.name != "Cut-Extrude1"
            || edits.windows(2).any(|p| p[0].updated >= p[1].updated)
        {
            return None;
        }
        let mut h = self.header.strip_prefix(
            b"\xff\xff\x01\0\x13\0dmConfigMgrHeader_c\x01\0\xff\xff\x01\0\x10\0dmConfigHeader_c",
        )?;
        fields(&mut h, &[1])?;
        if string(&mut h)? != "Default" {
            return None;
        }
        fields(&mut h, &[0, stamps.modified])?;
        if string(&mut h)? != "Default" {
            return None;
        }
        fields(&mut h, &[u32::MAX as usize, 0])?;
        if !string(&mut h)?.is_empty() || !string(&mut h)?.is_empty() {
            return None;
        }
        fields(&mut h, &[FLAGS])?;
        let saved = uint(&mut h)?;
        let last = edits.last()?.updated;
        if !h.is_empty()
            || saved < self.block_update.unwrap_or(last)
            || self.block_update.is_some_and(|update| update <= last)
        {
            return None;
        }
        let mut tail = header
            .get(header.len().checked_sub(186)?..)?
            .strip_prefix(&[2, 0, 0])?;
        fields(&mut tail, &[stamps.created])?;
        fields(&mut &tail[9..], &[saved])?;

        // One Default configuration. Its flags and update repeat the
        // directory header and XML, before the counted body history.
        let cm = &self.manager;
        cm.strip_prefix(b"\xff\xff\x01\0\x14\0moConfigurationMgr_c")?;
        let mut name = cm.get(161..)?.strip_prefix(
            b"\xff\xff\x01\0\x15\0moPartConfiguration_c\xff\xff\x01\0\x0c\0moNodeName_c",
        )?;
        if string(&mut name)? != "Default" {
            return None;
        }
        let mut state = cm.get(918..)?;
        fields(&mut state, &[FLAGS])?;
        if !string(&mut state)?.is_empty() {
            return None;
        }
        uint(&mut state)?; // Not the model's last modification stamp.
        fields(&mut state, &[stamps.modified])?;
        atoms(
            cm.get(1310..)?,
            [base, boss, cut].map(|entry| entry.feature.id),
        )
    }
}

fn atoms(mut data: &[u8], operations: [usize; 3]) -> Option<()> {
    fields(
        &mut data,
        &[3, 101, 0, 102, 0, 103, 0, 0, 2, 103, 102, 102, 101],
    )?;
    fields(&mut data, &[0; 8])?;
    fields(&mut data, &[3])?;
    let ids = [101, 102, 103];
    for (i, operation) in operations.into_iter().enumerate() {
        fields(&mut data, &[ids[i]])?;
        if i == 0 {
            data = data.strip_prefix(b"\xff\xff\x01\0\x14\0moLinkedAtomIdNode_c")?;
        } else if word(&mut data)? != 0x8009 {
            return None;
        }
        if uint(&mut data)? != ids[i]
            || word(&mut data)? != 1
            || uint(&mut data)? != operation
            || word(&mut data)? != 0
        {
            return None;
        }
        // Immediate and transitive predecessors and successors.
        for links in [
            &ids[i.saturating_sub(1)..i],
            &ids[i + 1..(i + 2).min(3)],
            &ids[..i],
            &ids[i + 1..],
        ] {
            fields(&mut data, &[links.len()])?;
            for &id in links {
                if uint(&mut data)? != id || word(&mut data)? != 0 {
                    return None;
                }
            }
        }
    }
    fields(&mut data, &[0, 0, 0, 2, 102, 101, 103, 102])
}
