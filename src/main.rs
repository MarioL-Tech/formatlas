mod cad_renderer;
mod loaders;
mod model;
mod orientation_cube;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use eframe::{
    egui::{self, RichText},
    glow,
};

use cad_renderer::CadRenderer;
use loaders::Job;
use model::Model;
use orientation_cube::OrientationCube;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pdf,
    Step,
}

fn kind(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("pdf") {
        Some(Kind::Pdf)
    } else if ext.eq_ignore_ascii_case("step") || ext.eq_ignore_ascii_case("stp") {
        Some(Kind::Step)
    } else {
        None
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

enum Loaded {
    Pdf(usize, egui::ColorImage),
    Step(loaders::Mesh),
}

enum View {
    Loading(Job<Loaded>),
    Pdf(Pdf),
    Step(Model),
    Error(String),
}

struct Tab {
    path: PathBuf,
    view: View,
}

struct Pdf {
    pages: usize,
    page: usize,
    texture: egui::TextureHandle,
    pending: Option<(usize, Job<egui::ColorImage>)>,
    error: Option<String>,
    zoom: f32,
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
                                ui.add(
                                    egui::Label::new(RichText::new(name(path)).strong()).truncate(),
                                )
                                .on_hover_text(path.display().to_string());
                            },
                        );
                    }
                    self.page_tools(ui, path);
                });
                ui.set_min_width(width);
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
    tabs: Vec<Tab>,
    active: usize,
    notice: Option<String>,
    cad_renderer: Result<Arc<Mutex<CadRenderer>>, String>,
    cube: OrientationCube,
}

impl Formatlas {
    fn new(cc: &eframe::CreationContext<'_>, paths: Vec<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(9.0, 5.0);
        });
        let mut app = Self {
            browser: Browser::new(),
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
        let view = View::Loading(Job::spawn(ctx, move || match kind {
            Kind::Pdf => Ok(Loaded::Pdf(
                loaders::pdf_page_count(&source)?,
                loaders::pdf_page(&source, 1)?,
            )),
            Kind::Step => loaders::step_mesh(&source).map(Loaded::Step),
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

    fn poll(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            match &mut tab.view {
                View::Loading(job) => {
                    if let Some(result) = job.poll() {
                        tab.view = match result {
                            Ok(Loaded::Pdf(pages, page)) => View::Pdf(Pdf::new(ctx, pages, page)),
                            Ok(Loaded::Step(mesh)) => View::Step(Model::new(mesh)),
                            Err(error) => View::Error(error),
                        };
                    }
                }
                View::Pdf(pdf) => pdf.poll(),
                _ => {}
            }
        }
    }
}

impl eframe::App for Formatlas {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        let paths = ctx.input(|input| input.raw.dropped_files.clone());
        for file in paths {
            if let Some(path) = file.path {
                self.open(ctx, &path);
            }
        }
        if !self.tabs.is_empty() {
            for (key, direction) in [
                (egui::Key::PageDown, 1),
                (egui::Key::PageUp, self.tabs.len() - 1),
            ] {
                if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, key)) {
                    self.active = (self.active + direction) % self.tabs.len();
                }
            }
        }

        egui::TopBottomPanel::top("title").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Formatlas");
                ui.separator();
                ui.toggle_value(&mut self.browser.visible, "Files");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut dark = ui.visuals().dark_mode;
                    if ui.toggle_value(&mut dark, "Dark mode").changed() {
                        ctx.set_theme(if dark {
                            egui::Theme::Dark
                        } else {
                            egui::Theme::Light
                        });
                    }
                });
            });
        });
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
                                        .selectable_label(index == self.active, name(&tab.path))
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
                    self.close(index);
                }
                ui.separator();
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(ui.visuals().error_fg_color, notice);
            }
            let Some(tab) = self.tabs.get_mut(self.active) else {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.heading("Open a PDF or STEP model");
                    ui.label("Choose a file in the sidebar or drop it here.");
                });
                return;
            };
            ui.push_id(&tab.path, |ui| {
                if let View::Pdf(pdf) = &mut tab.view {
                    pdf.toolbar(ui, &tab.path);
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Read-only").weak());
                        ui.separator();
                        match &mut tab.view {
                            View::Step(model) if self.cad_renderer.is_ok() => model.toolbar(ui),
                            View::Loading(_) => {
                                ui.spinner();
                                ui.label("Opening file…");
                            }
                            _ => {}
                        }
                    });
                }
                ui.add_space(6.0);
                match &mut tab.view {
                    View::Pdf(pdf) => pdf.show(ui),
                    View::Step(model) => match &self.cad_renderer {
                        Ok(renderer) => model.show(ui, renderer, &self.cube),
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
