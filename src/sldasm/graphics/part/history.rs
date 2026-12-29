//! Version-10000 sketch solids. An equal number of visual records can
//! describe a different history (including an extrusion instead of a sketch).
use std::collections::BTreeMap;

use super::{Document, Feature, Node, ParsingOptions, fields, string, uint, word};
use crate::sldasm::container::Stamps;

// Header2 lists the system entries 0..18 and 21..24 before the first sketch.
const SYSTEM: usize = 23;

pub(in crate::sldasm) fn check(
    visual: &[Feature],
    header: &[u8],
    active: &[u8],
    keywords: &[u8],
    resolved: &[u8],
    stamps: &Stamps,
) -> Option<()> {
    // The catalog names the feature kinds, but is not in creation order.
    let doc = Document::parse_with_options(
        std::str::from_utf8(keywords.strip_prefix(b"\x86")?).ok()?,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 256,
            ..Default::default()
        },
    )
    .ok()?;
    let root = doc.root_element();
    let mut children = root.children().filter(Node::is_element);
    let config = children.next()?;
    if !root.has_tag_name("Keywords")
        || root.attribute("id")?.parse::<usize>().ok()? != stamps.created
        || !config.has_tag_name("Configuration")
        || config.attribute("id")? != "0"
        || config.attribute("Name")? != "Default"
        || config.attribute("Type")? != "ConfigurationManager"
        || config.first_element_child().is_some()
    {
        return None;
    }
    let mut catalog = BTreeMap::new();
    for child in children {
        let id = child.attribute("id")?.parse::<usize>().ok()?;
        if catalog.insert(id, child).is_some()
            || child
                .children()
                .filter(Node::is_element)
                .any(|n| !n.has_tag_name("Dimension") || n.first_element_child().is_some())
        {
            return None;
        }
    }
    // Exploded Views has no corresponding creation record in these parts.
    let views = catalog.remove(&19)?;
    if !views.has_tag_name("Feature") || views.attribute("Type")? != "Exploded Views" {
        return None;
    }

    let logs = creation_log(
        header,
        active,
        stamps.modified,
        visual.len().checked_sub(4)?,
    )?;
    let mut refs = visual.iter().rev();
    for (i, (feature, name)) in logs.iter().enumerate().skip(1) {
        let node = catalog.remove(&feature.id)?;
        let sketch = i >= SYSTEM && (i - SYSTEM).is_multiple_of(2);
        let role = match feature.id {
            5 => "Sketch",
            1..=24 => "Feature",
            _ if sketch => "Sketch",
            _ => "Extrusion",
        };
        if !node.has_tag_name(role)
            || node.attribute("Name")? != name
            || ((2..=4).contains(&feature.id) && node.attribute("Type")? != "Plane")
            || (feature.id == 5 && node.attribute("Type")? != "Origin")
            || (i == SYSTEM + 1 && node.attribute("Type")? != "Boss-Extrude")
            || (i >= SYSTEM && i != SYSTEM + 1 && node.attribute("Type").is_some())
            || ((sketch || (2..=5).contains(&feature.id)) && refs.next()? != feature)
        {
            return None;
        }
    }
    if !catalog.is_empty() || refs.next().is_some() {
        return None;
    }
    // The active configuration must repeat the complete sequence of
    // sketch/extrusion pairs, including the operations absent from VisualStates.
    resolved_history(resolved, &logs[SYSTEM..])
}

fn creation_log(
    header: &[u8],
    active: &[u8],
    modified: usize,
    sketches: usize,
) -> Option<Vec<(Feature, String)>> {
    // Config-0 embeds this header under moPart_c. Only its serialized
    // object handles differ: two additional objects precede the header.
    let active = active
        .strip_prefix(b"\xff\xff\x01\0\x08\0moPart_c")?
        .get(4..)?;
    let mut expected = header.to_vec();
    let mut handle = |rest: &mut &[u8], slot: usize| {
        let at = header.len() - rest.len();
        if word(rest)? != 0x8000 + slot {
            return None;
        }
        expected[at] += 2;
        Some(())
    };
    let mut data = header
        .strip_prefix(b"\xff\xff\x01\0\x0a\0moHeader_c\xff\xff\0\0\x0f\0su_CStringArray\x01\0")?;
    string(&mut data)?;
    handle(&mut data, 3)?;
    data = data.strip_prefix(b"\x01\0\xff\xfe\xff\0\xff\xff\x01\0\x08\0suObList")?;
    let count = word(&mut data)?;
    if !matches!(sketches, 3 | 4) || count != SYSTEM + 2 * sketches {
        return None;
    }
    let mut log = Vec::with_capacity(count);
    let mut system_ids = (0..=18).chain(21..=24);
    let mut previous = 0;
    for i in 0..count {
        if i == 0 {
            data = data.strip_prefix(b"\xff\xff\x01\0\x08\0moLogs_c")?;
        } else {
            handle(&mut data, 8)?;
        }
        let events = word(&mut data)?;
        if !matches!(events, 1 | 2) {
            return None;
        }
        if i == 0 {
            data = data.strip_prefix(b"\xff\xff\x01\0\x09\0moStamp_c")?;
        } else {
            handle(&mut data, 10)?;
        }
        data = data.strip_prefix(&[0; 6])?;
        let created = uint(&mut data)?;
        if created == 0 || string(&mut data)? != "Created" {
            return None;
        }
        if events == 2 {
            handle(&mut data, 10)?;
            data = data.strip_prefix(b"\x01\0\0\0\0\0")?;
            if uint(&mut data)? == 0 || string(&mut data)? != "Modified" {
                return None;
            }
        }
        let id = uint(&mut data)?;
        if let Some(system_id) = system_ids.next() {
            if id != system_id {
                return None;
            }
        } else if id <= previous || (events == 2) != (i - SYSTEM).is_multiple_of(2) {
            return None;
        }
        previous = id;
        log.push((Feature { id, created }, string(&mut data)?));
    }
    if data.len() != 262 {
        return None;
    }
    // The trailer repeats the model update and the last operation's
    // creation stamp. The two remaining object references also shift.
    fields(&mut &data[10..], &[modified])?;
    fields(&mut &data[158..], &[4, log.last()?.0.created])?;
    handle(&mut &data[60..], if sketches == 3 { 78 } else { 83 })?;
    handle(&mut &data[166..], 6)?;
    if !active.starts_with(&expected) {
        return None;
    }
    Some(log)
}

fn resolved_history(resolved: &[u8], log: &[(Feature, String)]) -> Option<()> {
    let (component, item) = match log.len() {
        6 => (0x807b, 0x80c6),
        8 => (0x8080, 0x80cc),
        _ => return None,
    };
    // Both layouts begin with the same two folders, then a 186-byte
    // history folder header before the counted operation list.
    let folder = resolved
        .get(394..)?
        .strip_prefix(b"\xff\xff\x01\0\x11\0moHistoryFolder_c")?;
    let mut data = folder.get(163..)?;
    if word(&mut data)? != log.len() {
        return None;
    }
    for (i, (feature, _)) in log.iter().enumerate() {
        if i == 0 {
            data = data.strip_prefix(b"\xff\xff\x01\0\x17\0moHistoryFeatItemData_c")?;
        } else if word(&mut data)? != item {
            return None;
        }
        data =
            data.strip_prefix(b"\0\0\x01\0\0\0\0\0\0\x40\xff\xff\xff\xff\0\0\0\0\xff\xfe\xff\0")?;
        if i == 0 {
            data = data.strip_prefix(b"\xff\xff\x01\0\x0f\0moCompFeature_c")?;
        } else if word(&mut data)? != item + 2 {
            return None;
        }
        if word(&mut data)? != component {
            return None;
        }
        fields(&mut data, &[2])?;
        data = data.strip_prefix(&[0; 39])?;
        fields(&mut data, &[feature.id, feature.created])?;
    }
    data.starts_with(b"\xff\xff\x01\0\x16\0moSelectionSetFolder_c")
        .then_some(())
}
