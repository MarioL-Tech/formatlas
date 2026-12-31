//! Creo UGC v2: two linked directories with fixed-width ASCII records.
//! Return only explicitly indexed images, never search the binary for JPEGs.
use std::{borrow::Cow, collections::HashSet};

fn row<'a>(data: &mut &'a [u8]) -> Option<&'a str> {
    let (line, rest) = data.split_at_checked(81)?;
    *data = rest;
    let text = std::str::from_utf8(line.strip_suffix(b"\n")?).ok()?;
    text.is_ascii().then(|| text.trim_end_matches('#'))
}

fn directory(data: &mut &[u8]) -> Option<usize> {
    let count = row(data)?
        .strip_prefix("#UGC_TOC 2 ")?
        .strip_suffix(" 81 17")?
        .parse()
        .ok()?;
    (2..=1024).contains(&count).then_some(count)
}

fn checksum(data: &[u8]) -> (u16, u16) {
    data.iter().fold((0u16, 0u16), |(sum, total), &byte| {
        let sum = sum.wrapping_add(byte.into());
        (sum, total.wrapping_add(sum))
    })
}

type Picture<'a> = (Cow<'a, [u8]>, u32);

pub(super) fn images(data: &[u8]) -> Option<Vec<Picture<'_>>> {
    let line = data.split(|&b| b == b'\n').next()?;
    let header = std::str::from_utf8(line)
        .ok()?
        .strip_prefix("#UGC:2 PART ")?;
    let revision = header.split_once(' ')?.0;
    let base = usize::from_str_radix(header.split_ascii_whitespace().nth(8)?, 16).ok()?;
    if !(line.len()..=4096).contains(&base)
        || !data.get(..base)?.ends_with(b"#-END_OF_UGC_HEADER\n")
    {
        return None;
    }
    let body = data.get(base..)?;
    let banner = body.split(|&b| b == b'\n').next()?;
    let version = match revision {
        "2149" => "10.0",
        "2063" => "9.0",
        "1934" => "6.0",
        "1876" => "4.0",
        _ => return None,
    };
    if !banner.starts_with(format!("#Creo  TM  {version}  ").as_bytes()) {
        return None;
    }
    let mut first = body.get(banner.len() + 1..)?;
    let count = directory(&mut first)?;
    let (entries, payload) = first.split_at_checked(81 * count)?;
    let (entries, mut link) = entries.split_at(81 * (count - 1));
    let fields: Vec<_> = row(&mut link)?.split_ascii_whitespace().collect();
    let [
        "NEXT_TOC_ENTRY",
        offset,
        size,
        "0",
        rev,
        "1",
        "-1",
        "0000",
        "0000",
    ] = fields[..]
    else {
        return None;
    };
    let hex = |s: &str| usize::from_str_radix(s, 16).ok();
    let toc = hex(offset)?;
    let mut second = body.get(toc..)?.strip_suffix(b"#END_OF_UGC\n")?;
    if rev != revision || second.len() != hex(size)? {
        return None;
    }
    let count = directory(&mut second)?;
    let (second, mut padding) = second.split_at_checked(81 * (count - 1))?;
    if !row(&mut padding)?.is_empty() || !padding.is_empty() {
        return None;
    }
    let mut cursor = body.len() - payload.len();
    let mut main = None;
    let mut views = Vec::new();
    let mut names = HashSet::new();
    for mut entries in [entries, second] {
        while !entries.is_empty() {
            let record = row(&mut entries)?;
            let fields: Vec<_> = record.split_ascii_whitespace().collect();
            let [name, offset, size, expanded, rev, kind, mode, a, b] = fields[..] else {
                return None;
            };
            let (offset, size) = (hex(offset)?, hex(size)?);
            // Sections are consecutive, including those we never interpret.
            let end = offset.checked_add(size)?;
            let section = body.get(offset..end)?;
            if offset != cursor || name == "NEXT_TOC_ENTRY" || !body[end..].starts_with(b"#\n") {
                return None;
            }
            cursor = end + 2;
            let bytes = section
                .strip_prefix(b"#")?
                .strip_prefix(name.as_bytes())?
                .strip_prefix(b"\n")?;
            if checksum(bytes)
                != (
                    u16::from_str_radix(a, 16).ok()?,
                    u16::from_str_radix(b, 16).ok()?,
                )
            {
                return None;
            }
            let side = if name == "THMB_IMG_MAIN" {
                256
            } else if let Some(id) = name.strip_prefix("THMB_IMG_VMCS_") {
                id.strip_suffix("_0")?.parse::<i32>().ok()?;
                300
            } else {
                continue;
            };
            if !names.insert(name)
                || names.len() > 17
                || rev != revision
                || bytes.len() > 512 * 1024
            {
                return None;
            }
            let size = hex(expanded)?;
            let bytes = match (revision, name, kind, mode) {
                (_, _, "11", "-1") if size == bytes.len() => Cow::Borrowed(bytes),
                ("1934", "THMB_IMG_MAIN", "12", "1") => {
                    Cow::Owned(super::compress::expand(bytes, size)?)
                }
                _ => return None,
            };
            if !bytes.starts_with(b"\xff\xd8\xff\xe0\0\x10JFIF\0") || !bytes.ends_with(b"\xff\xd9")
            {
                return None;
            }
            if side == 256 {
                main = Some((bytes, side));
            } else {
                views.push((bytes, side));
            }
        }
    }
    if cursor != toc {
        return None;
    }
    views.insert(0, main?);
    Some(views)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STUB: &[u8; 14] = b"\xff\xd8\xff\xe0\0\x10JFIF\0?\xff\xd9";

    fn fixture(extra: &str) -> Vec<u8> {
        part(extra, "2149", "10.0")
    }

    fn part(extra: &str, revision: &str, version: &str) -> Vec<u8> {
        let mut main = *STUB;
        let mut other = main;
        main[11] = 2;
        other[11] = 1;
        indexed_part(extra, revision, version, &main, &other)
    }

    fn indexed_part(
        extra: &str,
        revision: &str,
        version: &str,
        main: &[u8],
        other: &[u8],
    ) -> Vec<u8> {
        with_encoding(extra, revision, version, main, other, "11 -1", main.len())
    }

    fn with_encoding(
        extra: &str,
        revision: &str,
        version: &str,
        main: &[u8],
        other: &[u8],
        encoding: &str,
        expanded: usize,
    ) -> Vec<u8> {
        let line = |s: &str| format!("{s:#<80}\n");
        let header = format!(
            "#UGC:2 PART {revision} 1860 800 1 1 15 4100 2023294 00000000\n#-END_OF_UGC_HEADER\n"
        );
        let banner = format!("#Creo  TM  {version}  test\n");
        let mut sections = Vec::new();
        let mut entry = |name: &str, jpeg: &[u8], kind: &str, length: usize| {
            let start = banner.len() + 3 * 81 + sections.len();
            let (a, b) = checksum(jpeg);
            let label = format!("#{name}\n");
            let size = label.len() + jpeg.len();
            sections.extend_from_slice(label.as_bytes());
            sections.extend_from_slice(jpeg);
            sections.extend_from_slice(b"#\n");
            line(&format!(
                "{name} {start:x} {size:x} {length:x} {revision} {kind} {a:x} {b:x}"
            ))
        };
        let first = entry(extra, other, "11 -1", other.len());
        let second = entry("THMB_IMG_MAIN", main, encoding, expanded);
        let toc = banner.len() + 3 * 81 + sections.len();
        let mut file = header
            .replace("00000000", &format!("{:08x}", header.len()))
            .into_bytes();
        for item in [
            banner.as_str(),
            &line("#UGC_TOC 2 2 81 17"),
            &first,
            &line(&format!(
                "NEXT_TOC_ENTRY {toc:x} f3 0 {revision} 1 -1 0000 0000"
            )),
        ] {
            file.extend_from_slice(item.as_bytes());
        }
        file.extend(sections);
        for item in [
            &line("#UGC_TOC 2 2 81 17"),
            second.as_str(),
            &line(""),
            "#END_OF_UGC\n",
        ] {
            file.extend_from_slice(item.as_bytes());
        }
        file
    }

    #[test]
    fn creo_six_compressed_main_requires_the_exact_mode_length_and_stream() {
        // Literal nine-bit codes, least significant bit first.
        let mut stored = vec![0x1f, 0x9d, 0x10];
        let mut bits = 0u32;
        let mut len = 0;
        for &byte in STUB {
            bits |= u32::from(byte) << len;
            len += 9;
            while len >= 8 {
                stored.push(bits as u8);
                len -= 8;
                bits >>= 8;
            }
        }
        stored.push(bits as u8);
        let make = |bytes: &[u8], rev, version, mode, expanded: usize| {
            with_encoding(
                "THMB_IMG_ICON",
                rev,
                version,
                bytes,
                STUB,
                &format!("12 {mode}"),
                expanded,
            )
        };
        let part = |bytes: &[u8]| make(bytes, "1934", "6.0", "1", STUB.len());
        let data = part(&stored);
        let result = images(&data).unwrap();
        assert_eq!(&result[0].0[..], STUB);
        assert_eq!(result[0].1, 256);
        for wrong in [
            make(&stored, "2063", "9.0", "1", STUB.len()),
            make(&stored, "1934", "6.0", "2", STUB.len()),
            make(&stored, "1934", "6.0", "1", STUB.len() - 1),
            make(&stored, "1934", "6.0", "1", STUB.len() + 1),
            part(&stored[..stored.len() - 1]),
            part(&[&stored[..], &[0]].concat()),
        ] {
            assert!(images(&wrong).is_none());
        }
        for i in [0, 1, 2, stored.len() - 1] {
            let mut bad = stored.clone();
            bad[i] ^= 128;
            assert!(images(&part(&bad)).is_none());
        }
    }

    #[test]
    fn numbered_and_plain_part_jobs_require_the_whole_indexed_gallery() {
        use crate::{Loaded, cad_open::load};
        use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

        let jpeg = |side, rgb| {
            let mut data = Vec::new();
            JpegEncoder::new(&mut data)
                .encode_image(&RgbImage::from_pixel(side, side, Rgb(rgb)))
                .unwrap();
            data
        };
        let main = jpeg(256, [255, 0, 0]);
        let view = jpeg(300, [0, 0, 255]);
        let part = |other: &[u8]| indexed_part("THMB_IMG_VMCS_-123_0", "2063", "9.0", &main, other);
        let dir = tempfile::tempdir().unwrap();
        for name in ["bar.PrT.12", "bar.PrT"] {
            let path = dir.path().join(name);
            std::fs::write(&path, part(&view)).unwrap();
            let Loaded::Creo(pictures) = load(&path).unwrap() else {
                panic!("expected saved pictures for {name}");
            };
            let [first, second] = pictures.as_slice() else {
                panic!("expected the main picture and one view");
            };
            assert_eq!(first.size, [256, 256]);
            assert_eq!(second.size, [300, 300]);
            assert!(first.pixels[0].r() > 250);
            assert!(second.pixels[0].b() > 250);

            // Both directories and checksums are still valid. Neither a
            // wrong-size view nor an undecodable one permits a partial gallery.
            for bad in [main.as_slice(), STUB] {
                let bytes = part(bad);
                assert_eq!(images(&bytes).unwrap().len(), 2);
                std::fs::write(&path, bytes).unwrap();
                assert!(matches!(load(&path), Err(e) if e == "Invalid saved Creo picture."));
            }
        }
    }

    #[test]
    fn gallery_revision_requires_matching_banner_link_and_picture() {
        for (rev, version) in [
            ("1876", "4.0"),
            ("1934", "6.0"),
            ("2063", "9.0"),
            ("2149", "10.0"),
        ] {
            let data = part("THMB_IMG_VMCS_42_0", rev, version);
            assert_eq!(images(&data).unwrap().len(), 2);
            for other in ["4.0", "6.0", "9.0", "10.0"] {
                if version != other {
                    assert!(images(&part("THMB_IMG_ICON", rev, other)).is_none());
                }
            }
            for token in [
                format!("{rev} 1 -1"),
                format!("{rev} 11 -1"),
                "11 -1".to_owned(),
            ] {
                let mut bad = data.clone();
                let i = bad
                    .windows(token.len())
                    .rposition(|w| w == token.as_bytes())
                    .unwrap();
                bad[i] = b'0';
                assert!(images(&bad).is_none());
            }
        }
    }

    #[test]
    fn main_precedes_other_views_and_unrelated_jpegs_are_ignored() {
        let data = fixture("THMB_IMG_VMCS_-123_0");
        let views = images(&data).unwrap();
        assert_eq!(
            views
                .iter()
                .map(|(img, n)| (img[11], *n))
                .collect::<Vec<_>>(),
            [(2, 256), (1, 300)]
        );
        assert_eq!(images(&fixture("THMB_IMG_ICON")).unwrap().len(), 1);
        assert!(images(&fixture("THMB_IMG_MAIN")).is_none());
    }

    #[test]
    fn broken_chain_or_section_is_not_a_preview() {
        let data = fixture("THMB_IMG_VMCS_42_0");
        for end in 0..data.len() {
            assert!(images(&data[..end]).is_none());
        }
        for token in [
            "PART",
            "NEXT_TOC_ENTRY",
            "JFIF",
            "#THMB_IMG_MAIN",
            "END_OF_UGC",
        ] {
            let mut bad = data.clone();
            let i = bad
                .windows(token.len())
                .position(|w| w == token.as_bytes())
                .unwrap();
            bad[i] ^= 1;
            assert!(images(&bad).is_none());
        }
    }
}
