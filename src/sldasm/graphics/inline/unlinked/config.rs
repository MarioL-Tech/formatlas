//! CMgr for the five-occurrence, unlinked, flat 11000 archive.
use super::{CONFIG, HashMap, Layout, NONE, Tree, fields, string, take, uint, word};

const STATE: &str = "<Default>_Display State 1";
const COUNT: usize = 5;

fn exact(data: &mut &[u8], expected: &[u8]) -> Option<()> {
    *data = data.strip_prefix(expected)?;
    Some(())
}

fn words(data: &mut &[u8], expected: &[usize]) -> Option<()> {
    for &value in expected {
        if word(data)? != value {
            return None;
        }
    }
    Some(())
}

fn zeros(data: &mut &[u8], n: usize) -> Option<()> {
    take(data, n)?.iter().all(|&x| x == 0).then_some(())
}

fn text(data: &mut &[u8], expected: &str) -> Option<()> {
    (string(data)? == expected).then_some(())
}

fn class(data: &mut &[u8], name: &[u8]) -> Option<()> {
    words(data, &[0xffff, 1, name.len()])?;
    exact(data, name)
}

fn doubles(data: &mut &[u8], n: usize) -> Option<()> {
    for _ in 0..n {
        if !f64::from_le_bytes(take(data, 8)?.try_into().ok()?).is_finite() {
            return None;
        }
    }
    Some(())
}

// The manager and the current configuration carry the same framed property
// block. The archive's repeated root stamp is distinct from creation/modified.
fn manager_properties(data: &mut &[u8]) -> Option<usize> {
    zeros(data, 14)?;
    let root = uint(data)?;
    if matches!(root, 0 | NONE) {
        return None;
    }
    zeros(data, 13)?;
    fields(data, &[11000, 0, 0])?;
    uint(data)?; // opaque property word
    words(data, &[0])?;
    text(data, "")?;
    exact(data, &[0, 255, 255, 0, 0, 3])?;
    fields(data, &[NONE, NONE])?;
    words(data, &[0])?;
    word(data)?; // opaque property short
    zeros(data, 14)?;
    exact(data, &[2])?;
    zeros(data, 9)?;
    fields(data, &[NONE])?;
    take(data, 12)?; // three opaque property words
    words(data, &[4, 1, 0])?;
    Some(root)
}

fn status(data: &mut &[u8]) -> Option<()> {
    fields(data, &[2, 1, 1, 0, 2, 0, 0, 6, 1, 0])
}

#[test]
fn shown_status_requires_the_entire_configuration_tuple() {
    let mut bytes: Vec<_> = [2u32, 1, 1, 0, 2, 0, 0, 6, 1, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(status(&mut bytes.as_slice()), Some(()));
    for i in 0..bytes.len() {
        bytes[i] ^= 1;
        assert_eq!(status(&mut bytes.as_slice()), None);
        bytes[i] ^= 1;
    }
}

fn common_config(data: &mut &[u8], object: bool) -> Option<()> {
    fields(
        data,
        &[2, if object { 2 } else { 1 }, 1, 0, 2, 0, 0, 6, 1, 0],
    )?;
    text(data, "")?;
    fields(data, &[NONE, 0, 0, 0, NONE])
}

fn header(data: &mut &[u8], modified: usize) -> Option<usize> {
    class(data, b"moConfigurationMgr_c")?;
    words(data, &[0])?;
    doubles(data, 1)?;
    fields(data, &[NONE, 0])?;
    text(data, "")?;
    let start = *data;
    let root = manager_properties(data)?;
    let properties = &start[..start.len() - data.len()];

    class(data, b"moConfiguration_c")?;
    class(data, b"moNodeName_c")?;
    text(data, CONFIG)?;
    doubles(data, 1)?;
    fields(data, &[0, 0])?;
    text(data, "")?;
    exact(data, properties)?;
    text(data, "")?;
    fields(data, &[5, 0x80040180])?;
    text(data, "")?;
    fields(data, &[0x25, modified])?;
    zeros(data, 100)?;
    fields(data, &[1])?;
    zeros(data, 40)?;
    text(data, "")?;
    text(data, "")?;

    fields(data, &[0])?;
    doubles(data, 12)?;
    words(data, &[1, 0, 0])?;
    uint(data)?; // opaque property word following the double array
    fields(data, &[0, 0, 0, 11000, 1])?;
    zeros(data, 6)?;
    fields(data, &[1, 0, 0, 1])?;
    for _ in 0..2 {
        if !f32::from_le_bytes(take(data, 4)?.try_into().ok()?).is_finite() {
            return None;
        }
    }
    zeros(data, 8)?;
    fields(data, &[1, 0, 0, 0, 0, 0, 0, 0, 1, 0, NONE, 1])?;
    zeros(data, 72)?;

    class(data, b"moConfig_c")?;
    common_config(data, false)?;
    words(data, &[0x8007])?;
    common_config(data, false)?;
    fields(data, &[0, COUNT + 1])?; // the head plus five placement records
    class(data, b"moConfigObject_c")?;
    words(data, &[0x8007])?;
    common_config(data, true)?;
    words(data, &[0])?;
    text(data, "")?;
    Some(root)
}

fn object_prefix(data: &mut &[u8], root: usize, first: bool) -> Option<()> {
    fields(
        data,
        &[
            if first { NONE } else { 0 },
            0,
            root,
            0,
            0x0111_0000,
            if first { 0 } else { 16 },
            0,
            0,
            0,
        ],
    )?;
    words(data, &[0])?;
    text(data, "")?;
    words(data, &[0])
}

fn context(data: &mut &[u8], first: bool, root_name: &str, created: usize) -> Option<()> {
    if first {
        class(data, b"moContextChainComponent_c")?;
        words(data, &[0])?;
        class(data, b"moReferenceChain_c")?;
        words(data, &[0])?;
        class(data, b"moExtFeatureList_c")?;
        fields(data, &[1])?;
        class(data, b"moExtFeature_c")?;
        class(data, b"moCStringHandle_c")?;
        text(data, "")?;
        words(data, &[0x8017])?;
        text(data, root_name)?;
    } else {
        // Class refs and two object aliases for the strings defined above.
        words(data, &[0x800f, 0, 0x8011, 0, 0x8013])?;
        fields(data, &[1])?;
        words(data, &[0x8015, 0x18, 0x19])?;
    }
    exact(data, &[3, 0, 0])?;
    fields(data, &[created])?;
    for _ in 0..3 {
        text(data, "")?;
    }
    fields(data, &[NONE])
}

fn occurrence(
    data: &mut &[u8],
    first: bool,
    layout: &Layout,
    root: usize,
) -> Option<(usize, String, super::Binding)> {
    object_prefix(data, root, first)?;
    words(data, &[0x800a, 0x8007])?;
    // Slot 5 in status() must be zero (shown); a separate state label
    // must also name the supported child display state. The byte by the
    // occurrence ID and the extension triple do not encode this status.
    status(data)?;
    text(data, STATE)?;
    fields(data, &[1, 0, 0, 0, NONE])?;
    context(data, first, &layout.flat.name, layout.created)?;
    let opaque = take(data, 1)?[0];
    let id = uint(data)?;
    words(data, &[0x8017])?;
    let name = string(data)?;
    words(data, &[0])?;
    fields(data, &[NONE, 0])?;
    text(data, "")?;
    fields(data, &[NONE, 0xcb])?;
    if first {
        class(data, b"moExtObject_c")?;
    } else {
        words(data, &[0x801b])?;
    }
    words(data, &[0x18, 0x19])?;
    exact(data, &[3, 0, 0])?;
    fields(data, &[layout.created])?;
    text(data, "")?;
    text(data, "")?;
    zeros(data, 1)?;
    take(data, 8)?; // opaque ExtObject payload
    fields(data, &[1, NONE])?;
    text(data, CONFIG)?;
    fields(data, &[0])?;
    let extension = [uint(data)?, uint(data)?, uint(data)?];
    text(data, CONFIG)?;
    Some((id, name, (opaque, extension)))
}

// The trailing file roster is not the placement array: it is in a
// different order and stores basenames and child creation times, not IDs.
fn roster(data: &mut &[u8], tree: &Tree, layout: &Layout, root: usize) -> Option<()> {
    object_prefix(data, root, false)?;
    fields(data, &[0, 0, 1, 0x40000, 1, 0x40001, COUNT])?;
    let mut matched = [false; COUNT];
    for i in 0..COUNT {
        words(data, &[0x801b, 0x8017])?;
        let saved = string(data)?;
        let basename = saved.rsplit(['/', '\\']).next()?;
        words(data, &[0x8017])?;
        let label = string(data)?;
        exact(data, &[2, 0, 0])?;
        let created = uint(data)?;
        let mut candidates =
            tree.rows
                .iter()
                .zip(&layout.part_times)
                .enumerate()
                .filter(|&(_, (row, &stamp))| {
                    row.file == basename
                        && stamp == created
                        && row
                            .name
                            .rsplit_once('-')
                            .is_some_and(|(stem, _)| stem == label)
                });
        let (index, _) = candidates.next()?;
        if candidates.next().is_some() || matched[index] {
            return None;
        }
        matched[index] = true;
        text(data, "")?;
        text(data, "")?;
        zeros(data, 1)?;
        take(data, 8)?; // opaque ExtObject payload
        fields(data, &[0, i])?;
        text(data, CONFIG)?;
        fields(data, &[0, 0])?;
        uint(data)?; // opaque per-file extension
    }
    words(data, &[0, 0])?;
    text(data, "")?;
    fields(data, &[0])?;
    class(data, b"suObList")?;
    zeros(data, 26)?;
    words(data, &[0x804c])?;
    zeros(data, 28)?;
    fields(data, &[2])
}

pub(super) fn check(
    bytes: &[u8],
    tree: &Tree,
    layout: &Layout,
    stamp: usize,
) -> Option<super::Bindings> {
    if bytes.len() > 64 * 1024
        || layout.version != 11000
        || tree.configuration != CONFIG
        || tree.rows.len() != COUNT
        || layout.flat.parts.len() != COUNT
        || layout.part_times.len() != COUNT
        || matches!(layout.created, 0 | NONE)
        || matches!(layout.modified, 0 | NONE)
    {
        return None;
    }
    let mut expected = HashMap::new();
    for (part, row) in layout.flat.parts.iter().zip(&tree.rows) {
        let id = part.id as usize;
        if matches!(id, 0 | NONE)
            || row.hidden
            || row.suppressed
            || row.assembly
            || row.configuration != CONFIG
            || expected.insert(id, row.name.as_str()).is_some()
        {
            return None;
        }
    }
    let mut data = bytes;
    let root = header(&mut data, layout.modified)?;
    if root != stamp {
        return None;
    }
    let mut result = HashMap::new();
    for i in 0..COUNT {
        let (id, name, values) = occurrence(&mut data, i == 0, layout, root)?;
        if expected.remove(&id)? != name {
            return None;
        }
        result.insert(id, values);
    }
    roster(&mut data, tree, layout, root)?;
    (data.is_empty() && expected.is_empty()).then_some(result)
}
