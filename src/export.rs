use std::path::{Path, PathBuf};

use eframe::egui;

use crate::{
    documents::write_document,
    loaders::{self, Job, LoadResult},
};

mod components;
pub(crate) use components::Inventory;

// CSV quoting handles delimiters, not spreadsheet formula interpretation.
pub(crate) fn csv_text(value: &str) -> String {
    let first = value.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

pub enum ExportTarget {
    Components(Inventory),
    SavedParts(crate::sldasm::Inventory),
    SavedTree(crate::sldasm::Occurrences),
    PdfPage(usize),
    AnnotatedPdf(usize, Vec<crate::ink::Stroke>),
    AnnotatedImage(Vec<crate::ink::Stroke>),
    DxfModelSpace,
}

impl ExportTarget {
    fn extension(&self) -> &'static str {
        match self {
            Self::PdfPage(_) | Self::AnnotatedPdf(..) | Self::AnnotatedImage(_) => "png",
            Self::DxfModelSpace => "svg",
            Self::SavedParts(_) | Self::SavedTree(_) | Self::Components(_) => "csv",
        }
    }

    fn description(&self) -> String {
        match self {
            Self::Components(_) => "Export the loaded component tree as CSV, including hidden rows and current visibility. Not a manufacturing BOM.".into(),
            Self::SavedTree(_) => concat!(
                "Export every saved occurrence and its parent as CSV. Includes hidden and ",
                "suppressed references, not current 3D visibility or manufacturing quantities."
            ).into(),
            Self::SavedParts(_) => concat!(
                "Export all saved part references as CSV, including hidden, ",
                "suppressed and excluded copies. Not a manufacturing BOM."
            )
            .into(),
            Self::PdfPage(page) => {
                format!("Render page {page} as a PNG, up to 1800 pixels per side.")
            }
            Self::AnnotatedPdf(page, _) => {
                format!("Export page {page} and its drawing as one PNG.")
            }
            Self::AnnotatedImage(_) => {
                "Export the image preview and its drawing as one PNG.".into()
            }
            Self::DxfModelSpace => {
                "Export the model-space preview as SVG, not editable CAD.".into()
            }
        }
    }

    fn suggested_name(&self, source: &Path) -> String {
        let stem = source
            .file_stem()
            .unwrap_or(source.as_os_str())
            .to_string_lossy();
        match self {
            Self::PdfPage(page) => format!("{stem}-page-{page}.png"),
            Self::AnnotatedPdf(page, _) => format!("{stem}-page-{page}-marked.png"),
            Self::AnnotatedImage(_) => format!("{stem}-marked.png"),
            Self::DxfModelSpace => format!("{stem}.svg"),
            Self::SavedParts(_) => format!("{stem}-saved-parts.csv"),
            Self::SavedTree(_) => format!("{stem}-saved-tree.csv"),
            Self::Components(_) => format!("{stem}-components.csv"),
        }
    }

    fn write(self, source: &Path, target: &Path) -> LoadResult<()> {
        let extension = target
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        if !extension.eq_ignore_ascii_case(self.extension()) {
            return Err(format!("Choose a .{} destination.", self.extension()));
        }
        let output = match self {
            Self::PdfPage(page) => loaders::pdf_png(source, page)?,
            Self::AnnotatedPdf(page, ink) => {
                crate::ink::flatten(loaders::pdf_page(source, page)?, &ink)?
            }
            Self::AnnotatedImage(ink) => {
                let (image, _) = if source
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
                {
                    loaders::svg(source)?
                } else {
                    loaders::image(source)?
                };
                crate::ink::flatten(image, &ink)?
            }
            Self::DxfModelSpace => loaders::dxf_svg(source)?,
            Self::SavedParts(inventory) => inventory.csv()?,
            Self::SavedTree(tree) => tree.csv()?,
            Self::Components(inventory) => inventory.csv()?,
        };
        if output.is_empty() {
            return Err("The converter returned no output.".into());
        }
        write_document(target, &output, None)
    }
}

#[derive(Default)]
pub struct Export {
    draft: Option<(ExportTarget, String)>,
    focus_draft: bool,
    pending: Option<Job<PathBuf>>,
    status: Option<LoadResult<PathBuf>>,
}

impl Export {
    pub fn available(&self) -> bool {
        self.pending.is_none() && self.draft.is_none()
    }

    pub fn request(&mut self, source: &Path, target: ExportTarget) {
        if self.available() {
            let filename = target.suggested_name(source);
            self.draft = Some((target, filename));
            self.focus_draft = true;
            self.status = None;
        }
    }

    pub fn show_dialog(&mut self, ui: &mut egui::Ui, source: &Path) {
        if let Some(result) = self.pending.as_ref().and_then(Job::poll) {
            self.status = Some(result);
            self.pending = None;
        }
        if let Some((target, mut filename)) = self.draft.take() {
            let focus = std::mem::take(&mut self.focus_draft);
            let modal = egui::Modal::new(ui.id().with("export-file")).show(ui.ctx(), |ui| {
                ui.heading("Export As");
                ui.label(target.description());
                ui.label(
                    "Use a new filename or an absolute path. Existing files are not replaced.",
                );
                let field = ui.add(egui::TextEdit::singleline(&mut filename).desired_width(300.0));
                if focus {
                    field.request_focus();
                }
                ui.horizontal(|ui| {
                    (
                        ui.button("Export").clicked()
                            || (field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))),
                        ui.button("Cancel").clicked(),
                    )
                })
                .inner
            });
            let (confirmed, cancelled) = modal.inner;
            if confirmed {
                let source = source.to_owned();
                let output = source
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join(filename.trim());
                self.pending = Some(Job::spawn(ui.ctx(), move || {
                    target.write(&source, &output)?;
                    Ok(output)
                }));
            } else if !cancelled && !modal.should_close() {
                self.draft = Some((target, filename));
            }
        }
    }

    pub fn feedback(&self, ui: &mut egui::Ui) {
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Exporting…");
            });
        }
        match &self.status {
            Some(Ok(path)) => {
                ui.label(format!("Exported to {}", path.display()));
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_export_guards_labels_after_removing_directories() {
        let rows = [
            (0, "Root", 0..6),
            (1, r#"C:\Folder\=1 / /tmp/A, "B""#, 0..3),
            (1, "/dir/＠x", 3..6),
        ]
        .map(|(depth, name, indices)| crate::step::Component {
            depth,
            name: name.into(),
            indices,
        });
        let bytes = Inventory::from_rows(&rows, &Default::default())
            .csv()
            .unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(&records[1][3], "'=1 / A, \"B\"");
        assert_eq!(&records[2][3], "'＠x");
    }

    #[test]
    fn name_counts_use_loaded_leaf_names_before_csv_redaction() {
        let rows = [
            (0, "/a/=Bolt", 0..21),
            (1, "/a/=Bolt", 0..3),
            (1, "/b/=Bolt", 3..6),
            (1, "/a/=bolt", 6..9),
            (1, "/a/=Bolt ", 9..12),
            (1, "/a/=Bolt", 12..21),
        ]
        .map(|(depth, name, indices)| crate::step::Component {
            depth,
            name: name.into(),
            indices,
        });
        let bytes = Inventory::from_rows(&rows, &[1, 2].into_iter().collect())
            .csv()
            .unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        let expected = [
            ["", "", "", "", ""],
            ["2", "2", "1", "4", "3"],
            ["3", "1", "0", "1", "0"],
            ["4", "1", "1", "1", "1"],
            ["5", "1", "1", "1", "1"],
            ["2", "2", "1", "4", "3"],
        ];
        assert_eq!(records.len(), expected.len());
        for (i, row) in records.iter().enumerate() {
            assert_eq!(&row[3], if i == 3 { "'=bolt" } else { "'=Bolt" });
            assert_eq!(row.iter().skip(8).take(5).collect::<Vec<_>>(), expected[i]);
            assert_eq!(row.iter().skip(13).collect::<Vec<_>>(), ["", ""]);
        }
    }

    #[test]
    fn component_colors_follow_indexed_triangles_even_on_hidden_copies() {
        let mut bytes = b"formatlas-mesh-v4\n10 12 detail mm 1\n".to_vec();
        bytes.extend([0; 12 * 24]);
        // Two black triangles reuse the same slots. The last three
        // vertices carry an unused color and belong to no triangle.
        for start in [3u32, 6, 3, 0, 3, 6, 6, 0, 3, 6] {
            for i in start..start + 3 {
                bytes.extend(i.to_le_bytes());
            }
        }
        bytes.extend(b"formatlas-colors-v1\n");
        for rgba in [[12, 34, 56, 255], [0, 0, 0, 255], [0; 4], [255; 4]] {
            bytes.extend(rgba.repeat(3));
        }
        bytes.extend(b"formatlas-components-v1\n0\t0\tRoot\n1\t0\tPair\n2\t3\tPin\n2\t1\tPin\n1\t1\tPin\n1\t2\tPin\n1\t3\tPin\n");
        let mesh = crate::step::decode(&bytes).unwrap();
        let bytes = Inventory::snapshot(&mesh, &[2].into_iter().collect())
            .csv()
            .unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(&records[2][5], "0");
        assert_eq!(
            reader
                .headers()
                .unwrap()
                .iter()
                .skip(13)
                .collect::<Vec<_>>(),
            ["Styled display triangles", "Display sRGB"]
        );
        assert_eq!(records.len(), 7);
        for (row, expected) in records.iter().zip([
            ["", ""],
            ["", ""],
            ["2", "#000000"],
            ["1", "#0C2238"],
            ["1", "#000000"],
            ["0", ""],
            ["2", "Mixed"],
        ]) {
            assert_eq!(row.iter().skip(13).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn visible_triangles_follow_leaf_sizes_not_component_counts() {
        let rows =
            [(0, 0..30), (1, 0..27), (2, 0..6), (2, 6..27), (1, 27..30)].map(|(depth, indices)| {
                crate::step::Component {
                    depth,
                    name: "Copy".into(),
                    indices,
                }
            });
        for (hidden, expected) in [
            (vec![], [10, 9, 2, 7, 1]),
            (vec![2], [8, 7, 0, 7, 1]),
            (vec![3], [3, 2, 2, 0, 1]),
            (vec![2, 3, 4], [0; 5]),
        ] {
            let bytes = Inventory::from_rows(&rows, &hidden.into_iter().collect())
                .csv()
                .unwrap();
            let mut reader = csv::Reader::from_reader(&bytes[..]);
            let counts: Vec<_> = reader
                .records()
                .map(|r| r.unwrap()[7].parse::<usize>().unwrap())
                .collect();
            assert_eq!(counts, expected);
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn freecad_csv_uses_loaded_labels_instead_of_brep_slot_numbers() {
        let path = Path::new("tests/fixtures/placements.FCStd");
        let model = crate::step::open(path, crate::step::Format::FreeCad).unwrap();
        let bytes = Inventory::snapshot(&model, &[2].into_iter().collect())
            .csv()
            .unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let records = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(records.len(), 4);
        assert_eq!(&records[0][5], "2");
        assert_eq!(&records[1][3], "Block");
        assert_eq!(&records[2][3], "Parent / Child");
        assert_eq!(&records[2][5], "0");
        assert_eq!(&records[3][3], "Copy");
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn exports_nested_occurrences_with_original_row_ids_and_snapshot_visibility() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Assembly.step");
        let original = include_bytes!("../tests/fixtures/nested.step");
        std::fs::write(&source, original).unwrap();
        let bytes = loaders::run("formatlas-step-mesh", &[], &source).unwrap();
        let mesh = crate::step::decode(&bytes).unwrap();
        let mut hidden = [3, 5, 6].into_iter().collect();
        let export = ExportTarget::Components(Inventory::snapshot(&mesh, &hidden));
        hidden.clear();
        let name = export.suggested_name(&source);
        assert_eq!(name, "Assembly-components.csv");
        let dest = dir.path().join(name);
        export.write(&source, &dest).unwrap();
        let expected = concat!(
            "Row,Parent row,Type,Label,Components,Visible components,Display triangles,Visible display triangles,",
            "First same-name row,Same-name components,Visible same-name components,",
            "Same-name display triangles,Visible same-name display triangles,Styled display triangles,Display sRGB\r\n",
            "1,,Group,Frame,4,1,48,12,,,,,,,\r\n",
            "2,1,Group,Left / Pair,2,1,24,12,,,,,,,\r\n",
            "3,2,Component,Long / Block,1,1,12,12,3,2,1,24,12,,\r\n",
            "4,2,Component,Turned / Block,1,0,12,0,4,2,0,24,0,,\r\n",
            "5,1,Group,Right / Pair,2,0,24,0,,,,,,,\r\n",
            "6,5,Component,Long / Block,1,0,12,0,3,2,1,24,12,,\r\n",
            "7,5,Component,Turned / Block,1,0,12,0,4,2,0,24,0,,\r\n",
        );
        for path in [&dest, &dir.path().join("wrong.txt")] {
            let all = ExportTarget::Components(Inventory::snapshot(&mesh, &hidden));
            assert!(all.write(&source, path).is_err());
        }
        assert_eq!(std::fs::read_to_string(dest).unwrap(), expected);
        assert_eq!(std::fs::read(source).unwrap(), original);
    }

    #[test]
    fn saved_parts_csv_requires_a_new_csv_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Demo.SLDASM");
        std::fs::write(&source, b"unchanged").unwrap();
        let export = || ExportTarget::SavedParts(crate::sldasm::Inventory::example());
        let name = export().suggested_name(&source);
        assert_eq!(name, "Demo-saved-parts.csv");
        let target = dir.path().join(name);
        assert!(
            export()
                .write(&source, &dir.path().join("wrong.txt"))
                .is_err()
        );
        export().write(&source, &target).unwrap();
        assert_eq!(
            std::fs::read(&target).unwrap(),
            crate::sldasm::Inventory::example().csv().unwrap()
        );
        std::fs::write(&target, b"edited").unwrap();
        assert!(export().write(&source, &target).is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"edited");
        assert_eq!(std::fs::read(source).unwrap(), b"unchanged");
    }

    #[test]
    #[ignore = "requires Poppler and the ezdxf helper on PATH"]
    fn exports_valid_png_and_svg_without_replacing_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = std::fs::canonicalize("tests/fixtures/two-pages.pdf").unwrap();
        let original = std::fs::read(&pdf).unwrap();
        let png = dir.path().join("page.png");
        ExportTarget::PdfPage(2).write(&pdf, &png).unwrap();
        let (image, _) = loaders::image(&png).unwrap();
        assert_eq!(image.size.iter().max(), Some(&1800));
        let result = std::fs::read(&png).unwrap();
        assert!(ExportTarget::PdfPage(1).write(&pdf, &png).is_err());
        assert_eq!(std::fs::read(&png).unwrap(), result);
        assert_eq!(std::fs::read(&pdf).unwrap(), original);

        let dxf = std::fs::canonicalize("tests/fixtures/drawing.dxf").unwrap();
        let svg = dir.path().join("drawing.svg");
        ExportTarget::DxfModelSpace.write(&dxf, &svg).unwrap();
        let (image, _) = loaders::svg(&svg).unwrap();
        assert!(image.pixels.contains(&egui::Color32::WHITE));
    }
}
