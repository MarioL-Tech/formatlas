mod browser;
#[cfg(test)]
mod cad_open;
mod cad_renderer;
mod catproduct;
mod component_tree;
mod controls;
mod creo;
mod dimensions;
mod documents;
mod docx;
mod dxf;
mod dxf_measure;
mod export;
mod freecad;
mod gif_preview;
mod ink;
mod loaders;
mod measurements;
mod media;
mod media_controls;
mod mesh_files;
mod model;
mod new_file;
mod orientation_cube;
mod pdf;
mod picture;
mod print_page;
mod printing;
mod sldasm;
mod spacemouse;
mod step;
mod tab_groups;
mod workspace_style;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use eframe::{
    egui::{self, RichText},
    glow,
};

use browser::Browser;
use cad_renderer::{CadMesh, CadRenderer};
use controls::Controls;
use documents::{Document, DocumentKind};
use docx::Docx;
use loaders::Job;
use media::Media;
use model::Model;
use orientation_cube::OrientationCube;
use pdf::Pdf;
use picture::Picture;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf,
    Docx,
    SolidWorksAssembly,
    CatProduct,
    Creo,
    Cad(step::Format),
    Converted(step::Preview),
    Stl,
    Obj,
    ThreeMf,
    Gltf,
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
        "docx" => Kind::Docx,
        "step" | "stp" => Kind::Cad(step::Format::Step),
        "igs" | "iges" => Kind::Cad(step::Format::Iges),
        "fcstd" => Kind::Cad(step::Format::FreeCad),
        "brep" => Kind::Cad(step::Format::Brep),
        "f3d" => Kind::Converted(step::Preview::Fusion),
        "ipt" => Kind::Converted(step::Preview::Inventor),
        "iam" => Kind::Converted(step::Preview::InventorAssembly),
        "prt" => Kind::Converted(step::Preview::Nx),
        _ if creo::numbered(path) => Kind::Creo,
        "ad_prt" => Kind::Converted(step::Preview::Alibre),
        "sldprt" => Kind::Converted(step::Preview::SolidWorks),
        "sldasm" => Kind::SolidWorksAssembly,
        "catpart" => Kind::Converted(step::Preview::Catia),
        "catproduct" => Kind::CatProduct,
        "sc" | "solidcraft" => Kind::Converted(step::Preview::SolidCraft),
        "stl" => Kind::Stl,
        "obj" => Kind::Obj,
        "3mf" => Kind::ThreeMf,
        "glb" | "gltf" => Kind::Gltf,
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
    Pdf(usize),
    Docx(Docx),
    Assembly(Box<sldasm::Saved>),
    CatProduct(Box<catproduct::Saved>),
    Creo(Vec<egui::ColorImage>),
    Model(CadMesh, &'static str),
    Picture(egui::ColorImage, String),
    Dxf(loaders::DxfPreview),
    Animation(gif_preview::Animation),
    Media(Box<Media>),
    Document(Box<Document>),
}

enum View {
    Loading(Job<Loaded>),
    Pdf(Pdf),
    Docx(Docx),
    Assembly(Box<sldasm::Assembly>),
    CatProduct(Box<catproduct::Product>),
    Creo(creo::Gallery),
    Model(Box<Model>),
    Picture(Picture),
    Dxf(Box<dxf::Drawing>),
    Media(Box<Media>),
    Document(Box<Document>),
    Error(String),
}

impl View {
    fn model(&self) -> Option<&Model> {
        match self {
            Self::Model(model) => Some(model),
            Self::Assembly(assembly) => assembly.model(),
            _ => None,
        }
    }
}

struct Tab {
    path: PathBuf,
    view: View,
    group: Option<String>,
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

    fn has_marks(&self) -> bool {
        match &self.view {
            View::Pdf(pdf) => pdf.has_marks(),
            View::Picture(picture) => picture.has_marks(),
            _ => false,
        }
    }

    fn needs_close_confirmation(&self) -> bool {
        self.dirty() || self.has_marks()
    }

    fn can_export(&self) -> bool {
        match &self.view {
            View::Pdf(pdf) => pdf.can_export(),
            View::Picture(picture) => picture.can_export(),
            View::Dxf(drawing) => drawing.can_export(),
            View::Assembly(assembly) => assembly.can_export(),
            View::Model(model) => model.can_export(),
            _ => false,
        }
    }

    fn request_export(&mut self) {
        if !self.can_export() {
            return;
        }
        match &mut self.view {
            View::Pdf(pdf) => pdf.request_export(&self.path),
            View::Picture(picture) => picture.request_export(&self.path),
            View::Dxf(drawing) => drawing.request_export(&self.path),
            View::Assembly(assembly) => assembly.request_export(&self.path),
            View::Model(model) => model.request_export(&self.path),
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
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(6)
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

struct Formatlas {
    browser: Browser,
    open_dialog: Option<Job<Vec<PathBuf>>>,
    new_file: Option<new_file::NewFile>,
    printing: printing::Printing,
    tabs: Vec<Tab>,
    active: usize,
    group_dialog: Option<tab_groups::GroupDialog>,
    tab_groups: Vec<String>,
    notice: Option<String>,
    cad_renderer: Result<Arc<Mutex<CadRenderer>>, String>,
    cube: OrientationCube,
    controls: Controls,
    spacemouse: spacemouse::SpaceMouse,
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
    New,
    Open,
    Save,
    SaveAs,
    Export,
    ExportSavedTree,
    Print,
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
            (Modifiers::COMMAND, Key::N, FileAction::New),
            (Modifiers::COMMAND, Key::O, FileAction::Open),
            (Modifiers::COMMAND, Key::S, FileAction::Save),
            (Modifiers::COMMAND, Key::P, FileAction::Print),
            (Modifiers::COMMAND, Key::W, FileAction::CloseTab),
        ]
        .into_iter()
        .find_map(|(modifiers, key, action)| input.consume_key(modifiers, key).then_some(action))
    })
}

impl Formatlas {
    fn new(cc: &eframe::CreationContext<'_>, paths: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        workspace_style::configure(ctx);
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
            new_file: None,
            printing: printing::Printing::default(),
            tabs: Vec::new(),
            active: 0,
            group_dialog: None,
            tab_groups: Vec::new(),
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
            spacemouse: spacemouse::SpaceMouse::new(ctx),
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
        let view = View::Loading(Self::load_file(ctx, path.clone(), kind));
        self.active = self.tabs.len();
        self.tabs.push(Tab {
            path,
            view,
            group: None,
        });
    }

    fn load_file(ctx: &egui::Context, source: PathBuf, kind: Kind) -> Job<Loaded> {
        let media_ctx = ctx.clone();
        let load = move |stdin| match kind {
            Kind::Pdf => loaders::pdf_page_count(&source).map(Loaded::Pdf),
            Kind::Docx => Docx::open(&source).map(Loaded::Docx),
            Kind::SolidWorksAssembly => sldasm::open(&source).map(Box::new).map(Loaded::Assembly),
            Kind::CatProduct => catproduct::open(&source, stdin)
                .map(Box::new)
                .map(Loaded::CatProduct),
            Kind::Cad(format) => step::open_tab(&source, format, stdin).map(|mesh| {
                let label = format.label(mesh.coarse);
                Loaded::Model(CadMesh::Step(mesh), label)
            }),
            Kind::Creo => creo::open(&source).map(Loaded::Creo),
            Kind::Converted(step::Preview::Nx) if creo::is_part(&source) => {
                creo::open(&source).map(Loaded::Creo)
            }
            Kind::Converted(step::Preview::SolidWorks) => sldasm::open_part(&source, stdin)
                .map(|(mesh, label)| Loaded::Model(CadMesh::Step(mesh), label)),
            Kind::Converted(preview) => step::converted(&source, stdin).map(|mesh| {
                let label = preview.label(mesh.coarse);
                Loaded::Model(CadMesh::Step(mesh), label)
            }),
            Kind::Stl => mesh_files::stl(&source)
                .map(|mesh| Loaded::Model(CadMesh::Triangles(mesh), "STL mesh")),
            Kind::Obj => mesh_files::obj(&source)
                .map(|mesh| Loaded::Model(CadMesh::Triangles(mesh), "OBJ geometry only")),
            Kind::ThreeMf => mesh_files::three_mf::open(&source)
                .map(|mesh| Loaded::Model(CadMesh::Triangles(mesh), "3MF geometry only")),
            Kind::Gltf => mesh_files::gltf::open(&source)
                .map(|mesh| Loaded::Model(CadMesh::Triangles(mesh), "glTF · Static mesh only")),
            Kind::Dxf => loaders::dxf(&source).map(Loaded::Dxf),
            Kind::Svg => loaders::svg(&source).map(|(image, label)| Loaded::Picture(image, label)),
            Kind::Raster => {
                if source
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
                    && let Some(animation) = gif_preview::Animation::open(&source)
                {
                    return Ok(Loaded::Animation(animation));
                }
                loaders::image(&source).map(|(image, label)| Loaded::Picture(image, label))
            }
            Kind::Media => {
                Media::open(&source, &media_ctx).map(|media| Loaded::Media(Box::new(media)))
            }
            Kind::Document(kind) => {
                Document::open(&source, kind).map(|doc| Loaded::Document(Box::new(doc)))
            }
        };
        let watch = matches!(kind, Kind::Cad(_) | Kind::Converted(_) | Kind::CatProduct);
        Job::file(ctx, watch, load)
    }

    fn close(&mut self, index: usize) {
        let next_active = if index == self.active {
            let order = self.tab_order();
            let position = order.iter().position(|&i| i == index).unwrap();
            order
                .get(position + 1)
                .or_else(|| order.get(position.checked_sub(1)?))
                .copied()
        } else {
            Some(self.active)
        };
        self.tabs.remove(index);
        self.active = next_active.map_or(0, |next| next - usize::from(next > index));
    }

    fn request_close_tab(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            if tab.needs_close_confirmation() {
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
        let can_print = !self.printing.busy()
            && active.is_some_and(|tab| match &tab.view {
                View::Pdf(_) => true,
                View::Picture(_) => matches!(kind(&tab.path), Some(Kind::Raster | Kind::Svg)),
                view => self.cad_renderer.is_ok() && view.model().is_some_and(Model::can_print),
            });
        ui.menu_button("Files", |ui| {
            for (enabled, label, keys, action) in [
                (
                    self.browser.folder.is_dir(),
                    "New File…",
                    "Ctrl+N",
                    FileAction::New,
                ),
                (
                    self.open_dialog.is_none(),
                    "Open…",
                    "Ctrl+O",
                    FileAction::Open,
                ),
                (can_save, "Save", "Ctrl+S", FileAction::Save),
                (can_save_as, "Save As…", "Ctrl+Shift+S", FileAction::SaveAs),
                (can_export, "Export…", "", FileAction::Export),
                (can_print, "Print…", "Ctrl+P", FileAction::Print),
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
                if matches!(action, FileAction::Export)
                    && let Some(View::Assembly(assembly)) = active.map(|tab| &tab.view)
                    && ui
                        .add_enabled(
                            assembly.can_export_tree(),
                            egui::Button::new("Export saved tree…"),
                        )
                        .clicked()
                {
                    ui.close();
                    return Some(FileAction::ExportSavedTree);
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
            FileAction::New if self.browser.folder.is_dir() => {
                self.new_file = Some(new_file::NewFile::new(self.browser.folder.clone()));
            }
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
                    (FileAction::ExportSavedTree, View::Assembly(assembly)) => {
                        assembly.request_tree_export(&tab.path)
                    }
                    (FileAction::Print, View::Pdf(_)) => self.printing.pdf(ctx, tab.path.clone()),
                    (FileAction::Print, View::Picture(_))
                        if matches!(kind(&tab.path), Some(Kind::Raster | Kind::Svg)) =>
                    {
                        self.printing.picture(ctx, tab.path.clone())
                    }
                    (FileAction::Print, view) if !self.printing.busy() => {
                        if let (Some(gl), Ok(renderer), Some(model)) =
                            (frame.gl(), &self.cad_renderer, view.model())
                            && model.can_print()
                        {
                            match model.print_view(gl, renderer) {
                                Ok(image) => self.printing.snapshot(ctx, name(&tab.path), image),
                                Err(error) => self.notice = Some(error),
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn open_paths(&mut self, ctx: &egui::Context, paths: impl IntoIterator<Item = PathBuf>) {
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

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.open_dialog.as_ref().and_then(Job::poll) {
            self.open_dialog = None;
            match result {
                Ok(paths) => self.open_paths(ctx, paths),
                Err(error) => self.notice = Some(error),
            }
        }
        for tab in &mut self.tabs {
            if let View::Loading(job) = &tab.view
                && let Some(result) = job.poll()
            {
                tab.view = match result {
                    Ok(Loaded::Pdf(pages)) => View::Pdf(Pdf::new(pages)),
                    Ok(Loaded::Docx(doc)) => View::Docx(doc),
                    Ok(Loaded::Assembly(saved)) => {
                        View::Assembly(Box::new(saved.view(ctx, self.cad_renderer.is_ok())))
                    }
                    Ok(Loaded::CatProduct(saved)) => View::CatProduct(Box::new(saved.view(ctx))),
                    Ok(Loaded::Creo(images)) => View::Creo(creo::Gallery::new(ctx, images)),
                    Ok(Loaded::Model(mesh, description)) => {
                        View::Model(Box::new(Model::new(mesh, description)))
                    }
                    Ok(Loaded::Picture(image, description)) => View::Picture(Picture::new(
                        ctx,
                        image,
                        description,
                        matches!(kind(&tab.path), Some(Kind::Raster | Kind::Svg)),
                    )),
                    Ok(Loaded::Dxf(preview)) => {
                        View::Dxf(Box::new(dxf::Drawing::new(ctx, preview, &tab.path)))
                    }
                    Ok(Loaded::Media(media)) => View::Media(media),
                    Ok(Loaded::Animation(animation)) => {
                        View::Picture(Picture::animated(ctx, animation))
                    }
                    Ok(Loaded::Document(doc)) => View::Document(doc),
                    Err(error) => View::Error(error),
                };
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
            ui.separator();
            ui.strong("CAD controls");
            self.controls.edit(ui);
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
            ui.label(format!(
                "Discard pending edits and in-tab drawings in {target}?"
            ));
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
            && self.tabs.iter().any(Tab::needs_close_confirmation)
        {
            self.group_dialog = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.settings_open = false;
            self.new_file = None;
            self.close_request = Some(CloseRequest::Window);
        }
        self.poll(ctx);
        let paths = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        self.open_paths(ctx, paths);
        let shortcuts_allowed = self.close_request.is_none()
            && !self.settings_open
            && self.new_file.is_none()
            && self.open_dialog.is_none()
            && ctx.memory(|memory| memory.top_modal_layer().is_none())
            && self.group_dialog.is_none();
        if shortcuts_allowed && !self.tabs.is_empty() {
            for (key, forward) in [(egui::Key::PageDown, true), (egui::Key::PageUp, false)] {
                if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, key)) {
                    self.step_tab(forward);
                }
            }
        }

        let menu_action = egui::TopBottomPanel::top("title")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    workspace_style::brand(ui);
                    ui.separator();
                    let action = self.files_menu(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = match self.tabs.len() {
                            0 => "Local workspace".into(),
                            1 => "1 file open".into(),
                            n => format!("{n} files open"),
                        };
                        ui.weak(label);
                    });
                    action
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
            let active = self.tabs.get(self.active).map(|tab| tab.path.as_path());
            let max_sidebar_width = (ctx.content_rect().width() - 260.0).clamp(218.0, 440.0);
            let selected = egui::SidePanel::left("browser")
                .default_width(278.0)
                .width_range(218.0..=max_sidebar_width)
                .frame(
                    egui::Frame::side_top_panel(&ctx.style())
                        .fill(ctx.style().visuals.faint_bg_color)
                        .inner_margin(egui::Margin::symmetric(10, 10)),
                )
                .show(ctx, |ui| self.browser.show(ui, active))
                .inner;
            if let Some(path) = selected {
                self.open(ctx, &path);
            }
        }

        self.printing.show(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.tabs.is_empty() {
                self.show_tabs(ui);
                ui.separator();
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(ui.visuals().error_fg_color, notice);
            }
            for (index, tab) in self.tabs.iter_mut().enumerate() {
                if index != self.active {
                    match &mut tab.view {
                        View::Media(media) => media.pause(),
                        View::Picture(picture) => picture.pause_animation(),
                        _ => {}
                    }
                }
            }
            let motion_target = self.tabs.get(self.active).filter(|tab| {
                tab.view.model().is_some()
                    && self.cad_renderer.is_ok()
                    && !self.settings_open
                    && self.new_file.is_none()
                    && self.close_request.is_none()
                    && self.group_dialog.is_none()
                    && self.open_dialog.is_none()
                    && ctx.input(|input| input.focused)
                    && ctx.memory(|memory| memory.top_modal_layer().is_none())
            });
            let motion = self
                .spacemouse
                .take_motion(motion_target.map(|tab| tab.path.as_path()));
            let Some(tab) = self.tabs.get_mut(self.active) else {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.heading("Open a file to get started");
                    ui.weak("Choose a file in the Explorer or drop it here.");
                    if ui
                        .add_enabled(self.open_dialog.is_none(), egui::Button::new("Open files…"))
                        .clicked()
                    {
                        self.handle_file_action(FileAction::Open, ctx, frame);
                    }
                });
                return;
            };
            ui.push_id(tab.path.clone(), |ui| {
                match &mut tab.view {
                    View::Pdf(pdf) => pdf.toolbar(ui, &tab.path),
                    View::Document(doc) => doc.toolbar(ui, &mut tab.path),
                    View::Docx(_) => document_bar(ui, &tab.path, |ui| {
                        ui.weak("Text-focused preview · Read-only");
                    }),
                    View::Picture(picture) => document_bar(ui, &tab.path, |ui| picture.toolbar(ui)),
                    View::Dxf(drawing) => {
                        document_bar(ui, &tab.path, |ui| drawing.toolbar(ui, &tab.path))
                    }
                    View::Media(_) => document_bar(ui, &tab.path, |ui| {
                        ui.weak("Media playback · Read-only");
                    }),
                    _ => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Read-only").weak());
                            ui.separator();
                            match &mut tab.view {
                                View::Assembly(assembly) => assembly.toolbar(ui),
                                View::CatProduct(product) => product.toolbar(ui),
                                View::Creo(gallery) => gallery.toolbar(ui),
                                View::Model(model) if self.cad_renderer.is_ok() => {
                                    model.toolbar(ui)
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
                let show_model = |ui: &mut egui::Ui, model: &mut Model| match &self.cad_renderer {
                    Ok(renderer) => {
                        if let Some(axes) = motion {
                            model.move_spacemouse(axes);
                        }
                        model.show(ui, renderer, &self.cube, self.controls);
                    }
                    Err(error) => {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("CAD rendering unavailable: {error}"),
                        );
                    }
                };
                match &mut tab.view {
                    View::Pdf(pdf) => pdf.show(ui, &tab.path),
                    View::Picture(picture) => picture.show(ui, &tab.path),
                    View::Dxf(drawing) => drawing.show(ui, &tab.path),
                    View::Media(media) => media.show(ui),
                    View::Document(doc) => doc.show(ui),
                    View::Docx(doc) => doc.show(ui),
                    View::CatProduct(product) => product.show(ui, &tab.path),
                    View::Creo(gallery) => gallery.show(ui, &tab.path),
                    View::Assembly(assembly) => {
                        assembly.show_export(ui, &tab.path);
                        if let Some(model) = assembly.model_mut() {
                            show_model(ui, model);
                        } else {
                            assembly.show_structure(ui, &tab.path);
                        }
                    }
                    View::Model(model) => {
                        model.show_export(ui, &tab.path);
                        show_model(ui, model);
                    }
                    View::Error(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                    View::Loading(_) => {}
                }
            });
        });
        if let Some(result) = self.new_file.as_mut().and_then(|dialog| dialog.show(ctx)) {
            self.new_file = None;
            if let Some(path) = result {
                let _ = self.browser.browse(&self.browser.folder.clone());
                self.open(ctx, &path);
            }
        }
        if self.new_file.is_none() && ctx.input(|input| !input.raw.hovered_files.is_empty()) {
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("file-drop-hint"),
            ));
            painter.rect_filled(
                rect,
                0.0,
                ctx.style().visuals.panel_fill.gamma_multiply(0.90),
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to open in Formatlas",
                egui::FontId::proportional(24.0),
                ctx.style().visuals.text_color(),
            );
        }
        self.show_settings(ctx);
        self.show_group_dialog(ctx);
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
