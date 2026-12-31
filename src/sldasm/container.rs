//! Read selected named members of SOLIDWORKS block or compound containers.
//! Layout: cadmpeg project, docs/formats/sldprt.md §§1.1–1.4 (CC BY 4.0).
//! Cache cells resemble ZIP headers, so never scan for payloads by name.

use flate2::{Crc, Decompress, FlushDecompress, Status};
use std::io::{Cursor, Read};

const MIB: usize = 1024 * 1024;

pub(super) struct Members {
    pub xml: Vec<u8>,
    pub png: Option<Vec<u8>>,
    pub display: Option<Vec<u8>>,
    pub split: Option<Split>,
    pub stamps: Option<Stamps>,
    part_layout: Option<PartLayout>,
}

pub(super) struct Stamps {
    pub version: u32,
    pub created: usize,
    pub modified: usize,
    pub root: usize,
    pub visuals: Option<Visuals>,
    pub unlinked: Option<Unlinked>,
}

pub(super) struct Unlinked {
    pub header: Vec<u8>,
    pub config: Vec<u8>,
    pub visual: Vec<u8>,
}

pub(super) struct Visuals {
    pub header_tag: usize,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct PartStamp {
    pub version: u32,
    pub created: u32,
    pub modified: u32,
    pub sketch_candidate: bool,
    pub compound_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PartLayout {
    Legacy(u32),
    Sketch(u32),
    Gear10000,
    Block10000,
    Chamfer11000,
    Imported10000,
}

type PartCheck = fn(&[u8]) -> Option<PartStamp>;

pub(super) struct Split {
    pub directory: Vec<u8>,
    pub faces: Vec<u8>,
    pub assembly: String,
    pub part: String,
    pub child_xml: Vec<u8>,
    pub part_xml: Vec<u8>,
}

// Only called on slices already checked for the complete fixed header.
fn word(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize
}

fn long(bytes: &[u8], at: usize) -> usize {
    word(bytes, at) | word(bytes, at + 2) << 16
}

fn expand(payload: &[u8], size: usize, limit: usize, zlib: bool) -> Option<Vec<u8>> {
    if size == 0 || size > limit || payload.len() > limit {
        return None;
    }
    let mut output = vec![0; size + 1];
    let mut decoder = Decompress::new(zlib);
    if decoder
        .decompress(payload, &mut output, FlushDecompress::Finish)
        .ok()?
        != Status::StreamEnd
        || decoder.total_in() != payload.len() as u64
        || decoder.total_out() != size as u64
    {
        return None;
    }
    output.truncate(size);
    Some(output)
}

fn inflate(payload: &[u8], header: &[u8], limit: usize) -> Option<Vec<u8>> {
    let output = expand(payload, long(header, 24), limit, false)?;
    let mut crc = Crc::new();
    crc.update(&output);
    (crc.sum() as usize == long(header, 16)).then_some(output)
}

pub(super) fn read(bytes: &[u8]) -> Option<Members> {
    if bytes.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
        return compound(bytes);
    }
    members(bytes, b"swXmlContents/COMPINSTANCETREE", true, None)
}

// Older assemblies store their inventory in a single ZLB-wrapped stream.
// Do not interpret the separate legacy display cache as block-format graphics.
const ZLB: &[u8] = b"\x23\x1d\xd5\x71\xda\x81\x48\xa2\xa8\x58\x98\xb2\x1b\x89\xef\x99";

fn compound(bytes: &[u8]) -> Option<Members> {
    if bytes.len() > 16 * MIB || !bytes.len().is_multiple_of(512) {
        return None;
    }
    let mut file = cfb::CompoundFile::open_strict(Cursor::new(bytes)).ok()?;
    if file.version() != cfb::Version::V3
        || file
            .walk()
            .enumerate()
            .any(|(i, e)| i >= 4096 || e.path().components().count() > 32)
        || file.exists("/swXmlContents/COMPINSTANCETREE")
    {
        return None;
    }
    let mut stream = |path: &str, limit: u64| {
        let mut reader = file.open_stream(path).ok()?;
        if reader.is_empty() || reader.len() > limit {
            return None;
        }
        let mut data = vec![0; reader.len() as usize];
        reader.read_exact(&mut data).ok()?;
        Some(data)
    };
    let data = stream("/swXmlContents/COMPINSTANCETREE__ZLB", 4 * MIB as u64)?;
    let frame = data.strip_prefix(ZLB)?.strip_suffix(&[0; 8])?;
    let payload = frame.get(8..)?;
    if payload.len() != long(frame, 4) {
        return None;
    }
    Some(Members {
        xml: expand(payload, long(frame, 0), 4 * MIB, true)?,
        png: stream("/PreviewPNG", 8 * MIB as u64),
        display: None,
        split: None,
        stamps: None,
        part_layout: None,
    })
}

pub(super) fn part_display(bytes: &[u8], check: PartCheck) -> Option<(PartLayout, Vec<u8>)> {
    let m = members(bytes, b"swXmlContents/FEATURES", false, Some(check))?;
    Some((m.part_layout?, m.display?))
}

fn members(
    bytes: &[u8],
    xml_name: &[u8],
    with_image: bool,
    check_part: Option<PartCheck>,
) -> Option<Members> {
    if bytes.get(4..8)? != [0, 0, 0, 4] {
        return None;
    }
    // The end record may be followed by opaque padding. Require both
    // locators and both entry counts to agree on a single directory.
    let tail = bytes.len().saturating_sub(64 * 1024);
    let mut roots = bytes[tail..].windows(22).enumerate().filter_map(|(i, h)| {
        let count = word(h, 8);
        let start = long(h, 16).checked_add(8)?;
        let end = tail + i;
        (long(h, 4) == 0
            && word(h, 20) == 0
            && count == word(h, 10)
            && (1..=4096).contains(&count)
            && long(h, 12) >= 46 * count
            && start.checked_add(long(h, 12))? == end)
            .then_some((start, end, count))
    });
    let (start, end, count) = roots.next()?;
    if roots.next().is_some() {
        return None;
    }

    let mut directory = bytes.get(start..end)?;
    let central = directory.get(..4)?;
    let mut local = None;
    let mut ranges = Vec::with_capacity(count);
    let mut xml = None;
    let mut png = None;
    let mut display = None;
    let mut seen_display = false;
    let mut model_stamps = Vec::new();
    let mut headers = Vec::new();
    let mut keywords = Vec::new();
    let mut part_configs = Vec::new();
    let mut content_info = Vec::new();
    let mut resolved = Vec::new();
    let mut visuals = Vec::new();
    let mut configs = Vec::new();
    let mut config_headers = Vec::new();
    let mut model_headers = Vec::new();
    let mut assembly_visuals = Vec::new();
    let mut embedded_part = false;
    let mut display_stamps = Vec::new();
    let mut face_members = Vec::new();
    let mut imports = Vec::new();
    for _ in 0..count {
        let h = directory.get(..46)?;
        let len = word(h, 28);
        if &h[..4] != central
            || h[4..12] != [0, 0, 20, 0, 6, 0, 8, 0]
            || h[30..36] != [0; 6]
            || !(1..=1024).contains(&len)
        {
            return None;
        }
        let name = directory.get(46..46 + len)?;
        directory = &directory[46 + len..];
        let offset = long(h, 42).checked_add(8)?;
        let member = bytes.get(offset..start)?;
        let signature = member.get(..4)?;
        if signature == central
            || *local.get_or_insert(signature) != signature
            || member.get(4..30)? != &h[6..32]
            || member.get(30..30 + len)? != name
        {
            return None;
        }
        let payload = member.get(30 + len..)?.get(..long(h, 20))?;
        ranges.push((offset, offset + 30 + len + payload.len()));
        let starts = |s: &[u8]| {
            name.len() >= s.len()
                && name
                    .iter()
                    .zip(s)
                    .all(|(a, b)| a.rotate_left(4).eq_ignore_ascii_case(b))
        };
        let matches = |s: &[u8]| name.len() == s.len() && starts(s);
        if matches(xml_name) {
            if xml.is_some() {
                return None;
            }
            xml = Some(inflate(payload, h, 4 * MIB)?);
        } else if matches(b"ModelStamps") {
            model_stamps.push((payload, h));
        } else if matches(b"Header2") {
            headers.push((payload, h));
        } else if check_part.is_some() && matches(b"swXmlContents/KEYWORDS") {
            keywords.push((payload, h));
        } else if check_part.is_some() && matches(b"Contents/Config-0") {
            part_configs.push((payload, h));
        } else if check_part.is_some() && matches(b"SwDocContentMgr/SwDocContentMgrInfo") {
            content_info.push((payload, h));
        } else if check_part.is_some() && matches(b"Contents/Config-0-ResolvedFeatures") {
            resolved.push((payload, h));
        } else if matches(b"ThirdPtyStore/VisualStates") {
            visuals.push((payload, h));
        } else if matches(b"Contents/CMgr") {
            configs.push((payload, h));
        } else if matches(b"Contents/CMgrHdr2") {
            config_headers.push((payload, h));
        } else if matches(b"Contents/Config-0-ModelHeader") {
            model_headers.push((payload, h));
        } else if matches(b"_MO_VERSION_11000/AssyVisualData") {
            assembly_visuals.push((payload, h));
        } else if starts(b"VirtualComp")
            || (check_part.is_some() && (starts(b"ImportedComp") || starts(b"FaceTessellations")))
        {
            embedded_part = true;
        } else if starts(b"_DL_VERSION_") {
            // A second versioned cache makes the display selection ambiguous.
            let version = if matches(b"_DL_VERSION_9000/DLUpdateStamp") {
                9000
            } else if matches(b"_DL_VERSION_10000/DLUpdateStamp") {
                10000
            } else if matches(b"_DL_VERSION_11000/DLUpdateStamp") {
                11000
            } else if with_image && matches(b"_DL_VERSION_14000/DLUpdateStamp") {
                14000
            } else {
                0
            };
            display_stamps.push((version, payload, h));
        } else if with_image && matches(b"PreviewPNG") {
            if png.is_some() {
                return None;
            }
            png = Some(inflate(payload, h, 8 * MIB)?);
        } else if matches(b"Contents/DisplayLists") {
            // A damaged or ambiguous optional mesh never replaces the inventory.
            display = if seen_display {
                None
            } else {
                Some((payload, h))
            };
            seen_display = true;
        } else if with_image {
            // Index only the two known namespaces. Member names are never
            // filesystem paths and an embedded assembly is read one level deep.
            let decoded: Vec<_> = name.iter().map(|b| b.rotate_left(4)).collect();
            let prefix = decoded.split(|b| *b == b'/').next()?;
            if prefix.eq_ignore_ascii_case(b"FaceTessellations")
                || prefix.eq_ignore_ascii_case(b"ImportedComp")
            {
                let group = if prefix.eq_ignore_ascii_case(b"ImportedComp") {
                    &mut imports
                } else {
                    &mut face_members
                };
                group.push((decoded, payload, h));
            }
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return None;
    }
    let xml = xml?;
    // Missing or damaged stamps invalidate only the dependent mesh, not
    // the assembly inventory or unrelated embedded documents.
    let single = |entries: &[(&[u8], &[u8])], limit| {
        let [(payload, h)] = entries else { return None };
        inflate(payload, h, limit)
    };
    let mut part_header = None;
    let stamps = (|| {
        if with_image && (!imports.is_empty() || !face_members.is_empty()) {
            return None;
        }
        let [(model, mh)] = model_stamps.as_slice() else {
            return None;
        };
        let [(version, update, uh)] = display_stamps.as_slice() else {
            return None;
        };
        let model = inflate(model, mh, 64)?;
        let update = inflate(update, uh, 64)?;
        // The empty version-10000 root part has a placeholder, not the
        // root stamp. Header2 repeats that stamp and the creation time.
        let mut visual_data = None;
        if matches!(*version, 10000 | 14000) {
            let [(payload, h)] = headers.as_slice() else {
                return None;
            };
            let header = inflate(payload, h, MIB)?;
            let offset = if *version == 14000 { 182 } else { 138 };
            let suffix = header.get(header.len().checked_sub(offset)?..)?;
            if !header.starts_with(b"\xff\xff\x01\0\x0a\0moHeader_c")
                || suffix[..4] != *model.get(8..12)?
                || suffix[4..12] != [0; 8]
                || suffix[12..16] != *model.get(..4)?
                || suffix[16..30] != [0; 14]
            {
                return None;
            }
            if *version == 14000 {
                // The header tag is layout-specific, not an occurrence
                // count. Check it together with the visual-state grammar.
                let [(payload, h)] = visuals.as_slice() else {
                    return None;
                };
                if embedded_part || !imports.is_empty() || !face_members.is_empty() {
                    return None;
                }
                visual_data = Some(Visuals {
                    header_tag: long(suffix, 30),
                    data: inflate(payload, h, 64 * 1024)?,
                });
            } else if check_part.is_some() {
                part_header = Some(header);
            }
        }
        // Independent of the linked 11000 layout and of standalone parts.
        // Never substitute an inferred display state when a stream is missing.
        let unlinked = (|| {
            if *version != 11000 || !with_image || embedded_part {
                return None;
            }
            let header = single(&headers, MIB)?;
            let config_model = single(&model_headers, MIB)?;
            let manager = single(&config_headers, 1024)?;
            // The active model header repeats Header2 except for one
            // layout word. Both also carry the body property timestamp.
            let properties = header.len().checked_sub(196)?;
            let tag = header.len() - 120;
            let suffix = &header[header.len() - 150..];
            if !header.starts_with(b"\xff\xff\x01\0\x0a\0moHeader_c")
                || config_model.len() != header.len()
                || config_model[..tag] != header[..tag]
                || long(&config_model, tag) != 5
                || config_model[tag + 4..] != header[tag + 4..]
                || manager.get(117..121)? != &header[properties..properties + 4]
                || suffix[..4] != *model.get(8..12)?
                || suffix[4..12] != [0; 8]
                || suffix[12..16] != *model.get(..4)?
                || suffix[16..30] != [0; 14]
                || long(suffix, 30) != 1
                || single(&assembly_visuals, 64)? != [0; 4]
            {
                return None;
            }
            Some(Unlinked {
                header: manager,
                config: single(&configs, 64 * 1024)?,
                visual: single(&visuals, 64 * 1024)?,
            })
        })();
        (*version != 0
            && model.len() == 12
            && update.len() == 6
            && word(&update, 4) == 0
            && long(&model, 4) == long(&update, 0))
        .then(|| Stamps {
            version: *version,
            created: long(&model, 0),
            modified: long(&model, 4),
            root: long(&model, 8),
            visuals: visual_data,
            unlinked,
        })
    })();
    let part_visual = check_part.and_then(|_| single(&visuals, 64 * 1024));
    let part_layout = if let Some(check) = check_part {
        let stamp = check(&xml)?;
        let saved = stamps.as_ref()?;
        if saved.created != stamp.created as usize
            || saved.modified != stamp.modified as usize
            || saved.version != stamp.version
        {
            return None;
        }
        let state = || {
            if embedded_part || saved.root == 0 {
                return None;
            }
            let visual = part_visual.as_deref()?;
            let (layout, features) = super::graphics::part::read_state(visual, stamp.version)?;
            // Nine records can be four sketches, or three sketches and
            // a cut. Only the latter uses the extended configuration.
            if stamp.compound_path.is_some()
                != matches!(layout, PartLayout::Gear10000 | PartLayout::Block10000)
            {
                return None;
            }
            if matches!(
                layout,
                PartLayout::Sketch(10000) | PartLayout::Gear10000 | PartLayout::Block10000
            ) {
                use super::graphics::part::history;
                let header = part_header.as_deref()?;
                let active = single(&part_configs, MIB)?;
                let compound = if let Some(path) = stamp.compound_path.as_deref() {
                    let manager = single(&configs, MIB)?;
                    let block_update = if layout == PartLayout::Block10000 {
                        // Compare the entire framed moVisualProperties_c,
                        // including the trailer that differs from the arm.
                        let properties = visual.get(280..835)?;
                        if !manager.get(248..)?.starts_with(properties)
                            || !active.get(header.len() + 92..)?.starts_with(properties)
                        {
                            return None;
                        }
                        Some(history::block_update(&single(&content_info, 1024)?, saved)?)
                    } else {
                        None
                    };
                    Some(history::Compound {
                        path,
                        block_update,
                        manager,
                        header: single(&config_headers, 1024)?,
                    })
                } else {
                    None
                };
                history::check(
                    &features,
                    header,
                    &active,
                    &single(&keywords, 64 * 1024)?,
                    &single(&resolved, MIB)?,
                    saved,
                    compound,
                )?;
            }
            Some(layout)
        };
        // The extra 11000 conversion needs identical document and active
        // configuration headers. Older display checks remain independent.
        let checked_state = || {
            let ([(main, mh)], [(config, ch)]) = (headers.as_slice(), model_headers.as_slice())
            else {
                return None;
            };
            let header = inflate(main, mh, MIB)?;
            let tail = header.get(header.len().checked_sub(150)?..)?;
            if !header.starts_with(b"\xff\xff\x01\0\x0a\0moHeader_c")
                || header != inflate(config, ch, MIB)?
                || long(tail, 0) != saved.root
                || tail[4..12] != [0; 8]
                || long(tail, 12) != saved.created
                || tail[16..34] != [0; 18]
                || long(tail, 34) != 4
            {
                return None;
            }
            state()
        };
        Some(match stamp.version {
            10000 => state()?,
            11000 if stamp.sketch_candidate => checked_state().unwrap_or(PartLayout::Legacy(11000)),
            version => PartLayout::Legacy(version),
        })
    } else {
        None
    };
    let split = (|| {
        if face_members.len() != 2 || imports.len() != 2 {
            return None;
        }
        let member = |key: &[u8], limit| {
            let (_, data, header) = face_members.iter().find(|(name, _, _)| name == key)?;
            inflate(data, header, limit)
        };
        let imported = |ext: &str, section: &[u8]| {
            let (name, data, header) = imports.iter().find(|(name, _, _)| {
                name[name.len().saturating_sub(ext.len())..].eq_ignore_ascii_case(ext.as_bytes())
            })?;
            let file = std::str::from_utf8(name)
                .ok()?
                .strip_prefix("ImportedComp/")?;
            let embedded = inflate(data, header, 16 * MIB)?;
            let child = members(&embedded, section, false, None)?;
            Some((file.to_owned(), child.xml))
        };
        let (assembly, child_xml) = imported(".sldasm", b"swXmlContents/COMPINSTANCETREE")?;
        let (part, part_xml) = imported(".sldprt", b"swXmlContents/FEATURES")?;
        Some(Split {
            directory: member(b"FaceTessellations/Directory", 64 * 1024)?,
            faces: member(b"FaceTessellations/000-000-001", 32 * MIB)?,
            assembly,
            part,
            child_xml,
            part_xml,
        })
    })();
    let display = display.and_then(|(data, header)| inflate(data, header, 32 * MIB));
    if part_layout == Some(PartLayout::Block10000)
        && !display
            .as_deref()?
            .get(4605..)?
            .starts_with(part_visual.as_deref()?.get(280..835)?)
    {
        return None;
    }
    Some(Members {
        part_layout,
        stamps,
        split,
        xml,
        png,
        display,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write;

    const TREE: &str = "swXmlContents/COMPINSTANCETREE";

    fn legacy(frame: &[u8], duplicate: bool) -> Vec<u8> {
        let mut file =
            cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))
                .unwrap();
        file.create_storage("swXmlContents").unwrap();
        file.create_stream(format!("{TREE}__ZLB"))
            .unwrap()
            .write_all(frame)
            .unwrap();
        if duplicate {
            file.create_stream(TREE)
                .unwrap()
                .write_all(b"second tree")
                .unwrap();
        }
        file.create_stream("PreviewPNG")
            .unwrap()
            .write_all(&[1; 8192])
            .unwrap();
        file.create_storage("Contents").unwrap();
        file.create_stream("Contents/DisplayLists")
            .unwrap()
            .write_all(b"not block graphics")
            .unwrap();
        file.into_inner().into_inner()
    }

    #[test]
    fn compound_structure_requires_one_exact_zlib_member_and_no_graphics() {
        use flate2::write::ZlibEncoder;
        let xml = b"<swSolidWorks/>";
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(xml).unwrap();
        let data = zlib.finish().unwrap();
        let mut frame = ZLB.to_vec();
        frame.extend((xml.len() as u32).to_le_bytes());
        frame.extend((data.len() as u32).to_le_bytes());
        frame.extend(&data);
        frame.extend([0; 8]);
        let original = legacy(&frame, false);
        let m = read(&original).unwrap();
        assert_eq!(m.xml, xml);
        assert_eq!(m.png.unwrap(), vec![1; 8192]);
        assert!(m.display.is_none() && m.split.is_none() && m.stamps.is_none());
        assert!(read(&original[..original.len() - 1]).is_none());
        assert!(read(&legacy(&frame, true)).is_none());
        for offset in [0, 16, 19, 20, 24, frame.len() - 9, frame.len() - 1] {
            let mut bad = frame.clone();
            bad[offset] ^= 1;
            assert!(read(&legacy(&bad, false)).is_none(), "{offset}");
        }
        frame.insert(frame.len() - 8, 0);
        frame[20] += 1;
        assert!(read(&legacy(&frame, false)).is_none());
    }

    // Root-only layout with a substituted ZIP signature for each record type.
    pub(in crate::sldasm) fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = vec![1, 0, 0, 0, 0, 0, 0, 4];
        let mut directory = Vec::new();
        for &(name, data) in parts {
            let mut deflate = DeflateEncoder::new(Vec::new(), Compression::default());
            deflate.write_all(data).unwrap();
            let payload = deflate.finish().unwrap();
            let mut crc = Crc::new();
            crc.update(data);
            let mut fields = vec![20, 0, 6, 0, 8, 0, 0, 0, 0, 0];
            for value in [
                crc.sum(),
                payload.len() as u32,
                data.len() as u32,
                name.len() as u32,
            ] {
                fields.extend(value.to_le_bytes());
            }
            let encoded: Vec<_> = name.bytes().map(|b| b.rotate_left(4)).collect();
            directory.extend(b"DIR!\0\0");
            directory.extend(&fields);
            directory.extend([0u8; 10]);
            directory.extend(((bytes.len() - 8) as u32).to_le_bytes());
            directory.extend(&encoded);
            bytes.extend(b"FILE");
            bytes.extend(fields);
            bytes.extend(encoded);
            bytes.extend(payload);
        }
        let start = (bytes.len() - 8) as u32;
        bytes.extend(&directory);
        bytes.extend(b"END!\0\0\0\0");
        bytes.extend((parts.len() as u16).to_le_bytes().repeat(2));
        bytes.extend((directory.len() as u32).to_le_bytes());
        bytes.extend(start.to_le_bytes());
        bytes.extend([0; 2]);
        bytes
    }

    #[test]
    fn part_stamps_must_be_unique_and_agree_with_the_xml() {
        let xml: PartCheck = |_| {
            Some(PartStamp {
                version: 9000,
                created: 11,
                modified: 42,
                sketch_candidate: false,
                compound_path: None,
            })
        };
        let model = ("ModelStamps", &b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"[..]);
        let update = ("_DL_VERSION_9000/DLUpdateStamp", &b"\x2a\0\0\0\0\0"[..]);
        let mut entries = vec![
            ("swXmlContents/FEATURES", &b"xml"[..]),
            ("Contents/DisplayLists", b"mesh"),
            model,
            update,
        ];
        assert_eq!(
            part_display(&package(&entries), xml),
            Some((PartLayout::Legacy(9000), b"mesh".to_vec()))
        );
        for extra in [
            model,
            update,
            ("_DL_VERSION_11000/DLUpdateStamp", update.1),
            ("_DL_VERSION_17000/DLUpdateStamp", update.1),
        ] {
            entries.push(extra);
            assert!(part_display(&package(&entries), xml).is_none());
            entries.pop();
        }
        entries.pop();
        assert!(part_display(&package(&entries), xml).is_none());
        entries.push((update.0, b"\x29\0\0\0\0\0"));
        assert!(part_display(&package(&entries), xml).is_none());
    }

    #[test]
    fn assembly_stamps_are_optional_but_must_match_one_cache() {
        let model = ("ModelStamps", &b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"[..]);
        let update = ("_DL_VERSION_11000/DLUpdateStamp", &b"\x2a\0\0\0\0\0"[..]);
        let mut entries = vec![(TREE, &b"xml"[..]), model, update];
        let stamps = read(&package(&entries)).unwrap().stamps.unwrap();
        assert_eq!(
            (stamps.version, stamps.created, stamps.modified, stamps.root),
            (11000, 11, 42, 5)
        );
        for extra in [
            model,
            update,
            ("_DL_VERSION_9000/DLUpdateStamp", update.1),
            ("ImportedComp/other", b"data"),
        ] {
            entries.push(extra);
            let m = read(&package(&entries)).unwrap();
            assert!(m.stamps.is_none());
            assert_eq!(m.xml, b"xml");
            entries.pop();
        }
        entries[2].1 = b"\x29\0\0\0\0\0";
        assert!(read(&package(&entries)).unwrap().stamps.is_none());
    }

    #[test]
    fn flat_list_requires_root_stamp_and_creation_time_in_header() {
        let model = ("ModelStamps", &b"\x0b\0\0\0\x2a\0\0\0\x05\0\0\0"[..]);
        let update = ("_DL_VERSION_10000/DLUpdateStamp", &b"\x2a\0\0\0\0\0"[..]);
        let mut header = b"\xff\xff\x01\0\x0a\0moHeader_c".to_vec();
        let pos = header.len();
        header.extend([0; 138]);
        header[pos] = 5;
        header[pos + 12] = 11;
        let mut entries = vec![(TREE, &b"xml"[..]), model, update];
        assert!(read(&package(&entries)).unwrap().stamps.is_none());
        entries.push(("Header2", &header));
        assert_eq!(read(&package(&entries)).unwrap().stamps.unwrap().root, 5);
        for i in [0, pos, pos + 12] {
            let mut bad = header.clone();
            bad[i] ^= 1;
            let mut altered = entries.clone();
            altered[3].1 = &bad;
            assert!(read(&package(&altered)).unwrap().stamps.is_none());
        }
        entries.push(("Header2", &header));
        assert!(read(&package(&entries)).unwrap().stamps.is_none());
    }

    #[test]
    fn only_uses_an_intact_pair_of_embedded_documents_and_face_members() {
        let child = package(&[(TREE, b"child")]);
        let part = package(&[("swXmlContents/FEATURES", b"part")]);
        let mut entries = vec![
            ("ImportedComp/Inner.SLDASM", child.as_slice()),
            ("ImportedComp/P.sldprt", part.as_slice()),
            ("FaceTessellations/Directory", b"directory"),
            ("FaceTessellations/000-000-001", b"faces"),
            (TREE, b"outer"),
        ];
        let split = read(&package(&entries)).unwrap().split.unwrap();
        assert_eq!(split.child_xml, b"child");
        assert_eq!(split.part_xml, b"part");
        assert_eq!(split.faces, b"faces");
        entries.push(("facetessellations/000-000-001", b"duplicate"));
        assert!(read(&package(&entries)).unwrap().split.is_none());
        entries.pop();
        let mut broken = package(&entries);
        broken[38 + entries[0].0.len()] ^= 1;
        let inventory = read(&broken).unwrap();
        assert_eq!(inventory.xml, b"outer");
        assert!(inventory.split.is_none());
    }

    #[test]
    fn optional_display_stream_must_be_unique_and_intact() {
        let entry = ("Contents/DisplayLists", &b"graphics"[..]);
        let mut bytes = package(&[entry, (TREE, b"structure")]);
        assert_eq!(read(&bytes).unwrap().display.unwrap(), b"graphics");
        bytes[38 + entry.0.len()] ^= 1;
        assert!(read(&bytes).unwrap().display.is_none());
        assert!(
            read(&package(&[entry, (TREE, b"a"), entry]))
                .unwrap()
                .display
                .is_none()
        );
    }

    #[test]
    fn only_reads_indexed_members_with_matching_headers_and_crc() {
        let bytes = package(&[(TREE, b"structure"), ("PreviewPNG", b"picture")]);
        let members = read(&bytes).unwrap();
        assert_eq!(members.xml, b"structure");
        assert_eq!(members.png.unwrap(), b"picture");
        assert!(read(&package(&[(TREE, b"only")])).unwrap().png.is_none());
        assert!(read(&package(&[(TREE, b"a"), (TREE, b"b")])).is_none());
        assert!(read(&package(&[("PreviewPNG", TREE.as_bytes())])).is_none());
        for n in 0..bytes.len() {
            assert!(read(&bytes[..n]).is_none());
        }
        let start = long(&bytes, bytes.len() - 6) + 8;
        for offset in [7, 8 + 30, 8 + 30 + TREE.len(), start + 42, bytes.len() - 6] {
            let mut bad = bytes.clone();
            bad[offset] ^= 1;
            assert!(read(&bad).is_none());
        }
        for (field, value) in [
            (16, 0u32),
            (20, u32::MAX),
            (24, 4 * MIB as u32 + 1),
            (24, 2),
        ] {
            let mut bad = bytes.clone();
            for at in [8 + field - 2, start + field] {
                bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
            assert!(read(&bad).is_none());
        }
    }
}
