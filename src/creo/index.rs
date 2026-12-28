//! Creo UGC v2: two linked directories with fixed-width ASCII records.
//! Return only explicitly indexed images, never search the binary for JPEGs.
use std::collections::HashSet;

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

pub(super) fn images(data: &[u8]) -> Option<Vec<(&[u8], u32)>> {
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
                || (rev, kind, mode) != (revision, "11", "-1")
                || hex(expanded)? != bytes.len()
                || bytes.len() > 512 * 1024
                || !bytes.starts_with(b"\xff\xd8\xff\xe0\0\x10JFIF\0")
                || !bytes.ends_with(b"\xff\xd9")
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

    fn fixture(extra: &str) -> Vec<u8> {
        part(extra, "2149", "10.0")
    }

    fn part(extra: &str, revision: &str, version: &str) -> Vec<u8> {
        let line = |s: &str| format!("{s:#<80}\n");
        let header = format!(
            "#UGC:2 PART {revision} 1860 800 1 1 15 4100 2023294 00000000\n#-END_OF_UGC_HEADER\n"
        );
        let banner = format!("#Creo  TM  {version}  test\n");
        let mut sections = Vec::new();
        let mut entry = |name: &str, marker: u8| {
            let start = banner.len() + 3 * 81 + sections.len();
            let mut jpeg = b"\xff\xd8\xff\xe0\0\x10JFIF\0?\xff\xd9".to_vec();
            jpeg[11] = marker;
            let (a, b) = checksum(&jpeg);
            let label = format!("#{name}\n");
            let size = label.len() + jpeg.len();
            sections.extend_from_slice(label.as_bytes());
            sections.extend_from_slice(&jpeg);
            sections.extend_from_slice(b"#\n");
            line(&format!(
                "{name} {start:x} {size:x} e {revision} 11 -1 {a:x} {b:x}"
            ))
        };
        let first = entry(extra, 1);
        let second = entry("THMB_IMG_MAIN", 2);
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
