//! Read selected named members of a version-4 SOLIDWORKS block container.
//! Layout: cadmpeg project, docs/formats/sldprt.md §§1.1–1.4 (CC BY 4.0).
//! Cache cells resemble ZIP headers, so never scan for payloads by name.

use flate2::{Crc, Decompress, FlushDecompress, Status};

const MIB: usize = 1024 * 1024;

pub(super) struct Members {
    pub xml: Vec<u8>,
    pub png: Option<Vec<u8>>,
    pub display: Option<Vec<u8>>,
}

// Only called on slices already checked for the complete fixed header.
fn word(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize
}

fn long(bytes: &[u8], at: usize) -> usize {
    word(bytes, at) | word(bytes, at + 2) << 16
}

fn inflate(payload: &[u8], header: &[u8], limit: usize) -> Option<Vec<u8>> {
    let size = long(header, 24);
    if size == 0 || size > limit || payload.len() > limit {
        return None;
    }
    let mut output = vec![0; size + 1];
    let mut decoder = Decompress::new(false);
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
    let mut crc = Crc::new();
    crc.update(&output);
    (crc.sum() as usize == long(header, 16)).then_some(output)
}

pub(super) fn read(bytes: &[u8]) -> Option<Members> {
    members(bytes, b"swXmlContents/COMPINSTANCETREE", true, |_| true)
}

pub(super) fn part_display(bytes: &[u8], eligible: fn(&[u8]) -> bool) -> Option<Vec<u8>> {
    members(bytes, b"swXmlContents/FEATURES", false, eligible)?.display
}

fn members(
    bytes: &[u8],
    xml_name: &[u8],
    with_image: bool,
    eligible: fn(&[u8]) -> bool,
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
        let matches = |s: &[u8]| {
            name.len() == s.len()
                && name
                    .iter()
                    .zip(s)
                    .all(|(a, b)| a.rotate_left(4).eq_ignore_ascii_case(b))
        };
        if matches(xml_name) {
            if xml.is_some() {
                return None;
            }
            xml = Some(inflate(payload, h, 4 * MIB)?);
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
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return None;
    }
    let xml = xml?;
    if !eligible(&xml) {
        return None;
    }
    Some(Members {
        xml,
        png,
        display: display.and_then(|(data, header)| inflate(data, header, 32 * MIB)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write;

    const TREE: &str = "swXmlContents/COMPINSTANCETREE";

    // Root-only layout with a substituted ZIP signature for each record type.
    fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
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
