//! Unlinked version 11000. One active Default with five distinct,
//! single-body placements. Never infer visibility from the XML alone.
use super::super::{Part, placement_record};
use super::{
    DMat3, DVec3, HashMap, Layout, NONE, Node, Row, Stamps, Tree, fields, nested, string, take,
    uint, vector, word,
};

mod body;
mod config;
#[cfg(test)]
mod tests;
pub(super) use body::prototype;

type Binding = (u8, [usize; 3]);
pub(super) type Bindings = HashMap<usize, Binding>;
const CONFIG: &str = "Default";

pub(super) fn inventory(
    root: Node<'_, '_>,
    config: Node<'_, '_>,
    objects: &HashMap<u64, Node<'_, '_>>,
    rows: &[Row],
    state: &str,
) -> Option<()> {
    if state != "Display State-1"
        || config.attribute("swName")? != CONFIG
        || root.attribute("swConfigurationId")? != "0"
        || root.attribute("swConfigurationFlags")? != "-2147221120"
    {
        return None;
    }
    for (reference, row) in root.children().filter(Node::is_element).zip(rows) {
        let target = objects.get(&reference.attribute("swModelRef")?.parse().ok()?)?;
        if target.attribute("swConfigurationFlags")? != "-2143289088"
            || row.configuration != CONFIG
            || row.excluded
            || reference.attribute("swDisplayMode")? != "6"
            || reference.attribute("swHlrDisplayQuality")? != "1"
            || reference.attribute("swEdgesInShadedMode")? != "NO"
            || reference.attribute("swZone")? != "NO"
        {
            return None;
        }
    }
    Some(())
}

fn manager_header(mut data: &[u8], modified: usize) -> Option<usize> {
    data = data.strip_prefix(
        b"\xff\xff\x01\0\x13\0dmConfigMgrHeader_c\x01\0\xff\xff\x01\0\x10\0dmConfigHeader_c",
    )?;
    fields(&mut data, &[1])?;
    (string(&mut data)? == CONFIG).then_some(())?;
    fields(&mut data, &[0, modified])?;
    (string(&mut data)? == CONFIG).then_some(())?;
    fields(&mut data, &[NONE, 0])?;
    if !string(&mut data)?.is_empty() || !string(&mut data)?.is_empty() {
        return None;
    }
    fields(&mut data, &[0x80040180])?;
    let stamp = uint(&mut data)?;
    fields(&mut data, &[2, 0])?;
    (data.is_empty() && !matches!(stamp, 0 | NONE)).then_some(stamp)
}

pub(super) fn check(tree: &Tree, layout: &Layout, stamps: &Stamps) -> Option<usize> {
    let saved = stamps.unlinked.as_ref()?;
    let stamp = manager_header(&saved.header, layout.modified)?;
    let bindings = config::check(&saved.config, tree, layout, stamps.root)?;
    nested::unlinked_state(&saved.visual, layout, tree, bindings)?;
    Some(stamp)
}

// Six plain styles and four construction-line records. Each construction
// line has two additional entries. These are not mesh or visibility data.
pub(super) fn styles(data: &mut &[u8], rows: usize) -> Option<()> {
    if word(data)? != rows + 1 + 3 * 4 {
        return None;
    }
    let mut lines = 0;
    for _ in 0..rows + 1 + 4 {
        fields(data, &[60, 9])?;
        match uint(data)? {
            15 => {
                fields(data, &[15, 0, 0, 0])?;
                (word(data)? == 0xbf80).then_some(())?;
                fields(data, &[99, 0, 0])?;
            }
            5 => {
                lines += 1;
                fields(data, &[5, 0, 1, 0])?;
                (word(data)? == 0xbf80).then_some(())?;
                fields(data, &[2, 0, 0])?;
                let kind = uint(data)?;
                fields(data, &[12, 0x808080, 0])?;
                (word(data)? == 0xbf80).then_some(())?;
                fields(data, &[NONE, 0])?;
                match (kind, string(data)?.as_str()) {
                    (78, "CONTINUOUS") => {
                        fields(data, &[56, 1])?;
                        vector(data)?;
                        fields(data, &[2, 0])?;
                    }
                    (68, "CHAIN") => {
                        fields(data, &[80, 4])?;
                        vector(data)?;
                        vector(data)?;
                        (take(data, 1)? == [0]).then_some(())?;
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    (lines == 4).then_some(())
}

// The saved sphere must attain the two-sphere lower bound and contain
// every placed box sphere. This is not the version-14000 expansion rule.
fn enclosure(parts: &[Part], bounds: [DVec3; 2]) -> Option<(DVec3, f64)> {
    let mut low = DVec3::splat(f64::INFINITY);
    let mut high = -low;
    let mut spheres = Vec::new();
    for p in parts {
        let [a, b] = p.bounds;
        let center = p.rotation * ((a + b) * 0.5) + p.translation;
        let half = (b - a) * 0.5;
        let extent = p.rotation.abs() * half;
        low = low.min(center - extent);
        high = high.max(center + extent);
        spheres.push((center, half.length()));
    }
    if !low.abs_diff_eq(bounds[0], 1e-9) || !high.abs_diff_eq(bounds[1], 1e-9) {
        return None;
    }
    let mut best = None;
    let mut radius = 0.;
    for (i, &(a, r)) in spheres.iter().enumerate() {
        for &(b, s) in &spheres[..i] {
            let distance = a.distance(b);
            let lower = (distance + r + s) * 0.5;
            if lower > radius && distance > (r - s).abs() {
                radius = lower;
                best = Some(a + (b - a) * ((radius - r) / distance));
            }
        }
    }
    let center = best?;
    spheres
        .iter()
        .all(|&(c, r)| center.distance(c) + r <= radius + 1e-9)
        .then_some((center, radius))
}

pub(super) fn root(data: &mut &[u8], bytes: &[u8], layout: &Layout) -> Option<()> {
    let flat = &layout.flat;
    let (center, expected) = enclosure(&flat.parts, flat.bounds)?;
    let radius = placement_record(data, DMat3::IDENTITY, DVec3::ZERO, flat.bounds, center)?;
    let end = bytes.len() - data.len() - 2;
    if (radius - expected).abs() > 1e-9
        || bytes[8..88] != bytes[end - 80..end]
        || string(data)? != CONFIG
    {
        return None;
    }
    fields(data, &[0, layout.modified, 16])?;
    if !string(data)?.is_empty() || !string(data)?.is_empty() {
        return None;
    }
    fields(
        data,
        &[
            0, 0, 6, 0, 0x408f4000, 1, 0, 0, NONE, 1, 0, 0, NONE, NONE, 0,
        ],
    )?;
    names(data, &flat.name, 0)
}

fn names(data: &mut &[u8], name: &str, kind: usize) -> Option<()> {
    if !string(data)?.is_empty()
        || !string(data)?.is_empty()
        || string(data)? != name
        || string(data)? != CONFIG
    {
        return None;
    }
    fields(
        data,
        &[0, 0, 0, 1, 0, 0, 0, 0, usize::from(kind == 4), kind, 0],
    )?;
    (word(data)? == 0).then_some(())
}

pub(super) fn leaf(data: &mut &[u8], row: &Row, p: &Part, time: usize, first: bool) -> Option<()> {
    let name = row.file.rsplit_once('.')?.0;
    (string(data)? == CONFIG).then_some(())?;
    fields(data, &[0, p.stamp, time])?;
    if string(data)? != name || string(data)?.rsplit(['/', '\\']).next()? != row.file {
        return None;
    }
    fields(data, &[0, 0, 6])?;
    let density = f64::from_le_bytes(take(data, 8)?.try_into().ok()?);
    if !matches!(density, 1000. | 7800.) {
        return None;
    }
    fields(data, &[1, 0, 1, 0, 1, 0, 0, p.id as usize, NONE, 0])?;
    names(data, name, if first { 4 } else { 3 })
}
