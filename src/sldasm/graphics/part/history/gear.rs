//! The compound gear has three successive body atoms. Relate each one
//! to its extrusion and to the active configuration, not the order of
//! the history folder or the last edit time.
use super::{Entry, Stamps, fields, string, uint, word};

pub(in crate::sldasm) struct Gear<'a> {
    pub path: &'a str,
    pub manager: Vec<u8>,
    pub header: Vec<u8>,
}

const FLAGS: usize = 0x8040_0080;

impl Gear<'_> {
    pub(super) fn verify(&self, header: &[u8], stamps: &Stamps, ops: &[Entry]) -> Option<()> {
        let [first, base, second, boss, third, cut] = ops else {
            return None;
        };
        let edits = [base, first, second, third, cut, boss];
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
        if !h.is_empty() || saved < boss.updated {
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
