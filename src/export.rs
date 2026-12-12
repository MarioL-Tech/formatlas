use std::path::{Path, PathBuf};

use eframe::egui;

use crate::{
    documents::write_document,
    loaders::{self, Job, LoadResult},
};

pub enum ExportTarget {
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
        }
    }

    fn description(&self) -> String {
        match self {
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
