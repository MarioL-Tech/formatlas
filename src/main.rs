mod cad_renderer;
mod controls;
mod documents;
mod export;
mod loaders;
mod media;
mod mesh_files;
mod model;
mod orientation_cube;
mod picture;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use eframe::{
    egui::{self, RichText},
    glow,
};

use cad_renderer::CadRenderer;
use controls::Controls;
use documents::{Document, DocumentKind};
use export::{Export, ExportTarget};
use loaders::Job;
use media::Media;
use model::Model;
use orientation_cube::OrientationCube;
use picture::Picture;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf,
    Step,
    Stl,
    Obj,
    Dxf,
    Svg,
    Raster,
    Media,
    Document(DocumentKind),
}

fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => Kind::Pdf,
        "step" | "stp" => Kind::Step,
        "stl" => Kind::Stl,
        "obj" => Kind::Obj,
        "dxf" => Kind::Dxf,
        "svg" => Kind::Svg,
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "ico" => Kind::Raster,
        "mp3" | "flac" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "mp4" | "m4v" | "webm"
        | "mkv" | "mov" | "avi" => Kind::Media,
        other => Kind::Document(DocumentKind::from_extension(other)?),
    })
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

enum Loaded {
    Pdf(usize, egui::ColorImage),
    Model(loaders::Mesh, &'static str),
    Picture(egui::ColorImage, String),
    Media(Box<Media>),
    Document(Box<Document>),
}

enum View {
    Loading(Job<Loaded>),
    Pdf(Pdf),
    Model(Model),
    Picture(Picture),
    Media(Box<Media>),
    Document(Box<Document>),
    Error(String),
}

struct Tab {
    path: PathBuf,
    view: View,
}

impl Tab {
    fn dirty(&self) -> bool {
        matches!(&self.view, View::Document(doc) if doc.dirty())
    }

    fn label(&self) -> String {
        let name = name(&self.path);
        if self.dirty() {
            format!("• {name}")
        } else {
            name
        }
    }

    fn can_export(&self) -> bool {
        match &self.view {
            View::Pdf(pdf) => pdf.pending.is_none() && pdf.export.available(),
            View::Picture(picture) => kind(&self.path) == Some(Kind::Dxf) && picture.can_export(),
            _ => false,
        }
    }

    fn request_export(&mut self) {
        if !self.can_export() {
            return;
        }
        match &mut self.view {
            View::Pdf(pdf) => pdf
                .export
                .request(&self.path, ExportTarget::PdfPage(pdf.page)),
            View::Picture(picture) => picture.request_export(&self.path),
            _ => {}
        }
    }
}

fn document_bar(ui: &mut egui::Ui, path: &Path, tools: impl FnOnce(&mut egui::Ui)) {
    let visuals = ui.visuals();
    let fill = visuals
        .panel_fill
        .lerp_to_gamma(visuals.widgets.inactive.weak_bg_fill, 0.4);
    egui::Frame::new()
        .fill(fill)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.horizontal_wrapped(|ui| {
                if width >= 540.0 {
                    let title_width = (width - 290.0) * 0.5;
                    ui.allocate_ui_with_layout(
                        egui::vec2(title_width, ui.spacing().interact_size.y),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(title_width);
                            ui.add(egui::Label::new(RichText::new(name(path)).strong()).truncate())
                                .on_hover_text(path.display().to_string());
                        },
                    );
                }
                tools(ui);
            });
            ui.set_min_width(width);
        });
}

fn viewport_drag_delta(response: &egui::Response) -> egui::Vec2 {
    if response.drag_started() {
        response.total_drag_delta().unwrap_or_default()
    } else {
        response.drag_delta()
    }
}

struct Pdf {
    pages: usize,
    page: usize,
    texture: egui::TextureHandle,
    pending: Option<(usize, Job<egui::ColorImage>)>,
    error: Option<String>,
    zoom: f32,
    export: Export,
}

impl Pdf {
    fn new(ctx: &egui::Context, pages: usize, first: egui::ColorImage) -> Self {
        Self {
            pages,
            page: 1,
            texture: ctx.load_texture("PDF page", first, egui::TextureOptions::LINEAR),
            pending: None,
            error: None,
            zoom: 1.0,
            export: Export::default(),
        }
    }

    fn poll(&mut self) {
        if let Some((page, job)) = &self.pending
            && let Some(result) = job.poll()
        {
            match result {
                Ok(image) => {
                    self.texture.set(image, egui::TextureOptions::LINEAR);
                    self.page = *page;
                }
                Err(error) => self.error = Some(error),
            }
            self.pending = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, path: &Path) {
        document_bar(ui, path, |ui| {
            self.page_tools(ui, path);
            self.export.button(
                ui,
                path,
                ExportTarget::PdfPage(self.page),
                self.pending.is_none(),
            );
        });
    }

    fn page_tools(&mut self, ui: &mut egui::Ui, path: &Path) {
        let ready = self.pending.is_none();
        let mut page = self.page;
        if ui
            .add_enabled(ready && self.page > 1, egui::Button::new("‹"))
            .on_hover_text("Previous page")
            .clicked()
        {
            page -= 1;
        }
        ui.add_enabled(
            ready,
            egui::DragValue::new(&mut page)
                .range(1..=self.pages)
                .update_while_editing(false),
        )
        .on_hover_text("Click the page number to enter a page");
        ui.label(format!("/ {}", self.pages));
        if ui
            .add_enabled(ready && self.page < self.pages, egui::Button::new("›"))
            .on_hover_text("Next page")
            .clicked()
        {
            page = self.page + 1;
        }
        if ready && page != self.page {
            let path = path.to_owned();
            self.error = None;
            self.pending = Some((
                page,
                Job::spawn(ui.ctx(), move || loaders::pdf_page(&path, page)),
            ));
        }
        ui.separator();
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            self.zoom_by(1.0 / 1.25);
        }
        ui.monospace(format!("{:.0}%", self.zoom * 100.0))
            .on_hover_text("Zoom relative to fit. Hold Ctrl and scroll over the PDF to zoom.");
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            self.zoom_by(1.25);
        }
        if ui.button("Fit").clicked() {
            self.zoom = 1.0;
        }
        if self.pending.is_some() {
            ui.spinner();
        }
    }

    fn zoom_by(&mut self, scale: f32) {
        self.zoom = (self.zoom * scale).clamp(0.5, 5.0);
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        self.export.feedback(ui);
        let image_size = self.texture.size_vec2();
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            // egui routes Ctrl+wheel to zoom_delta instead of the ordinary
            // scroll delta. Only the active PDF viewport uses it.
            self.zoom_by(ui.input(|input| input.zoom_delta()).sqrt());
        }
        let available = ui.available_size() - egui::vec2(16.0, 16.0);
        let fit = (available.x / image_size.x)
            .min(available.y / image_size.y)
            .max(0.01);
        let page_size = image_size * fit * self.zoom;
        egui::ScrollArea::both()
            .id_salt("pdf-page")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_min_width(page_size.x);
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(&self.texture).fit_to_exact_size(page_size));
                });
            });
    }
}

struct Browser {
    folder: PathBuf,
    entries: Vec<(bool, PathBuf)>,
    location: String,
    selected: Option<PathBuf>,
    visible: bool,
}

impl Browser {
    fn new() -> Self {
        let mut browser = Self {
            folder: PathBuf::new(),
            entries: Vec::new(),
            location: String::new(),
            selected: None,
            visible: true,
        };
        let initial = std::env::var_os("HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok());
        if let Some(path) = initial {
            let _ = browser.browse(&path);
        }
        browser
    }

    fn browse(&mut self, path: &Path) -> Result<(), String> {
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        let mut entries: Vec<_> = std::fs::read_dir(&path)
            .map_err(|error| error.to_string())?
            .filter_map(Result::ok)
            .map(|entry| {
                let path = entry.path();
                (path.is_dir(), path)
            })
            .collect();
        entries.sort_by(|(a_dir, a_path), (b_dir, b_path)| {
            b_dir
                .cmp(a_dir)
                .then_with(|| a_path.file_name().cmp(&b_path.file_name()))
        });
        self.location = path.to_string_lossy().into_owned();
        self.folder = path;
        self.entries = entries;
        self.selected = None;
        Ok(())
    }

    fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut location = None;
        ui.heading("Files");
        let input =
            ui.add(egui::TextEdit::singleline(&mut self.location).hint_text("Folder or file path"));
        ui.horizontal(|ui| {
            if ui.button("Go").clicked()
                || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                let path = PathBuf::from(self.location.trim());
                location = Some(if path.is_absolute() {
                    path
                } else {
                    self.folder.join(path)
                });
            }
            if ui.button("Up").clicked()
                && let Some(parent) = self.folder.parent()
            {
                location = Some(parent.to_owned());
            }
            if ui.button("Refresh").clicked() {
                location = Some(self.folder.clone());
            }
        });
        ui.label("Double-click to open")
            .on_hover_text("Or select an item and press Enter.");
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(&self.folder)
            .show_rows(
                ui,
                ui.text_style_height(&egui::TextStyle::Button) + 6.0,
                self.entries.len(),
                |ui, rows| {
                    for (is_dir, path) in &self.entries[rows] {
                        let label = if *is_dir {
                            format!("{}/", name(path))
                        } else {
                            name(path)
                        };
                        let selected = self.selected.as_ref() == Some(path);
                        let text = if !is_dir && kind(path).is_none() {
                            RichText::new(label).weak()
                        } else {
                            RichText::new(label)
                        };
                        let entry = ui
                            .selectable_label(selected, text)
                            .on_hover_text(path.display().to_string());
                        if entry.double_clicked()
                            || (entry.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            location = Some(path.clone());
                        }
                        if entry.clicked() {
                            self.selected = Some(path.clone());
                        }
                    }
                },
            );
        location
    }
}

struct Formatlas {
    browser: Browser,
    open_dialog: Option<Job<Vec<PathBuf>>>,
    tabs: Vec<Tab>,
    active: usize,
    notice: Option<String>,
    cad_renderer: Result<Arc<Mutex<CadRenderer>>, String>,
    cube: OrientationCube,
    controls: Controls,
    dark_theme: Option<bool>,
    settings_open: bool,
    close_request: Option<CloseRequest>,
    exit_confirmed: bool,
}

#[derive(Clone, Copy)]
enum CloseRequest {
    Tab(usize),
    Window,
}

enum FileAction {
    Open,
    Save,
    SaveAs,
    Export,
    CloseTab,
    ToggleSidebar,
    Settings,
}

fn file_shortcut(ctx: &egui::Context) -> Option<FileAction> {
    use egui::{Key, Modifiers};
    ctx.input_mut(|input| {
        [
            (
                Modifiers::COMMAND.plus(Modifiers::SHIFT),
                Key::S,
                FileAction::SaveAs,
            ),
            (Modifiers::COMMAND, Key::O, FileAction::Open),
            (Modifiers::COMMAND, Key::S, FileAction::Save),
            (Modifiers::COMMAND, Key::W, FileAction::CloseTab),
        ]
        .into_iter()
        .find_map(|(modifiers, key, action)| input.consume_key(modifiers, key).then_some(action))
    })
}

impl Formatlas {
    fn new(cc: &eframe::CreationContext<'_>, paths: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(9.0, 5.0);
        });
        let dark_theme = cc
            .storage
            .and_then(|storage| eframe::get_value::<bool>(storage, "dark-theme"));
        if let Some(dark) = dark_theme {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
        }
        let mut app = Self {
            browser: Browser::new(),
            open_dialog: None,
            tabs: Vec::new(),
            active: 0,
            notice: None,
            cad_renderer: cc
                .gl
                .as_deref()
                .ok_or_else(|| "No OpenGL context.".into())
                .and_then(CadRenderer::new)
                .map(|renderer| Arc::new(Mutex::new(renderer))),
            cube: OrientationCube::new(ctx),
            controls: cc
                .storage
                .and_then(|storage| eframe::get_value(storage, "cad-controls"))
                .unwrap_or_default(),
            dark_theme,
            settings_open: false,
            close_request: None,
            exit_confirmed: false,
        };
        for path in paths {
            app.open(ctx, &path);
        }
        app
    }

    fn open(&mut self, ctx: &egui::Context, path: &Path) {
        self.notice = None;
        let path = match path.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                self.notice = Some(format!("Could not open {}: {error}", path.display()));
                return;
            }
        };
        if path.is_dir() {
            self.notice = self.browser.browse(&path).err();
            return;
        }
        if !path.is_file() {
            self.notice = Some("Only regular local files can be opened.".into());
            return;
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            self.active = index;
            return;
        }
        let Some(kind) = kind(&path) else {
            self.notice = Some(format!(
                "{} is not supported by this prototype.",
                name(&path)
            ));
            return;
        };
        let source = path.clone();
        let media_ctx = ctx.clone();
        let view = View::Loading(Job::spawn(ctx, move || match kind {
            Kind::Pdf => Ok(Loaded::Pdf(
                loaders::pdf_page_count(&source)?,
                loaders::pdf_page(&source, 1)?,
            )),
            Kind::Step => {
                loaders::step_mesh(&source).map(|mesh| Loaded::Model(mesh, "STEP surfaces"))
            }
            Kind::Stl => mesh_files::stl(&source).map(|mesh| Loaded::Model(mesh, "STL mesh")),
            Kind::Obj => {
                mesh_files::obj(&source).map(|mesh| Loaded::Model(mesh, "OBJ geometry only"))
            }
            Kind::Dxf => loaders::dxf(&source).map(|(image, label)| Loaded::Picture(image, label)),
            Kind::Svg => loaders::svg(&source).map(|(image, label)| Loaded::Picture(image, label)),
            Kind::Raster => {
                loaders::image(&source).map(|(image, label)| Loaded::Picture(image, label))
            }
            Kind::Media => {
                Media::open(&source, &media_ctx).map(|media| Loaded::Media(Box::new(media)))
            }
            Kind::Document(kind) => {
                Document::open(&source, kind).map(|doc| Loaded::Document(Box::new(doc)))
            }
        }));
        self.active = self.tabs.len();
        self.tabs.push(Tab { path, view });
    }

    fn close(&mut self, index: usize) {
        self.tabs.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }

    fn request_close_tab(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            if tab.dirty() {
                self.close_request = Some(CloseRequest::Tab(index));
            } else {
                self.close(index);
            }
        }
    }

    fn files_menu(&self, ui: &mut egui::Ui) -> Option<FileAction> {
        let active = self.tabs.get(self.active);
        let can_save = active.is_some_and(Tab::dirty);
        let can_save_as = active.is_some_and(|tab| matches!(tab.view, View::Document(_)));
        let can_export = active.is_some_and(Tab::can_export);
        ui.menu_button("Files", |ui| {
            for (enabled, label, keys, action) in [
                (
                    self.open_dialog.is_none(),
                    "Open…",
                    "Ctrl+O",
                    FileAction::Open,
                ),
                (can_save, "Save", "Ctrl+S", FileAction::Save),
                (can_save_as, "Save As…", "Ctrl+Shift+S", FileAction::SaveAs),
                (can_export, "Export…", "", FileAction::Export),
                (
                    active.is_some(),
                    "Close Tab",
                    "Ctrl+W",
                    FileAction::CloseTab,
                ),
            ] {
                if ui
                    .add_enabled(enabled, egui::Button::new(label).shortcut_text(keys))
                    .clicked()
                {
                    ui.close();
                    return Some(action);
                }
            }
            ui.separator();
            let sidebar = if self.browser.visible {
                "Hide Sidebar"
            } else {
                "Show Sidebar"
            };
            if ui.button(sidebar).clicked() {
                ui.close();
                return Some(FileAction::ToggleSidebar);
            }
            if ui.button("Settings…").clicked() {
                ui.close();
                return Some(FileAction::Settings);
            }
            None
        })
        .inner
        .flatten()
    }

    fn handle_file_action(
        &mut self,
        action: FileAction,
        ctx: &egui::Context,
        frame: &eframe::Frame,
    ) {
        match action {
            FileAction::Open if self.open_dialog.is_none() => {
                let mut dialog = rfd::FileDialog::new()
                    .set_title("Open files")
                    .set_parent(frame);
                if !self.browser.folder.as_os_str().is_empty() {
                    dialog = dialog.set_directory(&self.browser.folder);
                }
                self.open_dialog = Some(Job::spawn(ctx, move || {
                    Ok(dialog.pick_files().unwrap_or_default())
                }));
            }
            FileAction::CloseTab => self.request_close_tab(self.active),
            FileAction::ToggleSidebar => self.browser.visible = !self.browser.visible,
            FileAction::Settings => self.settings_open = true,
            action => {
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                match (action, &mut tab.view) {
                    (FileAction::Save, View::Document(doc)) => doc.save_current(&tab.path),
                    (FileAction::SaveAs, View::Document(doc)) => doc.request_save_as(),
                    (FileAction::Export, _) => tab.request_export(),
                    _ => {}
                }
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.open_dialog.as_ref().and_then(Job::poll) {
            self.open_dialog = None;
            match result {
                Ok(paths) => {
                    let mut notices = Vec::new();
                    for path in paths {
                        self.open(ctx, &path);
                        if let Some(notice) = self.notice.take() {
                            notices.push(notice);
                        }
                    }
                    if !notices.is_empty() {
                        self.notice = Some(notices.join("\n"));
                    }
                }
                Err(error) => self.notice = Some(error),
            }
        }
        for tab in &mut self.tabs {
            match &mut tab.view {
                View::Loading(job) => {
                    if let Some(result) = job.poll() {
                        tab.view = match result {
                            Ok(Loaded::Pdf(pages, page)) => View::Pdf(Pdf::new(ctx, pages, page)),
                            Ok(Loaded::Model(mesh, description)) => {
                                View::Model(Model::new(mesh, description))
                            }
                            Ok(Loaded::Picture(image, description)) => {
                                View::Picture(Picture::new(ctx, image, description))
                            }
                            Ok(Loaded::Media(media)) => View::Media(media),
                            Ok(Loaded::Document(doc)) => View::Document(doc),
                            Err(error) => View::Error(error),
                        };
                    }
                }
                View::Pdf(pdf) => pdf.poll(),
                _ => {}
            }
        }
    }

    fn show_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let dialog = egui::Modal::new(egui::Id::new("settings")).show(ctx, |ui| {
            ui.set_min_width(240.0);
            ui.heading("Settings");
            ui.separator();
            ui.strong("Appearance");
            ui.horizontal(|ui| {
                ui.label("Theme");
                let dark = ui.visuals().dark_mode;
                let (label, tooltip) = if dark {
                    ("Dark", "Switch to light mode")
                } else {
                    ("Light", "Switch to dark mode")
                };
                if ui
                    .add_sized(
                        [64.0, ui.spacing().interact_size.y],
                        egui::Button::new(label),
                    )
                    .on_hover_text(tooltip)
                    .clicked()
                {
                    self.dark_theme = Some(!dark);
                    ctx.set_theme(if dark {
                        egui::Theme::Light
                    } else {
                        egui::Theme::Dark
                    });
                }
            });
            ui.add_space(6.0);
            ui.button("Done").clicked()
        });
        if dialog.inner || dialog.should_close() {
            self.settings_open = false;
        }
    }

    fn ask_to_discard(&mut self, ctx: &egui::Context) {
        let Some(request) = self.close_request else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("unsaved-changes")).show(ctx, |ui| {
            ui.heading("Unsaved changes");
            let target = match request {
                CloseRequest::Tab(index) => self
                    .tabs
                    .get(index)
                    .map(|tab| name(&tab.path))
                    .unwrap_or_default(),
                CloseRequest::Window => "open files".into(),
            };
            ui.label(format!("Discard unsaved changes in {target}?"));
            ui.horizontal(|ui| {
                (
                    ui.button("Keep editing").clicked(),
                    ui.button("Discard changes").clicked(),
                )
            })
            .inner
        });
        let (cancelled, discard) = modal.inner;
        if discard {
            self.close_request = None;
            match request {
                CloseRequest::Tab(index) => self.close(index),
                CloseRequest::Window => {
                    self.exit_confirmed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        } else if cancelled || modal.should_close() {
            self.close_request = None;
        }
    }
}

impl eframe::App for Formatlas {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if ctx.input(|input| input.viewport().close_requested())
            && !self.exit_confirmed
            && self.tabs.iter().any(Tab::dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.settings_open = false;
            self.close_request = Some(CloseRequest::Window);
        }
        self.poll(ctx);
        let paths = ctx.input(|input| input.raw.dropped_files.clone());
        for file in paths {
            if let Some(path) = file.path {
                self.open(ctx, &path);
            }
        }
        let shortcuts_allowed = self.close_request.is_none()
            && !self.settings_open
            && self.open_dialog.is_none()
            && ctx.memory(|memory| memory.top_modal_layer().is_none());
        if shortcuts_allowed && !self.tabs.is_empty() {
            for (key, direction) in [
                (egui::Key::PageDown, 1),
                (egui::Key::PageUp, self.tabs.len() - 1),
            ] {
                if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, key)) {
                    self.active = (self.active + direction) % self.tabs.len();
                }
            }
        }

        let menu_action = egui::TopBottomPanel::top("title")
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Formatlas");
                    ui.separator();
                    self.files_menu(ui)
                })
                .inner
            })
            .inner;
        if let Some(action) =
            menu_action.or_else(|| shortcuts_allowed.then(|| file_shortcut(ctx)).flatten())
        {
            self.handle_file_action(action, ctx, frame);
        }
        if self.browser.visible {
            let selected = egui::SidePanel::left("browser")
                .default_width(260.0)
                .width_range(186.0..=440.0)
                .show(ctx, |ui| self.browser.show(ui))
                .inner;
            if let Some(path) = selected {
                self.open(ctx, &path);
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            let mut closed = None;
            if !self.tabs.is_empty() {
                egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (index, tab) in self.tabs.iter().enumerate() {
                                ui.group(|ui| {
                                    if ui
                                        .selectable_label(index == self.active, tab.label())
                                        .on_hover_text(tab.path.display().to_string())
                                        .clicked()
                                    {
                                        self.active = index;
                                    }
                                    if ui.small_button("×").on_hover_text("Close tab").clicked() {
                                        closed = Some(index);
                                    }
                                });
                            }
                        });
                    });
                if let Some(index) = closed {
                    self.request_close_tab(index);
                }
                ui.separator();
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(ui.visuals().error_fg_color, notice);
            }
            for (index, tab) in self.tabs.iter_mut().enumerate() {
                if index != self.active
                    && let View::Media(media) = &mut tab.view
                {
                    media.pause();
                }
            }
            let Some(tab) = self.tabs.get_mut(self.active) else {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.heading("Open a file");
                    ui.label("Use Files → Open, choose a file in the sidebar, or drop it here.");
                });
                return;
            };
            ui.push_id(tab.path.clone(), |ui| {
                match &mut tab.view {
                    View::Pdf(pdf) => pdf.toolbar(ui, &tab.path),
                    View::Document(doc) => doc.toolbar(ui, &mut tab.path),
                    View::Picture(picture) => document_bar(ui, &tab.path, |ui| {
                        picture.toolbar(ui, &tab.path, kind(&tab.path) == Some(Kind::Dxf))
                    }),
                    View::Media(_) => document_bar(ui, &tab.path, |ui| {
                        ui.weak("Media playback · Read-only");
                    }),
                    _ => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Read-only").weak());
                            ui.separator();
                            match &mut tab.view {
                                View::Model(model) if self.cad_renderer.is_ok() => {
                                    model.toolbar(ui, &mut self.controls)
                                }
                                View::Loading(_) => {
                                    ui.spinner();
                                    ui.label("Opening file…");
                                }
                                _ => {}
                            }
                        });
                    }
                }
                ui.add_space(6.0);
                match &mut tab.view {
                    View::Pdf(pdf) => pdf.show(ui),
                    View::Picture(picture) => picture.show(ui),
                    View::Media(media) => media.show(ui),
                    View::Document(doc) => doc.show(ui),
                    View::Model(model) => match &self.cad_renderer {
                        Ok(renderer) => model.show(ui, renderer, &self.cube, self.controls),
                        Err(error) => {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!("CAD rendering unavailable: {error}"),
                            );
                        }
                    },
                    View::Error(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    View::Loading(_) => {}
                }
            });
        });
        self.show_settings(ctx);
        self.ask_to_discard(ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, "cad-controls", &self.controls);
        if let Some(dark) = self.dark_theme {
            eframe::set_value(storage, "dark-theme", &dark);
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let (Ok(renderer), Some(gl)) = (&self.cad_renderer, gl)
            && let Ok(mut renderer) = renderer.lock()
        {
            renderer.destroy(gl);
        }
    }
}

fn main() -> eframe::Result<()> {
    let paths = std::env::args_os().skip(1).map(PathBuf::from).collect();
    eframe::run_native(
        "Formatlas",
        eframe::NativeOptions {
            multisampling: 4,
            depth_buffer: 24,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1130.0, 780.0])
                .with_min_inner_size([580.0, 380.0])
                .with_drag_and_drop(true),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Formatlas::new(cc, paths)))),
    )
}
