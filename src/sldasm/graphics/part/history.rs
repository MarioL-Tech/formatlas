//! Version-10000 sketch solids. An equal number of visual records can
//! describe a different history (including an extrusion instead of a sketch).
use std::collections::BTreeMap;

use super::{Document, Feature, Node, ParsingOptions, fields, string, uint, word};
use crate::sldasm::container::Stamps;

mod gear;
pub(in crate::sldasm) use gear::Gear;

struct Entry {
    feature: Feature,
    name: String,
    updated: usize,
}

// Header2 lists the system entries 0..18 and 21..24 before the first sketch.
const SYSTEM: usize = 23;

pub(in crate::sldasm) fn check(
    visual: &[Feature],
    header: &[u8],
    active: &[u8],
    keywords: &[u8],
    resolved: &[u8],
    stamps: &Stamps,
    gear: Option<Gear<'_>>,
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

    // Both bosses are also present in the gear's visual state.
    let sketches = visual
        .len()
        .checked_sub(if gear.is_some() { 6 } else { 4 })?;
    let mut logs = creation_log(header, active, stamps.modified, sketches, gear.as_ref())?;
    let mut refs = visual.iter().rev();
    for (i, Entry { feature, name, .. }) in logs.iter().enumerate().skip(1) {
        let node = catalog.remove(&feature.id)?;
        let sketch = i >= SYSTEM && (i - SYSTEM).is_multiple_of(2);
        let role = match feature.id {
            5 => "Sketch",
            1..=24 => "Feature",
            _ if sketch => "Sketch",
            _ => "Extrusion",
        };
        let boss = gear.is_some() && (i == SYSTEM + 1 || i == SYSTEM + 3);
        if gear.is_some() && i >= SYSTEM {
            // Only the second boss and cut name a child in this catalog.
            let child = (!sketch && i > SYSTEM + 1).then(|| logs[i - 1].feature.id.to_string());
            if node.has_attribute("Profile")
                || node.attribute("DissectableChildren") != child.as_deref()
            {
                return None;
            }
        }
        if !node.has_tag_name(role)
            || node.attribute("Name")? != name
            || ((2..=4).contains(&feature.id) && node.attribute("Type")? != "Plane")
            || (feature.id == 5 && node.attribute("Type")? != "Origin")
            || (i == SYSTEM + 1 && node.attribute("Type")? != "Boss-Extrude")
            || (i >= SYSTEM && i != SYSTEM + 1 && node.attribute("Type").is_some())
            || ((sketch || boss || (2..=5).contains(&feature.id)) && refs.next()? != feature)
        {
            return None;
        }
    }
    if !catalog.is_empty() || refs.next().is_some() {
        return None;
    }
    let operations = &mut logs[SYSTEM..];
    if let Some(gear) = gear {
        gear.verify(header, stamps, operations)?;
        // The list uses last-edit order but identifies each operation by
        // its original creation stamp. The second boss was edited last.
        operations.sort_by_key(|row| row.updated);
        resolved_history(resolved, operations, 0x807d, 0x80c8)
    } else {
        let (component, item) = if sketches == 3 {
            (0x807b, 0x80c6)
        } else {
            (0x8080, 0x80cc)
        };
        resolved_history(resolved, operations, component, item)
    }
}

fn creation_log(
    header: &[u8],
    active: &[u8],
    modified: usize,
    sketches: usize,
    gear: Option<&Gear<'_>>,
) -> Option<Vec<Entry>> {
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
        let edited_boss = gear.is_some() && i == SYSTEM + 3;
        if (edited_boss && events != 3) || (!edited_boss && !matches!(events, 1 | 2)) {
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
        let mut updated = created;
        for _ in 1..events {
            handle(&mut data, 10)?;
            data = data.strip_prefix(b"\x01\0\0\0\0\0")?;
            let time = uint(&mut data)?;
            if time == 0
                || string(&mut data)? != "Modified"
                || (gear.is_some() && i >= SYSTEM && time <= updated)
            {
                return None;
            }
            updated = time;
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
        log.push(Entry {
            feature: Feature { id, created },
            name: string(&mut data)?,
            updated,
        });
    }
    fields(&mut data.get(10..)?, &[modified])?;
    let last = if let Some(gear) = gear {
        let mut ext = data.get(14..)?.strip_prefix(
            b"\xff\xff\x01\0\x0d\0moExtObject_c\xff\xff\x01\0\x11\0moCStringHandle_c",
        )?;
        if string(&mut ext)? != gear.path {
            return None;
        }
        handle(&mut ext, 80)?;
        let title = string(&mut ext)?;
        if ext.len() != 186 || title != gear.path.rsplit(['/', '\\']).next()?.rsplit_once('.')?.0 {
            return None;
        }
        log[SYSTEM + 3].updated
    } else {
        if data.len() != 262 {
            return None;
        }
        handle(&mut &data[60..], if sketches == 3 { 78 } else { 83 })?;
        log.last()?.feature.created
    };
    let tail = &data[data.len() - 104..];
    fields(&mut &tail[..], &[4, last])?;
    handle(&mut &tail[8..], 6)?;
    if !active.starts_with(&expected) {
        return None;
    }
    Some(log)
}

fn resolved_history(resolved: &[u8], log: &[Entry], component: usize, item: usize) -> Option<()> {
    // These layouts begin with the same two folders, then a 186-byte
    // history folder header before the counted operation list.
    let folder = resolved
        .get(394..)?
        .strip_prefix(b"\xff\xff\x01\0\x11\0moHistoryFolder_c")?;
    let mut data = folder.get(163..)?;
    if word(&mut data)? != log.len() {
        return None;
    }
    for (i, Entry { feature, .. }) in log.iter().enumerate() {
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
