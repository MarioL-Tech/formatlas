use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use eframe::egui::{self, RichText};
use egui_extras::syntax_highlighting::{CodeTheme, SyntectSettings, highlight_with};
use serde_json::Value;

use crate::{
    document_bar,
    loaders::{LoadResult, read_bounded},
};

const TEXT_LIMIT: u64 = 4 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;
const MAX_COLUMNS: usize = 128;
const MAX_CELLS: usize = 100_000;
const TEXT_MARGIN: egui::Margin = egui::Margin {
    left: 16,
    right: 12,
    top: 8,
    bottom: 8,
};

pub fn text_preview_frame() -> egui::Frame {
    egui::Frame::new().inner_margin(TEXT_MARGIN)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Text,
    Markdown,
    Python,
    C,
    Cpp,
    Rust,
    Nix,
    Ini,
    Json,
    Csv,
    Tsv,
}

impl DocumentKind {
    pub fn from_extension(extension: &str) -> Option<Self> {
        Some(match extension {
            "txt" => Self::Text,
            "md" | "markdown" => Self::Markdown,
            "py" => Self::Python,
            "c" | "h" => Self::C,
            "cpp" | "hpp" | "cc" | "hh" | "cxx" | "hxx" | "c++" | "h++" => Self::Cpp,
            "rs" => Self::Rust,
            "nix" => Self::Nix,
            "ini" => Self::Ini,
            "json" => Self::Json,
            "csv" => Self::Csv,
            "tsv" => Self::Tsv,
            _ => return None,
        })
    }

    fn syntax(self) -> Option<&'static str> {
        match self {
            Self::Markdown => Some("Markdown"),
            Self::Python => Some("Python"),
            Self::C => Some("C"),
            Self::Cpp => Some("C++"),
            Self::Rust => Some("Rust"),
            Self::Nix => Some("Nix"),
            Self::Ini => Some("INI"),
            Self::Json => Some("JSON"),
            _ => None,
        }
    }

    fn delimiter(self) -> u8 {
        if self == Self::Tsv { b'\t' } else { b',' }
    }
}

enum Body {
    Source(String),
    Table(Table),
}

struct Table {
    rows: Vec<Vec<String>>,
    dirty: bool,
    crlf: bool,
}

impl Table {
    fn read(source: &str, delimiter: u8) -> LoadResult<Self> {
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(delimiter)
            .from_reader(source.as_bytes());
        let mut rows = Vec::new();
        let mut columns = 0;
        for row in reader.records() {
            let row = row.map_err(|error| error.to_string())?;
            columns = columns.max(row.len());
            if rows.len() >= MAX_ROWS
                || columns > MAX_COLUMNS
                || (rows.len() + 1) * columns > MAX_CELLS
            {
                return Err("This table exceeds the editor's size limit.".into());
            }
            rows.push(row.iter().map(str::to_owned).collect());
        }
        Ok(Self {
            rows,
            dirty: false,
            crlf: source.contains("\r\n"),
        })
    }

    fn serialize(&self, delimiter: u8) -> LoadResult<Vec<u8>> {
        let end = if self.crlf {
            csv::Terminator::CRLF
        } else {
            csv::Terminator::Any(b'\n')
        };
        let mut writer = csv::WriterBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(delimiter)
            .terminator(end)
            .from_writer(Vec::new());
        for row in &self.rows {
            writer
                .write_record(row)
                .map_err(|error| error.to_string())?;
        }
        writer.into_inner().map_err(|error| error.to_string())
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        ui.horizontal(|ui| {
            let can_add =
                self.rows.len() < MAX_ROWS && (self.rows.len() + 1) * columns <= MAX_CELLS;
            if ui
                .add_enabled(can_add, egui::Button::new("Add row"))
                .clicked()
            {
                self.rows.push(vec![String::new(); columns]);
                self.dirty = true;
            }
            ui.label(format!("{} rows", self.rows.len()));
        });
        let height = ui.spacing().interact_size.y + 6.0;
        let mut remove = None;
        egui::ScrollArea::both().auto_shrink(false).show_rows(
            ui,
            height,
            self.rows.len(),
            |ui, range| {
                for index in range {
                    let row = &mut self.rows[index];
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text("Remove this row")
                                .clicked()
                            {
                                remove = Some(index);
                            }
                            ui.add_sized([34.0, height], egui::Label::new((index + 1).to_string()));
                            for column in 0..columns {
                                ui.push_id(column, |ui| {
                                    if let Some(cell) = row.get_mut(column) {
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(cell)
                                                    .desired_width(124.0),
                                            )
                                            .changed()
                                        {
                                            self.dirty = true;
                                        }
                                    } else {
                                        let mut cell = String::new();
                                        if ui
                                            .add(
                                                egui::TextEdit::singleline(&mut cell)
                                                    .desired_width(124.0),
                                            )
                                            .changed()
                                        {
                                            row.resize(column, String::new());
                                            row.push(cell);
                                            self.dirty = true;
                                        }
                                    }
                                });
                            }
                        });
                    });
                }
            },
        );
        if let Some(index) = remove {
            self.rows.remove(index);
            self.dirty = true;
        }
    }
}

enum Preview {
    Markdown,
    Json(Result<Value, String>),
}

pub struct Document {
    kind: DocumentKind,
    original: Vec<u8>,
    bom: bool,
    body: Body,
    preview: Option<Preview>,
    cache: Option<egui_commonmark::CommonMarkCache>,
    wrap: bool,
    save_as: Option<String>,
    focus_save_as: bool,
    status: Option<Result<String, String>>,
}

impl Document {
    pub fn open(path: &Path, kind: DocumentKind) -> LoadResult<Self> {
        let original = read_bounded(path, TEXT_LIMIT)?;
        let text =
            std::str::from_utf8(&original).map_err(|_| "Only UTF-8 documents are supported.")?;
        let (source, bom) = text
            .strip_prefix('\u{feff}')
            .map_or((text, false), |text| (text, true));
        let body = if matches!(kind, DocumentKind::Csv | DocumentKind::Tsv) {
            Body::Table(Table::read(source, kind.delimiter())?)
        } else {
            Body::Source(source.to_owned())
        };
        Ok(Self {
            kind,
            original,
            bom,
            body,
            preview: None,
            cache: None,
            wrap: true,
            save_as: None,
            focus_save_as: false,
            status: None,
        })
    }

    pub fn dirty(&self) -> bool {
        match &self.body {
            Body::Source(source) => {
                source.as_bytes() != &self.original[if self.bom { 3 } else { 0 }..]
            }
            Body::Table(table) => table.dirty,
        }
    }

    fn encoded(&self) -> LoadResult<Vec<u8>> {
        if !self.dirty() {
            if self.kind == DocumentKind::Json {
                // Still validate Save As, even if the invalid source hasn't changed.
                serde_json::from_slice::<Value>(&self.original[if self.bom { 3 } else { 0 }..])
                    .map_err(|error| format!("Invalid JSON: {error}"))?;
            }
            return Ok(self.original.clone());
        }
        let mut bytes = if self.bom {
            vec![0xEF, 0xBB, 0xBF]
        } else {
            Vec::new()
        };
        match &self.body {
            Body::Source(source) => {
                if self.kind == DocumentKind::Json {
                    serde_json::from_str::<Value>(source)
                        .map_err(|error| format!("Invalid JSON: {error}"))?;
                }
                bytes.extend_from_slice(source.as_bytes());
            }
            Body::Table(table) => bytes.extend(table.serialize(self.kind.delimiter())?),
        }
        if bytes.len() as u64 > TEXT_LIMIT {
            return Err("Result exceeds the editor's 4 MiB limit.".into());
        }
        Ok(bytes)
    }

    fn save(&mut self, path: &Path, as_copy: bool) -> LoadResult<()> {
        let data = self.encoded()?;
        write_document(path, &data, (!as_copy).then_some(self.original.as_slice()))?;
        self.original = data;
        if let Body::Table(table) = &mut self.body {
            table.dirty = false;
        }
        Ok(())
    }

    fn save_copy(&mut self, current: &mut PathBuf, entered: &str) -> LoadResult<()> {
        if entered.trim().is_empty() {
            return Err("Enter a new filename.".into());
        }
        let path = current
            .parent()
            .ok_or("Missing destination folder.")?
            .join(entered.trim());
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        if DocumentKind::from_extension(&extension.to_ascii_lowercase()) != Some(self.kind) {
            return Err("Use the same file format for Save As.".into());
        }
        let directory = path
            .parent()
            .ok_or("Missing destination folder.")?
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let path = directory.join(path.file_name().ok_or("Missing filename.")?);
        self.save(&path, true)?;
        *current = path;
        Ok(())
    }

    pub fn save_current(&mut self, path: &Path) {
        if self.dirty() {
            self.status = Some(self.save(path, false).map(|()| "Saved.".into()));
        }
    }

    pub fn request_save_as(&mut self) {
        self.save_as = Some(String::new());
        self.focus_save_as = true;
        self.status = None;
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, path: &mut PathBuf) {
        document_bar(ui, path, |ui| {
            if matches!(self.body, Body::Source(_)) {
                ui.checkbox(&mut self.wrap, "Wrap");
            }
            if matches!(self.kind, DocumentKind::Json | DocumentKind::Markdown) {
                let toggle = if self.preview.is_some() {
                    "Source"
                } else if self.kind == DocumentKind::Json {
                    "Tree"
                } else {
                    "Preview"
                };
                if ui.button(toggle).clicked() {
                    self.preview = if self.preview.is_some() {
                        None
                    } else if self.kind == DocumentKind::Markdown {
                        Some(Preview::Markdown)
                    } else if let Body::Source(source) = &self.body {
                        Some(Preview::Json(
                            serde_json::from_str(source).map_err(|error| error.to_string()),
                        ))
                    } else {
                        None
                    };
                }
            }
        });
        if let Some(mut entered) = self.save_as.take() {
            let focus = std::mem::take(&mut self.focus_save_as);
            let modal = egui::Modal::new(ui.id().with("save-as")).show(ui.ctx(), |ui| {
                ui.heading("Save As");
                ui.label(
                    "Use a new filename or an absolute path. Existing files are not replaced.",
                );
                let field = ui.add(
                    egui::TextEdit::singleline(&mut entered)
                        .desired_width(300.0)
                        .hint_text("New filename"),
                );
                if focus {
                    field.request_focus();
                }
                if let Some(Err(error)) = &self.status {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    (
                        ui.button("Save copy").clicked()
                            || (field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))),
                        ui.button("Cancel").clicked(),
                    )
                })
                .inner
            });
            let (confirmed, cancelled) = modal.inner;
            if confirmed {
                match self.save_copy(path, &entered) {
                    Ok(()) => self.status = Some(Ok("Saved a copy.".into())),
                    Err(error) => {
                        self.status = Some(Err(error));
                        self.save_as = Some(entered);
                    }
                }
            } else if !cancelled && !modal.should_close() {
                self.save_as = Some(entered);
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(status) = &self.status {
            match status {
                Ok(text) => {
                    ui.label(RichText::new(text).weak());
                }
                Err(text) => {
                    ui.colored_label(ui.visuals().error_fg_color, text);
                }
            }
        }
        match (&mut self.body, &self.preview) {
            (Body::Table(table), _) => table.show(ui),
            (Body::Source(source), Some(Preview::Markdown)) => {
                egui::ScrollArea::vertical()
                    .id_salt("markdown")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        text_preview_frame().show(ui, |ui| {
                            egui_commonmark::CommonMarkViewer::new().show(
                                ui,
                                self.cache.get_or_insert_with(Default::default),
                                source,
                            );
                        });
                    });
            }
            (_, Some(Preview::Json(Ok(value)))) => {
                egui::ScrollArea::both()
                    .id_salt("json-tree")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        text_preview_frame().show(ui, |ui| {
                            json_tree(ui, "Root", value, &mut 600);
                        });
                    });
            }
            (_, Some(Preview::Json(Err(error)))) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            (Body::Source(source), None) => {
                let wrap = self.wrap;
                let kind = self.kind;
                let editor_id = ui.make_persistent_id("source-editor");
                let scroll = if wrap {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                scroll.id_salt("source").auto_shrink(false).show(ui, |ui| {
                    let mut layout = |ui: &egui::Ui, source: &dyn egui::TextBuffer, width: f32| {
                        let width = if wrap { width } else { f32::INFINITY };
                        let mut job = source_layout(ui, kind, source.as_str());
                        job.wrap.max_width = width;
                        ui.fonts_mut(|fonts| fonts.layout_job(job))
                    };
                    let editor = egui::TextEdit::multiline(source)
                        .id(editor_id)
                        .code_editor()
                        .margin(TEXT_MARGIN)
                        .desired_width(f32::INFINITY)
                        .desired_rows(12)
                        .layouter(&mut layout);
                    if ui.add(editor).changed() {
                        self.status = None;
                    }
                });
            }
        }
    }
}

static SOURCE_HIGHLIGHT: LazyLock<SyntectSettings> = LazyLock::new(|| {
    use syntect::{
        highlighting::{Color, StyleModifier, ThemeItem},
        parsing::SyntaxDefinition,
    };

    let mut settings = SyntectSettings::default();
    let mut syntaxes = settings.ps.into_builder();
    for grammar in [
        include_str!("nix.sublime-syntax"),
        include_str!("ini.sublime-syntax"),
    ] {
        syntaxes
            .add(SyntaxDefinition::load_from_str(grammar, true, None).expect("bundled grammar"));
    }
    settings.ps = syntaxes.build();
    // Keep the existing syntax theme. Its stock gray comments were too muted
    // against the workspace background, so override only the comment scopes.
    for (name, (r, g, b)) in [
        ("base16-mocha.dark", (143, 209, 157)),
        ("Solarized (light)", (26, 105, 61)),
    ] {
        let theme = settings
            .ts
            .themes
            .get_mut(name)
            .expect("bundled source theme");
        let is_comment = |scope: &syntect::parsing::Scope| {
            let name = scope.build_string();
            name == "comment"
                || name.starts_with("comment.")
                || name.starts_with("punctuation.definition.comment")
        };
        // Remove competing stock rules for comments, including compound
        // selectors like "source.python comment" and comment delimiters.
        for item in &mut theme.scopes {
            item.scope
                .selectors
                .retain(|selector| !selector.path.scopes.iter().any(is_comment));
        }
        theme.scopes.retain(|item| !item.scope.selectors.is_empty());
        theme.scopes.push(ThemeItem {
            scope: "comment, punctuation.definition.comment"
                .parse()
                .expect("comment scope"),
            style: StyleModifier {
                foreground: Some(Color { r, g, b, a: 255 }),
                ..Default::default()
            },
        });
    }
    settings
});

fn source_layout(ui: &egui::Ui, kind: DocumentKind, source: &str) -> egui::text::LayoutJob {
    if let Some(language) = kind.syntax() {
        let theme = if ui.visuals().dark_mode {
            CodeTheme::dark(14.0)
        } else {
            CodeTheme::light(14.0)
        };
        // egui_extras memoizes the lexer result by source, language and theme.
        highlight_with(
            ui.ctx(),
            ui.style(),
            &theme,
            source,
            language,
            &SOURCE_HIGHLIGHT,
        )
    } else {
        egui::text::LayoutJob::simple(
            source.into(),
            egui::FontId::monospace(14.0),
            ui.visuals().text_color(),
            f32::INFINITY,
        )
    }
}

fn json_tree(ui: &mut egui::Ui, key: &str, value: &Value, remaining: &mut usize) {
    if *remaining == 0 {
        return;
    }
    *remaining -= 1;
    match value {
        Value::Array(values) => {
            ui.collapsing(format!("{key} [{}]", values.len()), |ui| {
                for (index, value) in values.iter().enumerate() {
                    if *remaining == 0 {
                        ui.label("Preview limit reached.");
                        break;
                    }
                    json_tree(ui, &index.to_string(), value, remaining);
                }
            });
        }
        Value::Object(values) => {
            ui.collapsing(format!("{key} {{{}}}", values.len()), |ui| {
                for (key, value) in values {
                    if *remaining == 0 {
                        ui.label("Preview limit reached.");
                        break;
                    }
                    json_tree(ui, key, value, remaining);
                }
            });
        }
        scalar => {
            ui.monospace(format!("{key}: {scalar}"));
        }
    }
}

pub fn write_document(path: &Path, bytes: &[u8], original: Option<&[u8]>) -> LoadResult<()> {
    let parent = path.parent().ok_or("Missing destination folder.")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(bytes)
        .map_err(|error| error.to_string())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    if let Some(original) = original {
        let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if !metadata.file_type().is_file() || metadata.permissions().readonly() {
            return Err("The original is no longer a writable regular file. Use Save As.".into());
        }
        if read_bounded(path, TEXT_LIMIT)? != original {
            return Err("The file changed on disk. Use Save As to keep your edits.".into());
        }
        temporary
            .as_file()
            .set_permissions(metadata.permissions())
            .map_err(|error| error.to_string())?;
        temporary.persist(path).map_err(|error| error.to_string())?;
    } else {
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_text(doc: &mut Document, text: &str) {
        let Body::Source(source) = &mut doc.body else {
            panic!("expected text document");
        };
        *source = text.into();
    }

    fn open_by_path(path: &Path) -> LoadResult<Document> {
        let Some(crate::Kind::Document(kind)) = crate::kind(path) else {
            panic!("not routed to the document viewer: {}", path.display());
        };
        Document::open(path, kind)
    }

    #[test]
    fn source_files_save_explicitly_and_keep_utf8_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        for (extension, kind) in [
            ("py", DocumentKind::Python),
            ("c", DocumentKind::C),
            ("H", DocumentKind::C),
            ("cpp", DocumentKind::Cpp),
            ("hpp", DocumentKind::Cpp),
            ("CC", DocumentKind::Cpp),
            ("hh", DocumentKind::Cpp),
            ("cxx", DocumentKind::Cpp),
            ("hxx", DocumentKind::Cpp),
            ("c++", DocumentKind::Cpp),
            ("h++", DocumentKind::Cpp),
            ("rs", DocumentKind::Rust),
            ("nix", DocumentKind::Nix),
            ("INI", DocumentKind::Ini),
        ] {
            let mut path = dir.path().join(format!("source.{extension}"));
            let original = "\u{feff}/* Größe */\r\n";
            std::fs::write(&path, original).unwrap();
            let mut doc = open_by_path(&path).unwrap();
            assert!(doc.kind == kind && !doc.dirty());
            assert!(matches!(&doc.body, Body::Source(text) if text == "/* Größe */\r\n"));
            let edited = "/* Geänderte Quelle */\r\n";
            set_text(&mut doc, edited);
            assert!(doc.dirty());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
            let mut active = path.clone();
            let copy = format!("copy.{extension}");
            doc.save_copy(&mut active, &copy).unwrap();
            assert!(!doc.dirty());
            assert_eq!(active, dir.path().join(copy));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
            assert_eq!(
                std::fs::read_to_string(&active).unwrap(),
                format!("\u{feff}{edited}")
            );
            path = active;
            let final_text = "/* Noch eine Änderung */\r\n";
            set_text(&mut doc, final_text);
            doc.save_current(&path);
            assert!(!doc.dirty());
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                format!("\u{feff}{final_text}")
            );
        }
    }

    #[test]
    fn bad_or_oversized_source_is_not_opened_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.py");
        std::fs::write(&path, [0xff]).unwrap();
        assert!(open_by_path(&path).is_err());
        std::fs::File::create(&path)
            .unwrap()
            .set_len(TEXT_LIMIT + 1)
            .unwrap();
        assert!(open_by_path(&path).is_err());
    }

    #[test]
    fn ini_edits_preserve_comments_duplicate_keys_and_literal_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        let source = "; note\r\n[Größe]\r\nkey = a;b#c\r\nkey = 42\r\n# end";
        std::fs::write(&path, source).unwrap();
        let mut doc = open_by_path(&path).unwrap();
        let Body::Source(text) = &mut doc.body else {
            panic!("expected plain source")
        };
        *text = text.replace("42", "43");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        doc.save_current(&path);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            source.replace("42", "43")
        );
    }

    fn checked_source_layout(
        ui: &egui::Ui,
        kind: DocumentKind,
        source: &str,
    ) -> egui::text::LayoutJob {
        let job = source_layout(ui, kind, source);
        assert_eq!(job.text, source);
        let mut end = 0;
        for section in &job.sections {
            assert_eq!(section.byte_range.start, end);
            end = section.byte_range.end;
            assert!(source.is_char_boundary(end));
        }
        assert_eq!(end, source.len());
        job
    }

    fn foreground(job: &egui::text::LayoutJob, sample: &str) -> egui::Color32 {
        let start = job.text.find(sample).unwrap();
        let end = start + sample.len();
        let mut colors = job
            .sections
            .iter()
            .filter(|section| section.byte_range.start < end && section.byte_range.end > start)
            .map(|section| section.format.color);
        let first = colors.next().unwrap();
        assert!(
            colors.all(|color| color == first),
            "mixed foregrounds for {sample:?} in {:?}",
            job.text
        );
        first
    }

    #[test]
    fn source_styles_color_comments_but_not_markers_inside_other_tokens() {
        use DocumentKind::*;
        for dark in [true, false] {
            egui::__run_test_ui(|ui| {
                let (visuals, comment) = if dark {
                    (
                        egui::Visuals::dark(),
                        egui::Color32::from_rgb(143, 209, 157),
                    )
                } else {
                    (egui::Visuals::light(), egui::Color32::from_rgb(26, 105, 61))
                };
                ui.style_mut().visuals = visuals;
                for (kind, source, comments, other_tokens) in [
                    (
                        Python,
                        "# Grüße\r\ndef f(): return '# résumé' # trailing",
                        &["# Grüße", "# trailing"][..],
                        &["def", "# résumé"][..],
                    ),
                    (
                        C,
                        "/* α\nβ */ return \"/* ç */\"; // trailing",
                        &["/* α\nβ */", "// trailing"],
                        &["return", "/* ç */"],
                    ),
                    (
                        Cpp,
                        "/// documentation\nreturn \"// β\";",
                        &["/// documentation"],
                        &["return", "// β"],
                    ),
                    (
                        Rust,
                        "// α\nlet value = r#\"// β\"#;",
                        &["// α"],
                        &["let", "// β"],
                    ),
                    (
                        Markdown,
                        "# Heading\n\n<!-- α\nβ -->\n\n`<!-- π -->` and [web](https://example.org)\n",
                        &["<!-- α\nβ -->"],
                        &["Heading", "<!-- π -->", "https", " and "],
                    ),
                    (
                        Ini,
                        "  ; Grüße\r\n# note\n[Display]\ncolor = #88ccaa\npath: \"A;B#C\"",
                        &["; Grüße", "# note"],
                        &["Display", "#88ccaa", "color", "A;B#C"],
                    ),
                    (
                        Nix,
                        concat!(
                            "# außen\r\nlet value = \"# inside /* text */\";\r\n",
                            "in /* α\nβ */ { n = 42; text = ''# still a string\n",
                            "${/* interpolation */ value}''; }",
                        ),
                        &["# außen", "/* α\nβ */", "/* interpolation */"],
                        &["let", "# inside /* text */", "42", "# still a string"],
                    ),
                ] {
                    let job = checked_source_layout(ui, kind, source);
                    for sample in comments {
                        assert_eq!(foreground(&job, sample), comment, "{source:?}: {sample}");
                    }
                    for sample in other_tokens {
                        assert_ne!(foreground(&job, sample), comment, "{source:?}: {sample}");
                    }
                    assert_ne!(
                        foreground(&job, other_tokens[0]),
                        foreground(&job, other_tokens[1])
                    );
                }

                let json =
                    checked_source_layout(ui, Json, "{\"café\": \"// text # /* */\", \"n\": 42}");
                let value = foreground(&json, "// text # /* */");
                assert_ne!(value, comment);
                assert_ne!(value, foreground(&json, "42"));

                let text = checked_source_layout(ui, Text, "# Grüße\nPlain <!-- text -->");
                assert_eq!(foreground(&text, &text.text), ui.visuals().text_color());
            });
        }
    }

    #[test]
    fn text_edit_saves_and_reopens_without_losing_utf8_or_bom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.txt");
        std::fs::write(&path, "\u{feff}Alt\r\n").unwrap();
        let mut doc = Document::open(&path, DocumentKind::Text).unwrap();
        assert!(!doc.dirty());
        set_text(&mut doc, "Grüße\r\n");
        assert!(doc.dirty());
        doc.save(&path, false).unwrap();
        assert!(!doc.dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\u{feff}Grüße\r\n");
        assert!(
            matches!(Document::open(&path, DocumentKind::Text).unwrap().body, Body::Source(s) if s == "Grüße\r\n")
        );
    }

    #[test]
    fn invalid_json_never_replaces_the_original_and_copy_keeps_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut path = dir.path().join("settings.json");
        let original = path.clone();
        std::fs::write(&path, "{\"x\":1}\n").unwrap();
        let mut doc = Document::open(&path, DocumentKind::Json).unwrap();
        set_text(&mut doc, "{x:!}");
        assert!(doc.save(&path, false).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"x\":1}\n");
        set_text(&mut doc, "{\"x\":2}\n");
        doc.save_copy(&mut path, "copy.json").unwrap();
        assert_eq!(std::fs::read_to_string(&original).unwrap(), "{\"x\":1}\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"x\":2}\n");
        assert!(doc.save_copy(&mut path, "settings.json").is_err());
        assert!(!doc.dirty());
    }

    #[test]
    fn save_refuses_changes_made_outside_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.md");
        std::fs::write(&path, "# Before\n").unwrap();
        let mut doc = Document::open(&path, DocumentKind::Markdown).unwrap();
        set_text(&mut doc, "# My edit\n");
        std::fs::write(&path, "# External edit\n").unwrap();
        assert!(doc.save(&path, false).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# External edit\n");
        assert!(doc.dirty());
    }

    #[test]
    fn table_edit_preserves_quoted_fields_ragged_rows_and_delimiter() {
        for (kind, delimiter, fixture) in [
            (
                DocumentKind::Csv,
                b',',
                "name,value\r\n\"a,b\",old\r\nlast\r\n",
            ),
            (
                DocumentKind::Tsv,
                b'\t',
                "name\tvalue\r\n\"a\tb\"\told\r\nlast\r\n",
            ),
        ] {
            let mut table = Table::read(fixture, delimiter).unwrap();
            table.rows[1][1] = "line one\nline two".into();
            let serialized = String::from_utf8(table.serialize(kind.delimiter()).unwrap()).unwrap();
            let reopened = Table::read(&serialized, delimiter).unwrap();
            assert_eq!(reopened.rows, table.rows);
            assert!(reopened.crlf);
        }
    }
}
