//! A snapshot of Structure → Parts, independent of filters or mesh visibility.
use super::tree::Tree;
use crate::loaders::LoadResult;

pub(crate) struct Inventory {
    configuration: String,
    stale: bool,
    groups: Vec<Group>,
}

struct Group {
    file: String,
    configuration: String,
    references: usize,
    hidden: usize,
    suppressed: usize,
    excluded: usize,
    virtual_parts: usize,
}

// CSV quoting handles delimiters, not spreadsheet formula interpretation.
fn text(value: &str) -> String {
    let first = value.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

impl Inventory {
    pub(super) fn snapshot(tree: &Tree) -> Self {
        let groups = tree
            .parts
            .iter()
            .map(|part| {
                let row = &tree.rows[part.copies[0]];
                let copies = part.copies.iter().map(|&i| &tree.rows[i]);
                Group {
                    file: text(&row.file),
                    configuration: text(&row.configuration),
                    references: part.copies.len(),
                    hidden: copies.clone().filter(|r| r.hidden).count(),
                    suppressed: part.suppressed,
                    excluded: copies.clone().filter(|r| r.excluded).count(),
                    virtual_parts: copies.filter(|r| r.virtual_part).count(),
                }
            })
            .collect();
        Self {
            configuration: text(&tree.configuration),
            stale: tree.stale,
            groups,
        }
    }

    pub(crate) fn csv(self) -> LoadResult<Vec<u8>> {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(Vec::new());
        writer
            .write_record([
                "Group",
                "Part file",
                "Part configuration",
                "Saved references",
                "Hidden",
                "Suppressed",
                "Direct BOM exclusions",
                "Virtual",
                "Assembly configuration",
                "Assembly needs update",
            ])
            .map_err(|e| e.to_string())?;
        for (i, group) in self.groups.into_iter().enumerate() {
            writer
                .serialize((
                    i + 1,
                    group.file,
                    group.configuration,
                    group.references,
                    group.hidden,
                    group.suppressed,
                    group.excluded,
                    group.virtual_parts,
                    &self.configuration,
                    self.stale,
                ))
                .map_err(|e| e.to_string())?;
        }
        writer.into_inner().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
impl Inventory {
    pub(crate) fn example() -> Self {
        Self {
            configuration: text("Main, left"),
            stale: false,
            groups: vec![Group {
                file: text("A, \"B\".SLDPRT"),
                configuration: text("=1"),
                references: 3,
                hidden: 2,
                suppressed: 1,
                excluded: 1,
                virtual_parts: 0,
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_parts_csv_quotes_labels_and_guards_formula_prefixes() {
        for value in ["=1", "  +1", "-2", "@x", "\u{feff} =1", "＝1"] {
            assert_eq!(text(value), format!("'{value}"));
        }
        let bytes = Inventory::example().csv().unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(&records[0][1], "A, \"B\".SLDPRT");
        assert_eq!(&records[0][2], "'=1");
        assert_eq!(&records[0][8], "Main, left");
    }
}
