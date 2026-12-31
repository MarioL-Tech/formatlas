//! Saved Structure snapshots, independent of filters or mesh visibility.
use super::tree::{References, Row, Tree};
use crate::{export::csv_text as text, loaders::LoadResult};

pub(crate) struct Occurrences {
    configuration: String,
    stale: bool,
    rows: Vec<Row>,
    groups: Vec<Option<usize>>,
}

impl Occurrences {
    pub(super) fn snapshot(tree: &Tree) -> Self {
        // Join to the Parts export by expanded row, never by label.
        let mut groups = vec![None; tree.rows.len()];
        for (i, part) in tree.parts.iter().enumerate() {
            for &copy in &part.copies {
                groups[copy] = Some(i + 1);
            }
        }
        Self {
            configuration: text(&tree.configuration),
            stale: tree.stale,
            rows: tree.rows.clone(),
            groups,
        }
    }

    pub(crate) fn csv(self) -> LoadResult<Vec<u8>> {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(Vec::new());
        writer
            .write_record([
                "Row",
                "Parent row",
                "Type",
                "Occurrence",
                "File",
                "Configuration",
                "Saved parts group",
                "Hidden",
                "Suppressed",
                "Direct BOM exclusion",
                "Virtual",
                "Flexible",
                "Assembly configuration",
                "Assembly needs update",
                "Hidden by row",
                "Suppressed by row",
            ])
            .map_err(|e| e.to_string())?;
        for (i, row) in self.rows.iter().enumerate() {
            let (hidden, suppressed) = super::tree::flag_sources(&self.rows, i);
            writer
                .serialize((
                    i + 1,
                    row.parent.map(|p| p + 1),
                    if row.assembly { "Assembly" } else { "Part" },
                    text(&row.name),
                    text(&row.file),
                    text(&row.configuration),
                    self.groups[i],
                    row.hidden,
                    row.suppressed,
                    row.excluded,
                    row.virtual_part,
                    row.flexible,
                    &self.configuration,
                    self.stale,
                    hidden.map(|source| source + 1),
                    suppressed.map(|source| source + 1),
                ))
                .map_err(|e| e.to_string())?;
        }
        writer.into_inner().map_err(|e| e.to_string())
    }
}

pub(crate) struct Inventory {
    configuration: String,
    stale: bool,
    groups: Vec<Group>,
}

struct Group {
    file: String,
    configuration: String,
    references: References,
    excluded: usize,
    virtual_parts: usize,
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
                    references: part.references,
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
                "Hidden and suppressed",
                "Neither hidden nor suppressed",
            ])
            .map_err(|e| e.to_string())?;
        for (i, group) in self.groups.into_iter().enumerate() {
            writer
                .serialize((
                    i + 1,
                    group.file,
                    group.configuration,
                    group.references.total,
                    group.references.hidden,
                    group.references.suppressed,
                    group.excluded,
                    group.virtual_parts,
                    &self.configuration,
                    self.stale,
                    group.references.both,
                    group.references.neither(),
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
                references: References {
                    total: 3,
                    hidden: 2,
                    suppressed: 1,
                    both: 1,
                },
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
