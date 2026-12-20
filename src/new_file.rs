use std::path::{Component, Path, PathBuf};

use eframe::egui;

use crate::documents::{DocumentKind, write_document};

const FORMATS: &[(&str, &str)] = &[
    ("Plain text", "txt"),
    ("Markdown", "md"),
    ("JSON", "json"),
    ("INI", "ini"),
    ("CSV", "csv"),
    ("TSV", "tsv"),
    ("Python", "py"),
    ("C", "c"),
    ("C header", "h"),
    ("C++", "cpp"),
    ("C++ header", "hpp"),
    ("Rust", "rs"),
    ("Nix", "nix"),
];

pub struct NewFile {
    folder: PathBuf,
    name: String,
    default_ext: &'static str,
    error: Option<String>,
    first_frame: bool,
}

impl NewFile {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            name: String::new(),
            default_ext: "txt",
            error: None,
            first_frame: true,
        }
    }

    // None keeps the dialog open; Some(None) cancels it.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Option<PathBuf>> {
        let dialog = egui::Modal::new(egui::Id::new("new-file")).show(ctx, |ui| {
            ui.set_width(390.0);
            ui.heading("New File");
            ui.add(egui::Label::new(self.folder.to_string_lossy()).truncate())
                .on_hover_text(self.folder.to_string_lossy());
            ui.horizontal(|ui| {
                ui.label("Format");
                let typed = extension(&self.name);
                let selected = typed.as_deref().unwrap_or(self.default_ext);
                let label = FORMATS
                    .iter()
                    .find(|(_, ext)| *ext == selected)
                    .map_or_else(
                        || format!(".{selected}"),
                        |(name, ext)| format!("{name} (.{ext})"),
                    );
                egui::ComboBox::from_id_salt("new-file-format")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for &(label, ext) in FORMATS {
                            if ui
                                .selectable_label(selected == ext, format!("{label} (.{ext})"))
                                .clicked()
                            {
                                self.default_ext = ext;
                                if let Some((stem, _)) = self.name.rsplit_once('.')
                                    && !stem.is_empty()
                                {
                                    self.name = format!("{stem}.{ext}");
                                }
                                self.error = None;
                            }
                        }
                    });
            });
            let input = ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .hint_text("File name, e.g. notes.txt")
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut self.first_frame) {
                input.request_focus();
            }
            if input.changed() {
                self.error = None;
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                let create = ui
                    .add_enabled(!self.name.trim().is_empty(), egui::Button::new("Create"))
                    .clicked()
                    || (input.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter)));
                (create, ui.button("Cancel").clicked())
            })
            .inner
        });
        if dialog.inner.1 || dialog.should_close() {
            return Some(None);
        }
        if dialog.inner.0 {
            match create(&self.folder, &self.name, self.default_ext) {
                Ok(path) => return Some(Some(path)),
                Err(error) => self.error = Some(error),
            }
        }
        None
    }
}

fn extension(name: &str) -> Option<String> {
    Path::new(name.trim())
        .extension()?
        .to_str()
        .map(str::to_ascii_lowercase)
}

fn create(folder: &Path, name: &str, default_ext: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.contains(['/', '\\'])
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err("Enter a file name, not a path.".into());
    }
    let ext = extension(name);
    let kind = DocumentKind::from_extension(ext.as_deref().unwrap_or(default_ext))
        .ok_or("Choose a supported editable format.")?;
    let file = if ext.is_some() {
        name.to_owned()
    } else {
        format!("{name}.{default_ext}")
    };
    let path = folder.join(file);
    let starter = if kind == DocumentKind::Json {
        b"{}\n".as_slice()
    } else {
        b""
    };
    write_document(&path, starter, None)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, kind};

    #[test]
    fn new_files_use_selected_or_typed_extensions_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let blank = create(dir.path(), "notes", "md").unwrap();
        assert_eq!(blank, dir.path().join("notes.md"));
        let json = create(dir.path(), "settings.JSON", "txt").unwrap();
        assert_eq!(std::fs::read(&json).unwrap(), b"{}\n");
        let ini = create(dir.path(), "settings", "ini").unwrap();
        assert_eq!(ini, dir.path().join("settings.ini"));
        assert!(std::fs::read(&ini).unwrap().is_empty());
        let typed = create(dir.path(), "display.INI", "txt").unwrap();
        assert!(matches!(
            kind(&typed),
            Some(Kind::Document(DocumentKind::Ini))
        ));
        std::fs::write(&blank, b"keep").unwrap();
        assert!(create(dir.path(), "notes.md", "txt").is_err());
        assert_eq!(std::fs::read(&blank).unwrap(), b"keep");
        for name in ["", "..", "../outside", "nested/sub", "report.pdf", "empty."] {
            assert!(create(dir.path(), name, "txt").is_err(), "{name}");
        }
        let nix = create(dir.path(), "flake.nix", "txt").unwrap();
        assert!(matches!(
            kind(&nix),
            Some(Kind::Document(DocumentKind::Nix))
        ));
    }
}
