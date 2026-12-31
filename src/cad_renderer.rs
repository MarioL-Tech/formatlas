use std::{
    ops::Range,
    sync::{Arc, Mutex, Weak},
};

use eframe::{
    egui::{self, Pos2, Rect, Vec2, vec2},
    egui_glow::{CallbackFn, ShaderVersion},
    glow::{self, HasContext as _},
};
use glam::{Mat3, Quat, Vec3, Vec4};

use crate::{loaders::Job, mesh_files::TriangleMesh, step};

mod edges;
pub mod explode;
use edges::Edges;

pub enum CadMesh {
    Triangles(TriangleMesh),
    Step(step::Geometry),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Shaded,
    Edges,
    Wireframe,
}

#[derive(Default)]
pub struct Display {
    pub explosion: explode::Explosion,
    mode: Mode,
    monochrome: bool,
    edges: Option<Arc<Edges>>,
    pending: Option<(Job<Edges>, Arc<()>)>,
    error: Option<String>,
}

struct DrawStyle {
    monochrome: bool,
    lines: Option<(Arc<Edges>, bool)>,
    placements: Option<Arc<[explode::Placement]>>,
}

impl Display {
    pub fn toolbar(&mut self, ui: &mut egui::Ui, mesh: &Arc<CadMesh>) {
        let label = match self.mode {
            Mode::Shaded => "Shaded",
            Mode::Edges => "Shaded with edges",
            Mode::Wireframe => "Wireframe",
        };
        if ui.available_size_before_wrap().x < 150. {
            ui.end_row();
        }
        egui::ComboBox::from_id_salt("cad-display")
            .selected_text(label)
            .width(150.)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.mode, Mode::Shaded, "Shaded");
                ui.selectable_value(&mut self.mode, Mode::Edges, "Shaded with edges")
                    .on_hover_text("Outline open borders and sharp bends in the display mesh.");
                let wire = match mesh.as_ref() {
                    CadMesh::Step(_) => {
                        "Show front and back edges of the display mesh, omitting flat diagonals."
                    }
                    CadMesh::Triangles(_) => "Show all triangle edges, including back edges.",
                };
                ui.selectable_value(&mut self.mode, Mode::Wireframe, "Wireframe")
                    .on_hover_text(format!("{wire} Picking still uses the front surface."));
                if matches!(mesh.as_ref(), CadMesh::Step(g) if !g.colors.is_empty()) {
                    ui.separator();
                    ui.checkbox(&mut self.monochrome, "Uniform blue")
                        .on_hover_text("Use blue instead of saved colors in shaded views.");
                }
            })
            .response
            .on_hover_text(
                "Display style for this tab. Lines are visual guides, not CAD dimensions.",
            );
        if let Some(result) = self.pending.as_ref().and_then(|(job, _)| job.poll()) {
            self.pending = None;
            match result {
                Ok(edges) => self.edges = Some(Arc::new(edges)),
                Err(error) => {
                    self.error = Some(error);
                    self.mode = Mode::Shaded;
                }
            }
        }
        if self.mode != Mode::Shaded && self.edges.is_none() {
            if self.pending.is_none() {
                // Only one large sort at a time. A queued job must not
                // keep its model alive after the user closes the tab.
                static BUILD: Mutex<()> = Mutex::new(());
                let mesh = Arc::downgrade(mesh);
                self.error = None;
                // Other workers may still hold the mesh after the tab closes.
                // Only the pending display request owns this token.
                let lifetime = Arc::new(());
                let request = Arc::downgrade(&lifetime);
                let job = Job::spawn(ui.ctx(), move || {
                    let _guard = BUILD.lock().unwrap_or_else(|e| e.into_inner());
                    let mesh = mesh.upgrade().ok_or("Closed model.")?;
                    Edges::build(&mesh, || request.strong_count() == 0)
                });
                self.pending = Some((job, lifetime));
            }
            ui.spinner().on_hover_text("Preparing display edges…");
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }

    pub fn ready(&self) -> bool {
        (self.mode == Mode::Shaded || self.edges.is_some())
            && (!self.explosion.enabled || self.explosion.placements.is_some())
    }

    fn snapshot(&self) -> DrawStyle {
        DrawStyle {
            monochrome: self.monochrome,
            lines: self
                .edges
                .as_ref()
                .filter(|_| self.mode != Mode::Shaded)
                .map(|edges| (edges.clone(), self.mode == Mode::Wireframe)),
            placements: self.explosion.placements.clone(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct CadView {
    rect: Rect,
    rotation: Mat3,
    pan: Vec2,
    points_per_unit: f32,
    plane: Vec4,
}

impl CadView {
    pub fn new(rect: Rect, rotation: Quat, pan: Vec2, zoom: f32, plane: Vec4) -> Self {
        Self {
            rect,
            rotation: Mat3::from_quat(rotation),
            pan,
            points_per_unit: rect.width().min(rect.height()) * 0.44 * zoom,
            plane,
        }
    }

    pub fn project(self, point: Vec3) -> Pos2 {
        let point = self.rotation * point;
        self.rect.center() + self.pan + vec2(point.x, -point.y) * self.points_per_unit
    }

    fn projection(self) -> ([f32; 2], [f32; 2]) {
        let scale = 2.0 * self.points_per_unit;
        (
            [scale / self.rect.width(), scale / self.rect.height()],
            [
                2.0 * self.pan.x / self.rect.width(),
                -2.0 * self.pan.y / self.rect.height(),
            ],
        )
    }

    pub fn pick_ray(self, cursor: Pos2) -> (Vec3, Vec3) {
        let xy = (cursor - (self.rect.center() + self.pan)) / self.points_per_unit;
        let inverse = self.rotation.transpose();
        // The shader maps view Z onto clip depth as -Z * 0.5. Start at the
        // near plane and use a vector to the far plane, so hits have 0 <= t < 1.
        (
            inverse * Vec3::new(xy.x, -xy.y, 2.0),
            inverse * Vec3::new(0.0, 0.0, -4.0),
        )
    }

    pub fn snap_distance(self, points: f32) -> f32 {
        (points / self.points_per_unit).min(0.25)
    }
}

const VERTEX_SHADER: &str = "
in vec3 position;
in vec3 normal;
in vec4 saved_color;
uniform bool use_colors;
uniform mat3 rotation;
uniform vec2 scale;
uniform vec2 offset;
uniform vec4 placement;
uniform vec4 section_plane;
out float cut_distance;
out vec3 surface_normal;
out vec3 surface_color;
void main() {
    vec3 point = rotation * ((position + placement.xyz) * placement.w);
    gl_Position = vec4(point.xy * scale + offset, -point.z * 0.5, 1.0);
    surface_normal = rotation * normal;
    surface_color = use_colors && saved_color.a > 0.5 ? saved_color.rgb : vec3(0.49, 0.74, 0.90);
    cut_distance = dot(section_plane, vec4(position, 1.0));
}";
const FRAGMENT_SHADER: &str = "
in vec3 surface_normal;
in vec3 surface_color;
in float cut_distance;
uniform bool highlighted;
uniform int line_kind;
out vec4 color;
void main() {
    float width = fwidth(cut_distance);
    if (cut_distance > 0.0) discard;
    if (line_kind == 1 || line_kind == 2) {
        vec3 ink = line_kind == 1 ? vec3(0.055, 0.13, 0.21) : vec3(0.20, 0.57, 0.87);
        if (highlighted)
            ink = line_kind == 1 ? vec3(0.31, 0.15, 0.03) : vec3(1.0, 0.63, 0.14);
        color = vec4(ink, 1.0);
        return;
    }
    if (width > 0.0 && -cut_distance < 1.25 * width) {
        color = vec4(0.12, 0.90, 0.78, 1.0);
        return;
    }
    if (line_kind == 3) discard;
    vec3 light = normalize(vec3(0.25, 0.4, 0.88));
    float length_sq = dot(surface_normal, surface_normal);
    vec3 normal = surface_normal * inversesqrt(max(length_sq, 1e-12));
    float shade = 0.36 + 0.64 * abs(dot(normal, light));
    vec3 tint = highlighted ? vec3(1.0, 0.63, 0.14) : surface_color;
    color = vec4(tint * shade, 1.0);
}";

pub struct CadRenderer {
    program: glow::Program,
    vertices: glow::Buffer,
    colors: glow::Buffer,
    use_colors: Option<glow::UniformLocation>,
    indices: glow::Buffer,
    lines: glow::Buffer,
    array: glow::VertexArray,
    rotation: Option<glow::UniformLocation>,
    scale: Option<glow::UniformLocation>,
    offset: Option<glow::UniformLocation>,
    placement: Option<glow::UniformLocation>,
    highlighted: Option<glow::UniformLocation>,
    line_kind: Option<glow::UniformLocation>,
    section_plane: Option<glow::UniformLocation>,
    uploaded: Weak<CadMesh>,
    uploaded_lines: Weak<Edges>,
}

impl CadRenderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let version = ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("The STEP viewer requires OpenGL 3 or OpenGL ES 3.".into());
        }
        // eframe has made its context current before creating the app.
        unsafe {
            let program = program(gl, version)?;
            let array = gl
                .create_vertex_array()
                .inspect_err(|_| gl.delete_program(program))?;
            let vertices = gl.create_buffer().inspect_err(|_| {
                gl.delete_vertex_array(array);
                gl.delete_program(program);
            })?;
            let indices = gl.create_buffer().inspect_err(|_| {
                gl.delete_buffer(vertices);
                gl.delete_vertex_array(array);
                gl.delete_program(program);
            })?;
            let lines = gl.create_buffer().inspect_err(|_| {
                gl.delete_buffer(indices);
                gl.delete_buffer(vertices);
                gl.delete_vertex_array(array);
                gl.delete_program(program);
            })?;
            let colors = gl.create_buffer().inspect_err(|_| {
                gl.delete_buffer(lines);
                gl.delete_buffer(indices);
                gl.delete_buffer(vertices);
                gl.delete_vertex_array(array);
                gl.delete_program(program);
            })?;
            gl.bind_vertex_array(Some(array));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            for (index, offset) in [(0, 0), (1, 12)] {
                gl.vertex_attrib_pointer_f32(index, 3, glow::FLOAT, false, 24, offset);
                gl.enable_vertex_attrib_array(index);
            }
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(colors));
            gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, 4, 0);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(Self {
                program,
                vertices,
                colors,
                use_colors: gl.get_uniform_location(program, "use_colors"),
                indices,
                lines,
                array,
                rotation: gl.get_uniform_location(program, "rotation"),
                scale: gl.get_uniform_location(program, "scale"),
                offset: gl.get_uniform_location(program, "offset"),
                placement: gl.get_uniform_location(program, "placement"),
                highlighted: gl.get_uniform_location(program, "highlighted"),
                line_kind: gl.get_uniform_location(program, "line_kind"),
                section_plane: gl.get_uniform_location(program, "section_plane"),
                uploaded: Weak::new(),
                uploaded_lines: Weak::new(),
            })
        }
    }

    /// `visible` limits STEP draws to the given element ranges; `None` draws all.
    pub fn draw(
        renderer: &Arc<Mutex<Self>>,
        painter: &egui::Painter,
        mesh: &Arc<CadMesh>,
        view: CadView,
        selected: Option<Range<usize>>,
        visible: Option<Arc<[Range<usize>]>>,
        display: &Display,
    ) {
        let rect = view.rect;
        if !rect.is_positive() {
            return;
        }
        let renderer = Arc::clone(renderer);
        let mesh = Arc::clone(mesh);
        let style = display.snapshot();
        painter.add(egui::PaintCallback {
            rect,
            callback: Arc::new(CallbackFn::new(move |_, painter| {
                let mut renderer = renderer.lock().expect("CAD renderer lock");
                renderer.paint(
                    painter.gl(),
                    &mesh,
                    view,
                    selected.as_ref(),
                    visible.as_deref(),
                    &style,
                );
            })),
        });
    }

    /// Captures a zero-origin view with the same STEP visibility but no selection highlight.
    pub fn capture(
        &mut self,
        gl: &glow::Context,
        mesh: &Arc<CadMesh>,
        view: CadView,
        visible: Option<&[Range<usize>]>,
        display: &Display,
    ) -> Result<image::RgbImage, String> {
        let size = view.rect.size();
        let density = 1800.0 / size.x.max(size.y);
        let width = (size.x * density).round().max(1.0) as i32;
        let height = (size.y * density).round().max(1.0) as i32;
        let mut pixels = vec![0; (width * height * 3) as usize];

        // The native Glow backend has the context current during App::update.
        // Render into a separate color/depth target, never the UI framebuffer.
        unsafe {
            let target = gl.create_framebuffer()?;
            let color = gl
                .create_renderbuffer()
                .inspect_err(|_| gl.delete_framebuffer(target))?;
            let depth = gl.create_renderbuffer().inspect_err(|_| {
                gl.delete_renderbuffer(color);
                gl.delete_framebuffer(target);
            })?;
            let draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            let buffer = gl.get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
            for (id, format, attachment) in [
                (color, glow::RGBA8, glow::COLOR_ATTACHMENT0),
                (depth, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
            ] {
                gl.bind_renderbuffer(glow::RENDERBUFFER, Some(id));
                gl.renderbuffer_storage(glow::RENDERBUFFER, format, width, height);
                gl.framebuffer_renderbuffer(
                    glow::FRAMEBUFFER,
                    attachment,
                    glow::RENDERBUFFER,
                    Some(id),
                );
            }
            let complete =
                gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            if complete {
                // egui sets its own viewport and draw state before its next paint.
                gl.viewport(0, 0, width, height);
                gl.disable(glow::SCISSOR_TEST);
                gl.clear_buffer_f32_slice(glow::COLOR, 0, &[1.0; 4]);
                self.paint(gl, mesh, view, None, visible, &display.snapshot());
                let alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
                gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
                // RGBA/UNSIGNED_BYTE is the portable read format on GLES.
                let mut rgba = vec![0; (width * height * 4) as usize];
                gl.read_pixels(
                    0,
                    0,
                    width,
                    height,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut rgba)),
                );
                gl.pixel_store_i32(glow::PACK_ALIGNMENT, alignment);
                let stride = width as usize;
                for (src, dst) in rgba
                    .chunks_exact(stride * 4)
                    .rev()
                    .zip(pixels.chunks_exact_mut(stride * 3))
                {
                    for (rgba, rgb) in src.chunks_exact(4).zip(dst.chunks_exact_mut(3)) {
                        rgb.copy_from_slice(&rgba[..3]);
                    }
                }
            }
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, draw);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read);
            gl.bind_renderbuffer(glow::RENDERBUFFER, buffer);
            gl.delete_renderbuffer(depth);
            gl.delete_renderbuffer(color);
            gl.delete_framebuffer(target);
            if !complete {
                return Err("Could not create an offscreen CAD print target.".into());
            }
        }
        image::RgbImage::from_raw(width as u32, height as u32, pixels)
            .ok_or_else(|| "Could not capture the CAD view.".into())
    }

    fn paint(
        &mut self,
        gl: &glow::Context,
        mesh: &Arc<CadMesh>,
        view: CadView,
        selected: Option<&Range<usize>>,
        visible: Option<&[Range<usize>]>,
        style: &DrawStyle,
    ) {
        let lines = style.lines.as_ref();
        let colors = match mesh.as_ref() {
            CadMesh::Step(g) => g.colors.as_slice(),
            CadMesh::Triangles(_) => &[],
        };
        let ([sx, sy], [ox, oy]) = view.projection();
        let rotation = view.rotation.to_cols_array();
        // egui sets the callback viewport and scissor, and restores its own
        // draw state afterwards. Clear only the depth under the CAD viewport.
        unsafe {
            let current = Arc::downgrade(mesh);
            gl.bind_vertex_array(Some(self.array));
            if !self.uploaded.ptr_eq(&current) {
                if lines.is_none() {
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.lines));
                    gl.buffer_data_size(glow::ELEMENT_ARRAY_BUFFER, 0, glow::STATIC_DRAW);
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
                    self.uploaded_lines = Weak::new();
                }
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
                match &**mesh {
                    CadMesh::Step(geometry) => {
                        gl.buffer_data_u8_slice(
                            glow::ARRAY_BUFFER,
                            bytemuck::cast_slice(&geometry.vertices),
                            glow::STATIC_DRAW,
                        );
                        gl.buffer_data_u8_slice(
                            glow::ELEMENT_ARRAY_BUFFER,
                            bytemuck::cast_slice(&geometry.indices),
                            glow::STATIC_DRAW,
                        );
                    }
                    CadMesh::Triangles(mesh) => {
                        let packed: Vec<[f32; 6]> = mesh
                            .triangles
                            .iter()
                            .flat_map(|triangle| {
                                let [a, b, c] = triangle.map(|point| mesh.normalized(point));
                                let normal = (b - a).cross(c - a).normalize_or_zero();
                                [a, b, c].map(|p| [p.x, p.y, p.z, normal.x, normal.y, normal.z])
                            })
                            .collect();
                        gl.buffer_data_u8_slice(
                            glow::ARRAY_BUFFER,
                            bytemuck::cast_slice(&packed),
                            glow::STATIC_DRAW,
                        );
                        gl.buffer_data_size(glow::ELEMENT_ARRAY_BUFFER, 0, glow::STATIC_DRAW);
                    }
                }
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.colors));
                if colors.is_empty() {
                    gl.disable_vertex_attrib_array(2);
                    gl.buffer_data_size(glow::ARRAY_BUFFER, 0, glow::STATIC_DRAW);
                } else {
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        bytemuck::cast_slice(colors),
                        glow::STATIC_DRAW,
                    );
                    gl.enable_vertex_attrib_array(2);
                }
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
                self.uploaded = current;
            }
            gl.enable(glow::DEPTH_TEST);
            gl.depth_mask(true);
            gl.depth_func(glow::LESS);
            gl.clear_depth_f32(1.0);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.program));
            gl.uniform_1_i32(
                self.use_colors.as_ref(),
                i32::from(!colors.is_empty() && !style.monochrome),
            );
            gl.uniform_matrix_3_f32_slice(self.rotation.as_ref(), false, &rotation);
            gl.uniform_2_f32(self.scale.as_ref(), sx, sy);
            gl.uniform_2_f32(self.offset.as_ref(), ox, oy);
            gl.uniform_4_f32_slice(self.section_plane.as_ref(), &view.plane.to_array());
            let count = match &**mesh {
                CadMesh::Step(g) => g.indices.len(),
                CadMesh::Triangles(g) => g.triangles.len() * 3,
            };
            let ranges = || {
                let mut placements = style.placements.as_deref();
                step_draw_ranges(count, selected, visible).flat_map(move |(range, highlighted)| {
                    explode::pieces(range, &mut placements)
                        .map(move |(range, placement)| (range, highlighted, placement))
                })
            };
            let draw = |primitive, range: Range<usize>| {
                gl.draw_elements(
                    primitive,
                    range.len() as i32,
                    glow::UNSIGNED_INT,
                    (range.start * size_of::<u32>()) as i32,
                );
            };
            let wire = matches!(lines, Some((_, true)));
            // Even in wireframe, keep the turquoise section trace. The
            // cut pass discards the rest of the surface, including depth.
            if !wire || view.plane != Vec4::ZERO {
                if lines.is_some() && !wire {
                    gl.enable(glow::POLYGON_OFFSET_FILL);
                    gl.polygon_offset(1., 1.);
                }
                gl.uniform_1_i32(self.line_kind.as_ref(), if wire { 3 } else { 0 });
                for (range, highlighted, placement) in ranges() {
                    gl.uniform_4_f32_slice(self.placement.as_ref(), &placement.to_array());
                    gl.uniform_1_i32(self.highlighted.as_ref(), i32::from(highlighted));
                    match &**mesh {
                        CadMesh::Step(_) => draw(glow::TRIANGLES, range),
                        CadMesh::Triangles(_) => gl.draw_arrays(glow::TRIANGLES, 0, count as i32),
                    }
                }
                if lines.is_some() && !wire {
                    gl.disable(glow::POLYGON_OFFSET_FILL);
                    gl.polygon_offset(0., 0.);
                }
            }
            if let Some((edges, wire)) = lines {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.lines));
                let current = Arc::downgrade(edges);
                if !self.uploaded_lines.ptr_eq(&current) {
                    gl.buffer_data_u8_slice(
                        glow::ELEMENT_ARRAY_BUFFER,
                        bytemuck::cast_slice(&edges.indices),
                        glow::STATIC_DRAW,
                    );
                    self.uploaded_lines = current;
                }
                gl.uniform_1_i32(self.line_kind.as_ref(), if *wire { 2 } else { 1 });
                let mut pass = edges.pass();
                for (range, highlighted, placement) in ranges() {
                    gl.uniform_4_f32_slice(self.placement.as_ref(), &placement.to_array());
                    gl.uniform_1_i32(self.highlighted.as_ref(), i32::from(highlighted));
                    for lines in pass.ranges(range, *wire) {
                        draw(glow::LINES, lines);
                    }
                }
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices));
            }
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        // eframe calls on_exit while the context is still current.
        unsafe {
            gl.delete_buffer(self.vertices);
            gl.delete_buffer(self.colors);
            gl.delete_buffer(self.indices);
            gl.delete_buffer(self.lines);
            gl.delete_vertex_array(self.array);
            gl.delete_program(self.program);
        }
    }
}

/// Consume ordered, disjoint runs of complete leaves. Start each draw
/// pass or pick with the full slice, including hidden leaves.
fn take_leaves<'a, T>(
    rows: &mut &'a [T],
    range: &Range<usize>,
    start: impl Fn(&T) -> usize,
) -> &'a [T] {
    // Short alternating runs are common with visibility masks. Keep
    // logarithmic lookup for large gaps (e.g. isolating the last part).
    let advance = |rows: &[T], target| {
        if rows.get(16).is_some_and(|p| start(p) < target) {
            rows.partition_point(|p| start(p) < target)
        } else {
            rows.iter().take_while(|p| start(p) < target).count()
        }
    };
    *rows = &rows[advance(rows, range.start)..];
    let (selected, rest) = rows.split_at(advance(rows, range.end));
    *rows = rest;
    selected
}

fn step_draw_ranges(
    index_count: usize,
    selected: Option<&Range<usize>>,
    visible: Option<&[Range<usize>]>,
) -> impl Iterator<Item = (Range<usize>, bool)> {
    let selected = selected
        .filter(|range| {
            !range.is_empty()
                && range.end <= index_count
                && range.start.is_multiple_of(3)
                && range.end.is_multiple_of(3)
        })
        .cloned()
        .unwrap_or(index_count..index_count);
    visible
        .is_none()
        .then_some(0..index_count)
        .into_iter()
        .chain(visible.unwrap_or_default().iter().cloned())
        .flat_map(move |range| {
            let start = selected.start.clamp(range.start, range.end);
            let end = selected.end.clamp(range.start, range.end);
            [
                (range.start..start, false),
                (start..end, true),
                (end..range.end, false),
            ]
        })
        .filter(|(range, _)| !range.is_empty())
}

fn program(gl: &glow::Context, version: ShaderVersion) -> Result<glow::Program, String> {
    let prefix = format!(
        "{}{}",
        version.version_declaration(),
        if version.is_embedded() {
            "precision highp float;\n"
        } else {
            ""
        }
    );
    // Called only during initialization, with the GL context current.
    unsafe {
        let program = gl.create_program()?;
        for (kind, source) in [
            (glow::VERTEX_SHADER, VERTEX_SHADER),
            (glow::FRAGMENT_SHADER, FRAGMENT_SHADER),
        ] {
            let shader = gl
                .create_shader(kind)
                .inspect_err(|_| gl.delete_program(program))?;
            gl.shader_source(shader, &format!("{prefix}{source}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let error = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                gl.delete_program(program);
                return Err(error);
            }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.bind_attrib_location(program, 0, "position");
        gl.bind_attrib_location(program, 1, "normal");
        gl.bind_attrib_location(program, 2, "saved_color");
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            let error = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(error);
        }
        Ok(program)
    }
}

#[cfg(test)]
mod tests {
    use super::step_draw_ranges;

    #[test]
    fn hidden_selection_adds_no_draws() {
        let draws = step_draw_ranges(18, Some(&(6..12)), Some(&[0..6, 12..18])).collect::<Vec<_>>();
        assert_eq!(draws, [(0..6, false), (12..18, false)]);
    }

    #[test]
    fn splits_selection_across_visible_ranges() {
        let draws = step_draw_ranges(30, Some(&(6..18)), Some(&[3..12, 15..24, 27..30]))
            .collect::<Vec<_>>();
        assert_eq!(
            draws,
            [
                (3..6, false),
                (6..12, true),
                (15..18, true),
                (18..24, false),
                (27..30, false),
            ]
        );
    }

    #[test]
    fn highlights_all_visible_ranges_when_fully_selected() {
        let draws = step_draw_ranges(18, Some(&(0..18)), Some(&[0..6, 12..18])).collect::<Vec<_>>();
        assert_eq!(draws, [(0..6, true), (12..18, true)]);
    }

    #[test]
    fn draws_only_visible_ranges_without_selection() {
        let draws = step_draw_ranges(18, None, Some(&[0..6, 12..18])).collect::<Vec<_>>();
        assert_eq!(draws, [(0..6, false), (12..18, false)]);
    }

    #[test]
    fn unfiltered_draws_cover_the_whole_mesh() {
        let draws = step_draw_ranges(18, Some(&(6..12)), None).collect::<Vec<_>>();
        assert_eq!(draws, [(0..6, false), (6..12, true), (12..18, false)]);
        assert_eq!(
            step_draw_ranges(18, None, None).next(),
            Some((0..18, false))
        );
    }

    #[test]
    fn empty_visibility_draws_nothing() {
        assert_eq!(step_draw_ranges(18, Some(&(0..18)), Some(&[])).next(), None);
        assert_eq!(step_draw_ranges(0, None, None).next(), None);
    }
}
