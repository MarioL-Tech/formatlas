use std::{collections::HashMap, ops::RangeInclusive, path::Path};

use eframe::egui::{self, Rect, Vec2};

use crate::{
    document_bar,
    export::{Export, ExportTarget},
    ink::Ink,
    loaders::{self, Job, LoadResult},
};

// Uniform slots keep the scrollbar stable and make a jump O(1), even before
// Poppler has told us the individual page dimensions. Images fit their slot
// without stretching; differently shaped pages can have larger margins.
struct Layout {
    viewport: Vec2,
    slot: Vec2,
    padding: f32,
    pages: usize,
}

impl Layout {
    fn new(viewport: Vec2, zoom: f32, pages: usize) -> Self {
        let slot = viewport * zoom;
        Self {
            viewport,
            slot,
            // Let even the first and last pages reach the center at low zoom.
            padding: ((viewport.y - slot.y) / 2.0).max(0.0),
            pages,
        }
    }

    fn content(&self) -> Vec2 {
        egui::vec2(
            self.viewport.x.max(self.slot.x),
            self.padding * 2.0 + self.slot.y * self.pages as f32,
        )
    }

    fn row(&self, y: f32) -> f32 {
        (y - self.padding) / self.slot.y
    }

    fn page_at(&self, y: f32) -> usize {
        1 + (self.row(y).floor() as usize).min(self.pages - 1)
    }

    fn visible(&self, viewport: Rect) -> RangeInclusive<usize> {
        self.page_at(viewport.top())..=self.page_at(viewport.bottom().next_down())
    }

    // Store the center in document coordinates (fraction of the width, row
    // plus fraction of the row), not pixels: zoom/resize stays on this page.
    fn center(&self, offset: Vec2) -> Vec2 {
        let center = offset + self.viewport * 0.5;
        egui::vec2(center.x / self.content().x, self.row(center.y))
    }

    fn offset(&self, center: Vec2) -> Vec2 {
        let center = egui::vec2(
            center.x * self.content().x,
            self.padding + center.y * self.slot.y,
        );
        (center - self.viewport * 0.5)
            .clamp(Vec2::ZERO, (self.content() - self.viewport).max(Vec2::ZERO))
    }

    fn jump_center(&self, page: usize) -> f32 {
        // Align the top of a tall page; center pages which fit in the viewport.
        (page - 1) as f32 + 0.5 * (self.viewport.y / self.slot.y).min(1.0)
    }
}

enum Destination {
    Page(usize),
    Web(String),
}

struct Link {
    fractions: Rect,
    destination: Destination,
}

struct RasterPage {
    image: egui::ColorImage,
    links: Vec<Link>,
}

fn links(path: &Path, page: usize) -> Vec<Link> {
    let Ok(bytes) = loaders::run("formatlas-pdf-links", &[&page.to_string()], path) else {
        return Vec::new();
    };
    let Ok(text) = str::from_utf8(&bytes) else {
        return Vec::new();
    };
    text.lines().take(1024).filter_map(parse_link).collect()
}

fn parse_link(line: &str) -> Option<Link> {
    let mut fields = line.split('\t');
    let mut coordinate = || {
        fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
            .map(|x| x.clamp(0.0, 1.0))
    };
    let min = egui::pos2(coordinate()?, coordinate()?);
    let max = egui::pos2(coordinate()?, coordinate()?);
    let fractions = Rect::from_min_max(min, max);
    if !fractions.is_positive() {
        return None;
    }
    let destination = match (fields.next()?, fields.next()?, fields.next()) {
        ("page", number, None) => Destination::Page(number.parse().ok().filter(|&p| p > 0)?),
        ("uri", uri, None)
            if (uri.starts_with("https://") || uri.starts_with("http://"))
                && uri.len() <= 4096
                && !uri.chars().any(char::is_control) =>
        {
            Destination::Web(uri.to_owned())
        }
        _ => return None,
    };
    Some(Link {
        fractions,
        destination,
    })
}

fn interact_links(ui: &egui::Ui, rect: Rect, page: usize, links: &[Link]) -> Option<usize> {
    let mut target = None;
    for (i, link) in links.iter().enumerate() {
        let map = |point: egui::Pos2| rect.min + point.to_vec2() * rect.size();
        let bounds = Rect::from_min_max(map(link.fractions.min), map(link.fractions.max))
            .intersect(ui.clip_rect());
        if !bounds.is_positive() {
            continue;
        }
        let hit = ui
            .interact(
                bounds,
                ui.id().with(("pdf-link", page, i)),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.hovered() || hit.has_focus() {
            ui.painter().rect_stroke(
                bounds,
                0.0,
                egui::Stroke::new(1.0, ui.visuals().hyperlink_color),
                egui::StrokeKind::Inside,
            );
        }
        match &link.destination {
            Destination::Page(page) => {
                if hit.on_hover_text(format!("Go to page {page}")).clicked() {
                    target = Some(*page);
                }
            }
            Destination::Web(url) => {
                if hit.on_hover_text(url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
        }
    }
    target
}

pub struct Pdf {
    pages: usize,
    page: usize,
    jump: Option<usize>,
    center: Vec2,
    zoom: f32,
    cached: HashMap<usize, LoadResult<(egui::TextureHandle, Vec<Link>)>>,
    pending: Option<(usize, Job<RasterPage>)>,
    export: Export,
    ink: Ink,
}

impl Pdf {
    pub fn new(pages: usize) -> Self {
        Self {
            pages,
            page: 1,
            jump: None,
            center: Vec2::splat(0.5),
            zoom: 1.0,
            cached: HashMap::new(),
            pending: None,
            export: Export::default(),
            ink: Ink::default(),
        }
    }

    pub fn can_export(&self) -> bool {
        matches!(self.cached.get(&self.page), Some(Ok(_))) && self.export.available()
    }

    pub fn request_export(&mut self, path: &Path) {
        let marks = self.ink.snapshot(self.page);
        let target = if marks.is_empty() {
            ExportTarget::PdfPage(self.page)
        } else {
            ExportTarget::AnnotatedPdf(self.page, marks)
        };
        self.export.request(path, target);
    }

    pub fn has_marks(&self) -> bool {
        self.ink.has_marks()
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, path: &Path) {
        document_bar(ui, path, |ui| {
            let mut page = self.page;
            if ui
                .add_enabled(page > 1, egui::Button::new("‹"))
                .on_hover_text("Previous page")
                .clicked()
            {
                page -= 1;
            }
            ui.add(
                egui::DragValue::new(&mut page)
                    .range(1..=self.pages)
                    .update_while_editing(false),
            )
            .on_hover_text("Click the page number to enter a page");
            ui.label(format!("/ {}", self.pages));
            if ui
                .add_enabled(page < self.pages, egui::Button::new("›"))
                .on_hover_text("Next page")
                .clicked()
            {
                page += 1;
            }
            if page != self.page {
                self.jump = Some(page);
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
            ui.separator();
            self.ink.toolbar(ui, self.page);
        });
        self.export.show_dialog(ui, path);
    }

    fn zoom_by(&mut self, scale: f32) {
        self.zoom = (self.zoom * scale).clamp(0.5, 5.0);
    }

    fn load_window(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        visible: &RangeInclusive<usize>,
        current: usize,
    ) {
        let window = visible.start().saturating_sub(1).max(1)
            ..=visible.end().saturating_add(1).min(self.pages);
        self.cached.retain(|p, _| window.contains(p));
        if let Some((page, job)) = &self.pending
            && let Some(result) = job.poll()
        {
            if window.contains(page) {
                // Keep failures in the window too, rather than retrying every frame.
                self.cached.insert(
                    *page,
                    result.map(|page| {
                        (
                            ctx.load_texture("PDF page", page.image, egui::TextureOptions::LINEAR),
                            page.links,
                        )
                    }),
                );
            }
            self.pending = None;
        }
        // One in-flight render per tab. Re-evaluate the viewport after it
        // finishes instead of queuing pages the user may have scrolled past.
        if self.pending.is_none()
            && let Some(page) = window
                .filter(|p| !self.cached.contains_key(p))
                .min_by_key(|p| (!visible.contains(p), p.abs_diff(current)))
        {
            let path = path.to_owned();
            self.pending = Some((
                page,
                Job::spawn(ctx, move || {
                    let image = loaders::pdf_page(&path, page)?;
                    Ok(RasterPage {
                        image,
                        links: links(&path, page),
                    })
                }),
            ));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        self.export.feedback(ui);
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            self.zoom_by(ui.input(|input| input.zoom_delta()).sqrt());
        }
        let layout = Layout::new(
            ui.available_size().max(Vec2::splat(1.0)),
            self.zoom,
            self.pages,
        );
        if let Some(page) = self.jump.take() {
            self.center.y = layout.jump_center(page);
        }
        let output = egui::ScrollArea::both()
            .id_salt("pdf-pages")
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: !self.ink.enabled,
                ..Default::default()
            })
            .auto_shrink(false)
            .min_scrolled_height(1.0)
            .min_scrolled_width(1.0)
            .scroll_offset(layout.offset(self.center))
            .show_viewport(ui, |ui, viewport| {
                let content = layout.content();
                let origin = ui.min_rect().min;
                ui.set_min_size(content);
                let visible = layout.visible(viewport);
                self.load_window(
                    ui.ctx(),
                    path,
                    &visible,
                    layout.page_at(viewport.center().y),
                );
                for page in visible {
                    let center = origin
                        + egui::vec2(
                            content.x / 2.0,
                            layout.padding + (page as f32 - 0.5) * layout.slot.y,
                        );
                    let slot = Rect::from_center_size(
                        center,
                        (layout.slot - Vec2::splat(12.0)).max(Vec2::splat(1.0)),
                    );
                    match self.cached.get(&page) {
                        Some(Ok((texture, links))) => {
                            let size = texture.size_vec2();
                            let fit = (slot.width() / size.x).min(slot.height() / size.y);
                            let rect = Rect::from_center_size(center, size * fit);
                            egui::Image::new(texture).paint_at(ui, rect);
                            self.ink.record(ui, page, rect, ui.clip_rect());
                            self.ink.paint(ui.painter(), page, rect);
                            if !self.ink.enabled
                                && let Some(target) = interact_links(ui, rect, page, links)
                                    .filter(|&target| target <= self.pages)
                            {
                                self.jump = Some(target);
                                ui.ctx().request_repaint();
                            }
                        }
                        result => {
                            let text = match result {
                                Some(Err(error)) => {
                                    egui::RichText::new(format!("Page {page}: {error}"))
                                        .color(ui.visuals().error_fg_color)
                                }
                                _ => egui::RichText::new(format!("Loading page {page}…")).weak(),
                            };
                            let clipped = slot.intersect(ui.clip_rect());
                            if clipped.is_positive() {
                                ui.put(clipped, egui::Label::new(text).wrap());
                            }
                        }
                    }
                }
            });
        self.center = layout.center(output.state.offset);
        let page = layout.page_at(output.state.offset.y + layout.viewport.y / 2.0);
        if self.page != page {
            self.page = page;
            ui.ctx().request_repaint(); // Update the toolbar, drawn before the viewport.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_records_accept_only_valid_rectangles_and_targets() {
        let link = parse_link("0.1\t0.2\t0.5\t0.9\tpage\t2").unwrap();
        assert!(matches!(link.destination, Destination::Page(2)));
        assert!(parse_link("0\t0\t1\t1\turi\thttps://example.invalid").is_some());
        assert!(parse_link("0\t0\t1\t1\turi\tfile:///tmp/no").is_none());
        assert!(parse_link("nan\t0\t1\t1\tpage\t2").is_none());
    }

    #[test]
    #[ignore = "requires formatlas-pdf-links on PATH"]
    fn resolves_real_pdf_links_relative_to_crop_box() {
        let links = links(Path::new("tests/fixtures/page-links.pdf"), 1);
        assert_eq!(links.len(), 2);
        let jump = links
            .iter()
            .find(|link| matches!(link.destination, Destination::Page(2)))
            .unwrap();
        assert_eq!(jump.fractions.min, egui::pos2(0.09375, 0.15));
        assert_eq!(jump.fractions.max, egui::pos2(0.46875, 0.25));
        assert!(links.iter().any(|link| matches!(&link.destination, Destination::Web(url) if url == "https://example.invalid/")));
    }

    #[test]
    fn jumps_reach_the_requested_page_and_only_visit_a_bounded_window() {
        for pages in [1, 2, 100_000] {
            for zoom in [0.5, 1.0, 5.0] {
                let layout = Layout::new(egui::vec2(800.0, 600.0), zoom, pages);
                for page in [1, pages.div_ceil(2), pages] {
                    let offset = layout.offset(egui::vec2(0.5, layout.jump_center(page)));
                    let viewport = Rect::from_min_size(offset.to_pos2(), layout.viewport);
                    assert_eq!(layout.page_at(viewport.center().y), page);
                    let visible = layout.visible(viewport);
                    assert!(visible.contains(&page));
                    assert!(visible.count() <= 3);
                }
            }
        }
    }

    #[test]
    fn resizing_and_zoom_preserve_the_reading_position() {
        let center = egui::vec2(0.5, 77.625);
        for height in [300.0, 601.0] {
            for zoom in [0.5, 1.25, 5.0] {
                let layout = Layout::new(egui::vec2(900.0, height), zoom, 200);
                assert!((layout.center(layout.offset(center)) - center).length() < 0.0001);
            }
        }
    }
}
