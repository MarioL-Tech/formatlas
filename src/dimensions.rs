use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
};

use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use glam::{DVec3, Vec3};

use crate::{
    cad_renderer::{CadMesh, CadView},
    loaders::{Job, LoadResult},
    measurements::{self, Pins},
    step::{LengthUnit, MeasureSource},
};

mod angle;
mod hover;
mod mesh;
use angle::{Angle, Reference};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Auto,
    Vertices,
    Edge,
    Faces,
    Round,
    Angle,
    Centers,
    Thickness,
    Area,
    Properties,
    Bounds,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Vertices => "Vertex distance",
            Self::Edge => "Edge length",
            Self::Faces => "Face distance",
            Self::Round => "Diameter / radius",
            Self::Angle => "Angle",
            Self::Centers => "Center distance",
            Self::Thickness => "Wall thickness",
            Self::Area => "Face area",
            Self::Properties => "Area / volume",
            Self::Bounds => "Overall size",
        }
    }

    fn prompt(self, first: bool) -> &'static str {
        match self {
            Self::Auto if first => Self::Faces.prompt(true),
            Self::Auto => "Click a face, edge, or round feature",
            Self::Vertices => "Click just inside the first mesh vertex",
            Self::Edge => "Click just inside a CAD edge",
            Self::Faces if first => "Click the second face; you can rotate the model first",
            Self::Faces => "Click the first face",
            Self::Round => "Click a cylinder, sphere, or just inside a circular rim",
            Self::Angle if first => "Click the second flat face or straight edge",
            Self::Angle => "Click the first flat face or straight edge",
            Self::Centers if first => "Pick a second, parallel rim or cylinder",
            Self::Centers => "Pick the first circular rim or cylindrical wall",
            Self::Thickness => "Click inside a face to measure inward along its normal",
            Self::Area => "Click a face to measure its trimmed area",
            Self::Properties | Self::Bounds => "",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Ray(Vec3, Vec3);

impl std::fmt::Display for Ray {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self(a, b) = self;
        write!(out, "{} {} {} {} {} {}", a.x, a.y, a.z, b.x, b.y, b.z)
    }
}

#[derive(Clone)]
struct Reading {
    text: String,
    label: Option<String>,
    marks: Marks,
}

#[derive(Clone)]
enum Marks {
    FirstFace(Vec3),
    FaceArea(Vec3),
    Properties(Vec3),
    FirstVertex {
        vertex: Vec3,
        at: Vec3,
    },
    AngleReference(Reference),
    Angle(Box<Angle>),
    Center(Arc<Center>),
    Centers([Arc<Center>; 2]),
    Edge {
        at: Vec3,
        path: Vec<Vec3>,
    },
    Radius {
        center: Vec3,
        at: Vec3,
        rim: Vec<Vec3>,
    },
    Between([Vec3; 2]),
    Bounds([Vec3; 2]),
}

struct Center {
    // Only the original axis point and direction enter the dimension.
    point: DVec3,
    direction: DVec3,
    unit: LengthUnit,
    at: Vec3,
    rim: Vec<Vec3>,
}

impl Reading {
    fn centers(first: &Arc<Center>, second: &Arc<Center>) -> LoadResult<Self> {
        if first.direction.cross(second.direction).length() > 1e-9 {
            return Err("Axes aren't parallel. Pick a parallel rim or cylinder.".into());
        }
        let distance = (second.point - first.point).cross(first.direction).length();
        if !distance.is_finite() {
            return Err(INVALID.into());
        }
        if distance <= 1e-7 {
            return Err("Same axis. Pick a different rim or cylinder.".into());
        }
        let size = format!("{} {}", number(distance), first.unit.label());
        Ok(Self {
            text: format!("Center distance: {size}"),
            label: Some(size),
            marks: Marks::Centers([first.clone(), second.clone()]),
        })
    }

    fn angle(first: Reference, second: Reference) -> Self {
        let guide = Angle::between(first, second);
        let value = format!("{}°", number(guide.degrees));
        let mut text = format!("Angle: {value}");
        if (guide.degrees - 90.0).abs() > 0.000_001 {
            text.push_str(&format!(
                " · Supplement: {}°",
                number(180.0 - guide.degrees)
            ));
        }
        Self {
            text,
            label: Some(value),
            marks: Marks::Angle(Box::new(guide)),
        }
    }
}

fn number(value: f64) -> String {
    if value != 0.0 && !(0.000_1..1e8).contains(&value.abs()) {
        format!("{value:.6e}")
    } else {
        format!("{value:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}

const INVALID: &str = "Invalid dimension response from Open Cascade.";

struct Fields<'a>(std::str::SplitAsciiWhitespace<'a>);

impl Fields<'_> {
    fn number(&mut self) -> LoadResult<f64> {
        self.0
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(|| INVALID.into())
    }

    fn length(&mut self) -> LoadResult<f64> {
        let value = self.number()?;
        if value < 0.0 {
            return Err(INVALID.into());
        }
        Ok(value)
    }

    fn vector(&mut self) -> LoadResult<DVec3> {
        Ok(DVec3::new(self.number()?, self.number()?, self.number()?))
    }

    fn point(&mut self) -> LoadResult<Vec3> {
        let p = self.vector()?.as_vec3();
        if !p.is_finite() {
            return Err(INVALID.into());
        }
        Ok(p)
    }

    fn path(&mut self) -> LoadResult<Vec<Vec3>> {
        let count = self
            .0
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|count| (2..=49).contains(count))
            .ok_or(INVALID)?;
        (0..count).map(|_| self.point()).collect()
    }

    fn angle_reference(&mut self) -> LoadResult<Reference> {
        let edge = match self.0.next() {
            Some("edge") => true,
            Some("plane") => false,
            _ => return Err(INVALID.into()),
        };
        let at = self.point()?;
        let direction = self.vector()?.try_normalize().ok_or(INVALID)?;
        let edge = if edge {
            Some([self.point()?, self.point()?])
        } else {
            None
        };
        Ok(Reference {
            at,
            direction,
            edge,
        })
    }
}

fn parse(tool: Tool, line: &str, unit: LengthUnit) -> LoadResult<Reading> {
    let label = unit.label();
    let mut fields = Fields(
        line.strip_prefix("ok ")
            .ok_or(INVALID)?
            .split_ascii_whitespace(),
    );
    let tool = if tool == Tool::Auto {
        match fields.0.next() {
            Some("edge") => Tool::Edge,
            Some("round") => Tool::Round,
            Some("face") => Tool::Auto,
            _ => return Err(INVALID.into()),
        }
    } else {
        tool
    };
    let (text, label, marks) = match tool {
        Tool::Vertices => return Err(INVALID.into()),
        Tool::Auto => (
            Tool::Faces.prompt(true).into(),
            None,
            Marks::FirstFace(fields.point()?),
        ),
        Tool::Angle => (
            Tool::Angle.prompt(true).into(),
            None,
            Marks::AngleReference(fields.angle_reference()?),
        ),
        Tool::Edge => {
            let size = format!("{} {label}", number(fields.length()?));
            let at = fields.point()?;
            (
                format!("Length: {size}"),
                Some(size),
                Marks::Edge {
                    at,
                    path: fields.path()?,
                },
            )
        }
        Tool::Area | Tool::Properties => {
            let area = fields.length()?;
            if area == 0.0 {
                return Err(INVALID.into());
            }
            let size = format!("{} {label}²", number(area));
            if tool == Tool::Area {
                (
                    format!("Face area: {size}"),
                    Some(size),
                    Marks::FaceArea(fields.point()?),
                )
            } else {
                let volume = fields.length()?;
                if volume == 0.0 {
                    return Err(INVALID.into());
                }
                let volume = format!("{} {label}³", number(volume));
                (
                    format!("Area: {size} · Volume: {volume}"),
                    Some(format!("{size} · {volume}")),
                    Marks::Properties(fields.point()?),
                )
            }
        }
        Tool::Faces | Tool::Thickness => {
            let size = format!("{} {label}", number(fields.length()?));
            let name = if tool == Tool::Thickness {
                "Local thickness"
            } else {
                "Minimum distance"
            };
            (
                format!("{name}: {size}"),
                Some(size),
                Marks::Between([fields.point()?, fields.point()?]),
            )
        }
        Tool::Centers => {
            let point = fields.vector()?;
            let direction = fields.vector()?.try_normalize().ok_or(INVALID)?;
            // Same guide as diameter/radius, prefixed with the native axis.
            let _radius = fields.length()?;
            let at = fields.point()?;
            let _picked = fields.point()?;
            (
                Tool::Centers.prompt(true).into(),
                None,
                Marks::Center(Arc::new(Center {
                    point,
                    direction,
                    unit,
                    at,
                    rim: fields.path()?,
                })),
            )
        }
        Tool::Round => {
            let radius = fields.length()?;
            if !(radius * 2.0).is_finite() {
                return Err(INVALID.into());
            }
            let text = format!(
                "Diameter: {} {label} · Radius: {} {label}",
                number(radius * 2.0),
                number(radius)
            );
            let size = format!("R {} {label}", number(radius));
            let center = fields.point()?;
            let at = fields.point()?;
            (
                text,
                Some(size),
                Marks::Radius {
                    center,
                    at,
                    rim: fields.path()?,
                },
            )
        }
        Tool::Bounds => {
            let [x, y, z] = [
                number(fields.length()?),
                number(fields.length()?),
                number(fields.length()?),
            ];
            let min = fields.point()?;
            let max = fields.point()?;
            if !min.cmple(max).all() {
                return Err(INVALID.into());
            }
            (
                format!("X {x} × Y {y} × Z {z} {label}"),
                Some(format!("{x} × {y} × {z} {label}")),
                Marks::Bounds([min, max]),
            )
        }
    };
    if fields.0.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(Reading { text, label, marks })
}

struct Session {
    visible: Arc<str>,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Session {
    fn start(source: &MeasureSource) -> LoadResult<Self> {
        let mut child = Command::new("formatlas-step-mesh")
            .arg("--measure")
            .args(source.format.options())
            .arg(&source.path)
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("Could not start CAD measurements: {error}"))?;
        let mut session = Self {
            visible: Arc::default(),
            // Both handles exist because both were explicitly piped.
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        // CAD transfer can print diagnostics before the protocol header.
        for _ in 0..128 {
            if let Some(scale) = session
                .line(8192)?
                .trim_end()
                .strip_prefix("formatlas-dimensions-v4 ")
            {
                let agrees = scale.parse::<f64>().is_ok_and(|scale| {
                    scale.is_finite() && (scale / source.scale - 1.0).abs() <= 1e-10
                });
                return if agrees {
                    Ok(session)
                } else {
                    Err(
                        "The measurement geometry does not match the preview. Reopen the CAD file."
                            .into(),
                    )
                };
            }
        }
        Err("Incompatible CAD measurement helper. Rebuild Formatlas.".into())
    }

    fn line(&mut self, limit: usize) -> LoadResult<String> {
        let mut line = String::new();
        let length = (&mut self.output)
            .take(limit as u64 + 1)
            .read_line(&mut line)
            .map_err(|error| format!("Could not read the CAD measurement: {error}"))?;
        if length == 0 {
            return Err("The CAD measurement helper stopped. Make sure the file still opens and the helper is up to date.".into());
        }
        if length > limit || !line.ends_with('\n') {
            return Err("Invalid response from the CAD measurement helper.".into());
        }
        Ok(line)
    }

    fn query(&mut self, command: &str) -> LoadResult<String> {
        writeln!(self.input, "{command}")
            .map_err(|error| format!("Could not send the CAD measurement: {error}"))?;
        self.line(if command.starts_with("hover ") {
            65536
        } else {
            8192
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Only workers lock the session. A click during the initial CAD import
// shares the import with the outstanding highlight instead of opening twice.
#[derive(Clone, Default)]
struct SharedSession {
    worker: Arc<Mutex<Option<Session>>>,
    visible: Arc<str>,
}

fn component_fields<'a>(line: &'a str, prefix: &str, count: usize) -> LoadResult<Fields<'a>> {
    let mut fields = Fields(
        line.strip_prefix(prefix)
            .ok_or(INVALID)?
            .split_ascii_whitespace(),
    );
    if fields.0.next().and_then(|s| s.parse().ok()) != Some(count) {
        return Err(INVALID.into());
    }
    Ok(fields)
}

fn component_bounds(line: &str, count: usize) -> LoadResult<[DVec3; 2]> {
    let mut fields = component_fields(line, "ok bounds ", count)?;
    // Keep both corners in assembly coordinates and double precision. The
    // normalized f32 points used to draw Overall size have a different origin.
    let min = fields.vector()?;
    let max = fields.vector()?;
    let size = max - min;
    if !min.cmple(max).all() || !size.is_finite() || fields.0.next().is_some() {
        return Err(INVALID.into());
    }
    Ok([min, max])
}

fn assembly_point(point: DVec3, unit: LengthUnit) -> String {
    let [x, y, z] = point.to_array().map(|value| {
        if value == 0.0 {
            "0".into()
        } else if value.abs() >= 1e8 {
            // Scientific notation with six decimals can hide the entire span.
            value.to_string()
        } else {
            number(value)
        }
    });
    format!("X {x}  Y {y}  Z {z} {}", unit.label())
}

fn component_size([min, max]: [DVec3; 2], unit: LengthUnit) -> String {
    let label = unit.label();
    let [x, y, z] = (max - min).to_array().map(number);
    format!(
        "X {x} × Y {y} × Z {z} {label}\nMin: {}\nMax: {}",
        assembly_point(min, unit),
        assembly_point(max, unit)
    )
}

fn component_solids(
    line: &str,
    count: usize,
    unit: LengthUnit,
    [min, max]: [DVec3; 2],
) -> LoadResult<String> {
    let mut fields = component_fields(line, "ok solids ", count)?;
    let area = fields.length()?;
    let volume = fields.length()?;
    let center = fields.vector()?;
    if area == 0.0
        || volume == 0.0
        || !center.cmple(max).all()
        || !min.cmple(center).all()
        || fields.0.next().is_some()
    {
        return Err(INVALID.into());
    }
    let label = unit.label();
    let heading = if count > 1 {
        format!("Sum of {count} solids (overlaps counted per solid)\n")
    } else {
        String::new()
    };
    Ok(format!(
        "{heading}Area: {} {label}² · Volume: {} {label}³\nVolume center: {}",
        number(area),
        number(volume),
        assembly_point(center, unit)
    ))
}

impl SharedSession {
    fn component_properties(&self, source: &MeasureSource, unit: LengthUnit) -> LoadResult<String> {
        let count = self.visible.bytes().filter(|&b| b == b'1').count();
        if count == 0 {
            return Ok(parse(Tool::Bounds, &self.request(source, "bounds")?, unit)?.text);
        }
        let bounds = component_bounds(&self.request(source, "component-bounds")?, count)?;
        let other = match self.request(source, "component-properties") {
            Ok(reply) => component_solids(&reply, count, unit, bounds)?,
            Err(message) => {
                source.verify()?;
                if count > 1 {
                    format!("No sum. {message}")
                } else {
                    message
                }
            }
        };
        Ok(format!("{}\n{other}", component_size(bounds, unit)))
    }

    fn request(&self, source: &MeasureSource, command: &str) -> LoadResult<String> {
        let mut slot = self
            .worker
            .lock()
            .map_err(|_| "The CAD measurement worker stopped.")?;
        source.verify()?;
        let mut session = match slot.take() {
            Some(session) => session,
            None => Session::start(source)?,
        };
        // Each job snapshots its own filter. A late hover must never change
        // the geometry used by a subsequent measurement.
        if self.visible != session.visible {
            let mask = if self.visible.is_empty() {
                "all"
            } else {
                &self.visible
            };
            if session.query(&format!("visible {mask}"))?.trim_end() != "ok" {
                return Err("Cannot match the visible STEP components. Reopen the file.".into());
            }
            session.visible = self.visible.clone();
        }
        let response = session.query(command)?;
        source.verify()?;
        *slot = Some(session);
        match response.trim_end().strip_prefix("error ") {
            Some(error) => Err(error.into()),
            None => Ok(response),
        }
    }
}

#[derive(Default)]
pub struct Dimensions {
    tool: Option<Tool>,
    first: Option<Ray>,
    first_angle: Option<Reference>,
    first_center: Option<Reading>,
    first_vertex: Option<Vec3>,
    session: SharedSession,
    hover: hover::Hover,
    pending: Option<Pending>,
    result: Option<LoadResult<Reading>>,
    pins: Pins<(Arc<str>, Reading)>,
}

struct Pending {
    job: Job<Reading>,
    auto_ray: Option<Ray>,
}

impl Dimensions {
    /// Share the imported CAD model, not the measurement tool's active filter.
    pub fn component_properties(
        &self,
        ctx: &egui::Context,
        source: &MeasureSource,
        unit: LengthUnit,
        mask: String,
    ) -> Job<String> {
        let mut session = self.session.clone();
        session.visible = mask.into();
        let source = source.clone();
        Job::spawn(ctx, move || session.component_properties(&source, unit))
    }

    pub fn set_visibility(&mut self, mask: String) {
        self.pending = None;
        self.hover = hover::Hover::default();
        self.select(None);
        self.session.visible = mask.into();
    }

    pub fn active(&self) -> bool {
        self.tool.is_some()
    }

    pub fn picking(&self) -> bool {
        self.tool
            .is_some_and(|tool| !matches!(tool, Tool::Bounds | Tool::Properties))
            && self.pending.is_none()
    }

    fn poll(&mut self) {
        if let Some(pending) = &self.pending
            && let Some(result) = pending.job.poll()
        {
            let auto_ray = pending.auto_ray;
            self.pending = None;
            self.result = Some(result.and_then(|reading| {
                match reading.marks {
                    Marks::FirstFace(_) => self.first = auto_ray,
                    Marks::FirstVertex { vertex, .. } => self.first_vertex = Some(vertex),
                    Marks::Between(_) => self.first_vertex = None,
                    Marks::AngleReference(reference) => {
                        if let Some(first) = self.first_angle.take() {
                            return Ok(Reading::angle(first, reference));
                        }
                        self.first_angle = Some(reference);
                    }
                    Marks::Center(ref center) => {
                        if let Some(Reading {
                            marks: Marks::Center(first),
                            ..
                        }) = &self.first_center
                        {
                            let pair = Reading::centers(first, center)?;
                            self.first_center = None;
                            return Ok(pair);
                        }
                        self.first_center = Some(reading.clone());
                    }
                    _ => {}
                }
                Ok(reading)
            }));
        }
    }

    fn measure_model(&mut self, ctx: &egui::Context, geometry: &CadMesh, tool: Tool) {
        match geometry {
            CadMesh::Step(model) => {
                if let Some(source) = &model.measure_source {
                    self.start(
                        ctx,
                        source,
                        model.length_unit,
                        tool,
                        if tool == Tool::Properties {
                            "properties"
                        } else {
                            "bounds"
                        }
                        .into(),
                        None,
                    );
                }
            }
            CadMesh::Triangles(mesh) => self.result = Some(Ok(mesh::bounds(mesh))),
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, geometry: &CadMesh) {
        let tools: &[Tool] = match geometry {
            CadMesh::Step(model) if model.measure_source.is_some() => &[
                Tool::Auto,
                Tool::Edge,
                Tool::Faces,
                Tool::Round,
                Tool::Angle,
                Tool::Centers,
                Tool::Thickness,
                Tool::Area,
                Tool::Properties,
                Tool::Bounds,
            ],
            CadMesh::Step(_) => return,
            CadMesh::Triangles(_) => &[Tool::Vertices, Tool::Edge, Tool::Angle, Tool::Bounds],
        };
        let on_mesh = matches!(geometry, CadMesh::Triangles(_));
        self.poll();
        // The enabled group starts a child UI. Move it to the next toolbar
        // row rather than wrapping Measure one letter at a time.
        let needed = if self.active() {
            260.
        } else if on_mesh {
            120.
        } else {
            80.
        };
        if ui.available_size_before_wrap().x < needed {
            ui.end_row();
        }
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            if ui
                .selectable_label(
                    self.tool.is_some(),
                    if on_mesh { "Measure mesh" } else { "Measure" },
                )
                .clicked()
            {
                self.select(self.tool.is_none().then_some(tools[0]));
            }
            if let Some(active) = self.tool {
                ui.menu_button(active.label(), |ui| {
                    for &tool in tools {
                        if ui
                            .selectable_label(Some(tool) == self.tool, tool.label())
                            .clicked()
                        {
                            self.select(Some(tool));
                            if matches!(tool, Tool::Bounds | Tool::Properties) {
                                self.measure_model(ui.ctx(), geometry, tool);
                            }
                            ui.close();
                        }
                    }
                    if ui.button("Clear measurement").clicked() {
                        self.select(Some(active));
                        ui.close();
                    }
                });
            }
        });
        let current = self
            .result
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .filter(|reading| reading.label.is_some())
            .map(|reading| (self.session.visible.clone(), reading.clone()));
        if self
            .pins
            .toolbar(ui, current.as_ref(), |(_, reading)| &reading.text)
        {
            self.result = None;
        }
        match &self.result {
            Some(Ok(reading)) if matches!(reading.marks, Marks::Properties(_)) => {
                // Wrap between the two quantities, not between a value and its unit.
                for part in reading.text.split(" · ") {
                    ui.add(egui::Label::new(egui::RichText::new(part).strong()).extend());
                }
            }
            Some(Ok(reading)) => {
                ui.strong(&reading.text);
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            None if self.pending.is_some() => {
                ui.spinner();
                ui.weak(if on_mesh {
                    "Measuring mesh…"
                } else {
                    "Measuring CAD geometry…"
                });
            }
            None => {
                if let Some(tool) = self.tool {
                    ui.weak(match (on_mesh, tool) {
                        (true, Tool::Edge) => "Click just inside a triangle edge",
                        (true, Tool::Angle) => "Click the first triangle edge",
                        _ => tool.prompt(self.first.is_some()),
                    });
                }
            }
        }
    }

    fn select(&mut self, tool: Option<Tool>) {
        self.tool = tool;
        self.result = None;
        self.first = None;
        self.first_angle = None;
        self.first_center = None;
        self.first_vertex = None;
    }

    pub fn pick(&mut self, ui: &egui::Ui, geometry: &Arc<CadMesh>, view: CadView, at: egui::Pos2) {
        let Some(tool) = self.tool.filter(|_| self.picking()) else {
            return;
        };
        let (origin, direction) = view.pick_ray(at);
        let ray = Ray(origin, direction);
        let snap = view.snap_distance(10.0);
        let CadMesh::Step(model) = geometry.as_ref() else {
            let geometry = Arc::clone(geometry);
            let first = self.first_vertex;
            self.result = None;
            let job = Job::spawn(ui.ctx(), move || {
                let CadMesh::Triangles(triangles) = geometry.as_ref() else {
                    return Err("Not a triangle mesh.".into());
                };
                mesh::pick(triangles, tool, ray, snap, first)
            });
            self.pending = Some(Pending {
                job,
                auto_ray: None,
            });
            ui.ctx().request_repaint();
            return;
        };
        let Some(source) = &model.measure_source else {
            return;
        };
        let (tool, command, auto_ray) = match tool {
            Tool::Auto => match self.first.take() {
                Some(first) => (Tool::Faces, format!("faces {first} {ray}"), None),
                None => (tool, format!("auto {ray} {snap}"), Some(ray)),
            },
            Tool::Edge => (tool, format!("edge {ray} {snap}"), None),
            Tool::Round => (tool, format!("round {ray} {snap}"), None),
            Tool::Angle => (tool, format!("angle {ray} {snap}"), None),
            Tool::Centers => (tool, format!("center {ray} {snap}"), None),
            Tool::Thickness => (tool, format!("thickness {ray}"), None),
            Tool::Area => (tool, format!("area {ray}"), None),
            Tool::Faces => {
                if let Some(first) = self.first.take() {
                    (tool, format!("faces {first} {ray}"), None)
                } else {
                    self.first = Some(ray);
                    self.result = None;
                    ui.ctx().request_repaint();
                    return;
                }
            }
            Tool::Bounds | Tool::Properties | Tool::Vertices => return,
        };
        self.start(ui.ctx(), source, model.length_unit, tool, command, auto_ray);
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        source: &MeasureSource,
        unit: LengthUnit,
        tool: Tool,
        command: String,
        auto_ray: Option<Ray>,
    ) {
        let source = source.clone();
        let session = self.session.clone();
        self.result = None;
        let job = Job::spawn(ctx, move || {
            let response = session.request(&source, &command)?;
            parse(tool, &response, unit)
        });
        self.pending = Some(Pending { job, auto_ray });
        ctx.request_repaint();
    }

    pub fn paint(&mut self, ui: &egui::Ui, painter: &egui::Painter, view: CadView) {
        self.hover.paint(painter, view);
        for ((mask, reading), pin) in self.pins.iter_mut() {
            if mask == &self.session.visible {
                reading.paint(ui, painter, view, Some(pin));
            }
        }
        if let Some(Ok(reading)) = &self.result {
            reading.paint(ui, painter, view, None);
        } else if let Some(first) = &self.first_center {
            // A missed or incompatible second pick leaves the first selected.
            first.paint(ui, painter, view, None);
        }
    }
}

impl Reading {
    fn paint(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        view: CadView,
        pin: Option<&mut measurements::Annotation>,
    ) {
        let dot = |point| {
            painter.circle(
                view.project(point),
                3.5,
                Color32::GOLD,
                Stroke::new(1.0, Color32::BLACK),
            );
        };
        let guide = |points: &[Vec3]| {
            let path: Vec<Pos2> = points.iter().map(|&point| view.project(point)).collect();
            painter.add(Shape::line(path.clone(), Stroke::new(4.0, Color32::BLACK)));
            painter.add(Shape::line(path, Stroke::new(2.0, Color32::GOLD)));
        };
        let reference_mark = |reference: &Reference| {
            if let Some(edge) = reference.edge {
                guide(&edge);
            }
            dot(reference.at);
        };
        let anchor = match &self.marks {
            Marks::FaceArea(at) => {
                dot(*at);
                *at
            }
            Marks::Properties(at) => *at,
            Marks::FirstFace(at) | Marks::FirstVertex { at, .. } => {
                dot(*at);
                return;
            }
            Marks::AngleReference(reference) => {
                reference_mark(reference);
                return;
            }
            Marks::Center(center) => {
                guide(&center.rim);
                dot(center.at);
                return;
            }
            Marks::Centers([a, b]) => {
                guide(&a.rim);
                guide(&b.rim);
                // Project the second center onto the first section plane.
                let axis = a.direction.as_vec3();
                let end = b.at - axis * (b.at - a.at).dot(axis);
                guide(&[a.at, end]);
                painter.line_segment(
                    [view.project(b.at), view.project(end)],
                    Stroke::new(1.0, Color32::GOLD),
                );
                dot(a.at);
                dot(b.at);
                dot(end);
                (a.at + end) * 0.5
            }
            Marks::Angle(angle) => {
                for reference in &angle.references {
                    reference_mark(reference);
                }
                guide(&[angle.origin, angle.arc[0]]);
                guide(&[angle.origin, angle.arc[24]]);
                guide(&angle.arc);
                angle.arc[12]
            }
            Marks::Edge { at, path } => {
                guide(path);
                dot(*at);
                *at
            }
            Marks::Radius { center, at, rim } => {
                guide(rim);
                guide(&[*center, *at]);
                dot(*center);
                dot(*at);
                (*center + *at) * 0.5
            }
            Marks::Between([a, b]) => {
                guide(&[*a, *b]);
                dot(*a);
                dot(*b);
                (*a + *b) * 0.5
            }
            Marks::Bounds([min, max]) => {
                let corner = |mask| {
                    Vec3::new(
                        if mask & 1 == 0 { min.x } else { max.x },
                        if mask & 2 == 0 { min.y } else { max.y },
                        if mask & 4 == 0 { min.z } else { max.z },
                    )
                };
                for mask in 0..8 {
                    for bit in [1, 2, 4] {
                        if mask & bit == 0 {
                            guide(&[corner(mask), corner(mask | bit)]);
                        }
                    }
                }
                Vec3::new(min.x * 0.5 + max.x * 0.5, max.y, max.z)
            }
        };
        if let Some(text) = &self.label {
            let origin = match &self.marks {
                Marks::Angle(angle) => Some(view.project(angle.origin)),
                _ => None,
            };
            measurements::label(ui, painter, text, view.project(anchor), origin, pin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_bounds_keep_signed_assembly_coordinates_and_require_a_complete_box() {
        let read = |s| component_bounds(s, 2).map(|b| component_size(b, LengthUnit::Millimeters));
        assert_eq!(
            read("ok bounds 2 -12.25 -0 100000000 4.5 0 100000001").unwrap(),
            "X 16.75 × Y 0 × Z 1 mm\nMin: X -12.25  Y 0  Z 100000000 mm\nMax: X 4.5  Y 0  Z 100000001 mm"
        );
        for line in [
            "ok 2 0 0 0 1 1 1",
            "ok bounds 1 0 0 0 1 1 1",
            "ok bounds 2 0 0 0 1 1",
            "ok bounds 2 0 0 0 1 1 1 1",
            "ok bounds 2 0 0 0 1 -1 1",
            "ok bounds 2 NaN 0 0 1 1 1",
            "ok bounds 2 0 0 0 1 1 inf",
            "ok bounds 2 -1e308 0 0 1e308 1 1",
        ] {
            assert!(read(line).is_err(), "{line}");
        }
    }

    #[test]
    fn component_solids_require_the_full_count_positive_integrals_and_a_bounded_center() {
        let bounds = [DVec3::splat(-5.), DVec3::splat(5.)];
        let read = |line| component_solids(line, 2, LengthUnit::Source, bounds);
        assert!(
            read("ok solids 2 184 96 -1 -0 2.5")
                .unwrap()
                .ends_with("Volume center: X -1  Y 0  Z 2.5 source units")
        );
        for line in [
            "ok solids 1 92 48 0 0 0",
            "ok solids 2 0 96 0 0 0",
            "ok solids 2 184 -1 0 0 0",
            "ok solids 2 NaN 96 0 0 0",
            "ok solids 2 184 inf 0 0 0",
            "ok solids 2 184 96 0 0",
            "ok solids 2 184 96 0 inf 0",
            "ok solids 2 184 96 0 0 NaN",
            "ok solids 2 184 96 -6 0 0",
            "ok solids 2 184 96 0 0 5.01",
            "ok solids 2 184 96 0 0 0 0",
            "ok sums 2 184 96",
        ] {
            assert!(read(line).is_err(), "{line}");
        }
    }

    #[test]
    fn properties_require_positive_values_and_keep_source_units() {
        let unit = LengthUnit::Source;
        let props = parse(Tool::Properties, "ok 760 1200 0 0 0", unit).unwrap();
        assert_eq!(
            props.text,
            "Area: 760 source units² · Volume: 1200 source units³"
        );
        for line in [
            "ok 0 10 0 0 0",
            "ok 1 -2 0 0 0",
            "ok 1 NaN 0 0 0",
            "ok 1 1 0 0",
        ] {
            assert!(parse(Tool::Properties, line, unit).is_err());
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn integrates_native_trimmed_surfaces_and_volume_without_filling_holes() {
        use crate::step;
        use std::f64::consts::PI;
        let path = std::fs::canonicalize("tests/fixtures/measurement-hole.step").unwrap();
        let model = step::open(&path, step::Format::Step).unwrap();
        let source = model.measure_source.unwrap();
        let session = SharedSession::default();
        let measure = |tool, command| {
            let line = session.request(&source, command).unwrap();
            parse(tool, &line, model.length_unit).unwrap().text
        };
        // 20 × 10 × 6 box with a through hole of radius 2.
        assert_eq!(
            measure(Tool::Area, "area .4 0 2 0 0 -4"),
            format!("Face area: {} mm²", number(200.0 - 4.0 * PI))
        );
        assert_eq!(
            measure(Tool::Area, "area 0 0 0 0 2 0"),
            format!("Face area: {} mm²", number(24.0 * PI))
        );
        assert_eq!(
            measure(Tool::Properties, "properties"),
            format!(
                "Area: {} mm² · Volume: {} mm³",
                number(760.0 + 16.0 * PI),
                number(1200.0 - 24.0 * PI)
            )
        );
        source.verify().unwrap();
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn thickness_measures_to_the_first_exit_along_the_inward_normal() {
        use crate::step;
        for (file, ray, expected) in [
            // Oblique view: ray travel would be longer than the normal dimension.
            ("box.step", "0 0 2 1 0 -4", 6.0),
            // Bore to outside and outside to bore, not across the void.
            ("measurement-hole.step", "0 0 0 0 2 0", 3.0),
            ("measurement-hole.step", "0 -2 0 0 4 0", 3.0),
            ("angle-wedge.step", "0 0 2 0 0 -4", 2.0 * 3.0_f64.sqrt()),
        ] {
            let path =
                std::fs::canonicalize(std::path::Path::new("tests/fixtures").join(file)).unwrap();
            let model = step::open(&path, step::Format::Step).unwrap();
            let source = model.measure_source.unwrap();
            let session = SharedSession::default();
            let line = session
                .request(&source, &format!("thickness {ray}"))
                .unwrap();
            let reading = parse(Tool::Thickness, &line, model.length_unit).unwrap();
            let size = format!("{} mm", number(expected));
            assert_eq!(reading.text, format!("Local thickness: {size}"));
            assert_eq!(reading.label, Some(size));
            let Marks::Between([a, b]) = reading.marks else {
                panic!()
            };
            let length = a.distance(b) as f64 * model.units_per_normalized;
            assert!((length - expected).abs() < 1e-5);
            source.verify().unwrap();
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn unsewn_faces_allow_area_but_not_solid_measurements() {
        use crate::step;
        let path = std::fs::canonicalize("tests/fixtures/hole-spacing.iges").unwrap();
        let model = step::open(&path, step::Format::Iges).unwrap();
        let source = model.measure_source.unwrap();
        let session = SharedSession::default();
        let error = session
            .request(&source, "thickness 0 0 2 0 0 -4")
            .unwrap_err();
        assert!(error.contains("closed solid"));
        assert!(
            session
                .request(&source, "properties")
                .unwrap_err()
                .contains("closed solid")
        );
        let line = session.request(&source, "area 0 0 2 0 0 -4").unwrap();
        let face = parse(Tool::Area, &line, model.length_unit).unwrap();
        assert_eq!(
            face.text,
            format!(
                "Face area: {} mm²",
                number(280.0 - 6.25 * std::f64::consts::PI)
            )
        );
        assert!(
            session
                .request(&source, "bounds")
                .unwrap()
                .starts_with("ok ")
        );
    }

    #[test]
    fn center_distance_uses_parallel_native_axes_not_display_positions() {
        let axis = |point, direction| {
            Arc::new(Center {
                point,
                direction,
                unit: LengthUnit::Source,
                at: Vec3::ZERO,
                rim: Vec::new(),
            })
        };
        let a = axis(DVec3::new(1.0, 2.0, 3.0), DVec3::X);
        let b = axis(DVec3::new(-8.0, 5.0, 7.0), -DVec3::X);
        assert_eq!(
            Reading::centers(&a, &b).unwrap().text,
            "Center distance: 5 source units"
        );
        assert_eq!(
            Reading::centers(&b, &a).unwrap().label.as_deref(),
            Some("5 source units")
        );
        assert!(Reading::centers(&a, &axis(a.point + DVec3::X, DVec3::X)).is_err());
        assert!(Reading::centers(&a, &axis(b.point, DVec3::Y)).is_err());
        assert!(
            parse(
                Tool::Centers,
                "ok 0 0 0 0 0 0 1 0 0 0 1 0 0 2 0 0 0 1 0 0",
                LengthUnit::Source
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn measures_iges_hole_spacing_from_either_rim_or_revolved_wall() {
        use crate::step;
        let path = std::fs::canonicalize("tests/fixtures/hole-spacing.iges").unwrap();
        let model = step::open(&path, step::Format::Iges).unwrap();
        let source = model.measure_source.unwrap();
        let session = SharedSession::default();
        let pick = |ray: &str| {
            let line = session.request(&source, &format!("center {ray}")).unwrap();
            let reading = parse(Tool::Centers, &line, model.length_unit).unwrap();
            assert!(reading.label.is_none());
            let Marks::Center(center) = reading.marks else {
                panic!()
            };
            assert_eq!(center.rim.len(), 49);
            center
        };
        let top = pick("-.14 -.24 2 0 0 -4 .035");
        let bottom = pick("-.14 -.24 -2 0 0 4 .035");
        let wall = pick("-.98 -.24 2 1.6 0 -4 .015");
        let rim = pick(".46 .24 2 0 0 -4 .035");
        let other_wall = pick("-.39 .24 2 1.6 0 -4 .015");
        assert!(Reading::centers(&top, &bottom).is_err());
        assert!(Reading::centers(&top, &wall).is_err());
        for first in [&top, &bottom, &wall] {
            for second in [&rim, &other_wall] {
                let pair = Reading::centers(first, second).unwrap();
                assert_eq!(pair.text, "Center distance: 10 mm");
                assert_eq!(pair.label.as_deref(), Some("10 mm"));
            }
        }
        assert!(session.request(&source, "center 0 0 2 0 0 -4 .01").is_err());
        assert!(
            session
                .request(&source, "hover center -.39 .24 2 1.6 0 -4 .015")
                .unwrap()
                .starts_with("ok 1 49 ")
        );
        source.verify().unwrap();
    }

    #[test]
    fn displays_native_values_without_converting_from_mesh_units() {
        let unit = LengthUnit::Millimeters;
        assert_eq!(
            parse(Tool::Bounds, "ok 20 10 6 -1 -0.5 -0.3 1 0.5 0.3\n", unit)
                .unwrap()
                .text,
            "X 20 × Y 10 × Z 6 mm"
        );
        assert_eq!(
            parse(Tool::Edge, "ok 20 0 .1 .2 2 -1 .1 .2 1 .1 .2\n", unit)
                .unwrap()
                .text,
            "Length: 20 mm"
        );
        assert_eq!(
            parse(Tool::Round, "ok 3 0 0 0 .3 0 0 2 .3 0 0 0 .3 0\n", unit)
                .unwrap()
                .text,
            "Diameter: 6 mm · Radius: 3 mm"
        );
        assert_eq!(
            parse(Tool::Faces, "ok 6 0 0 0 0 0 1\n", unit).unwrap().text,
            "Minimum distance: 6 mm"
        );
        for line in [
            "ok inf 0 0 0\n",
            "ok -20 0 0 0\n",
            "ok 20 0 0\n",
            "ok 20 0 0 0 0\n",
            "ok 20 0 0 0 50\n",
        ] {
            assert!(parse(Tool::Edge, line, unit).is_err());
        }
        let face = parse(Tool::Auto, "ok face 0 0 .25\n", unit).unwrap();
        assert!(
            matches!(face.marks, Marks::FirstFace(point) if point == Vec3::new(0.0, 0.0, 0.25))
        );
        assert!(parse(Tool::Auto, "ok unknown 1 2 3\n", unit).is_err());
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn component_properties_do_not_change_the_active_measurement_scope() {
        let model = crate::step::open(
            std::path::Path::new("tests/fixtures/nested.step"),
            crate::step::Format::Step,
        )
        .unwrap();
        let source = model.measure_source.unwrap();
        let active = SharedSession {
            visible: "1100".into(),
            ..Default::default()
        };
        let read = |s: &SharedSession| s.component_properties(&source, model.length_unit).unwrap();
        let pair = "X 14 × Y 8 × Z 6 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 14  Y 8  Z 6 mm\nSum of 2 solids (overlaps counted per solid)\nArea: 184 mm² · Volume: 96 mm³\nVolume center: X 8.25  Y 2.75  Z 3 mm";
        assert_eq!(read(&active), pair);
        assert!(active.request(&source, "properties").is_err());
        let mut part = active.clone();
        part.visible = "1000".into();
        assert_eq!(
            read(&part),
            "X 8 × Y 3 × Z 2 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 8  Y 3  Z 2 mm\nArea: 92 mm² · Volume: 48 mm³\nVolume center: X 4  Y 1.5  Z 1 mm"
        );
        part.visible = "0100".into();
        assert_eq!(
            read(&part),
            "X 3 × Y 8 × Z 2 mm\nMin: X 11  Y 0  Z 4 mm\nMax: X 14  Y 8  Z 6 mm\nArea: 92 mm² · Volume: 48 mm³\nVolume center: X 12.5  Y 4  Z 5 mm"
        );
        // The volume center can be in empty space and need not be
        // the midpoint of the enclosing box (15, 10, 6).
        part.visible = "1110".into();
        assert!(read(&part).ends_with("Volume center: X 14.166667  Y 8  Z 5.666667 mm"));
        part.visible = "1111".into();
        assert_eq!(
            read(&part),
            "X 30 × Y 20 × Z 16 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 30  Y 20  Z 16 mm\nSum of 4 solids (overlaps counted per solid)\nArea: 368 mm² · Volume: 192 mm³\nVolume center: X 15  Y 10  Z 8 mm"
        );
        part.visible = "".into();
        assert!(part.request(&source, "component-bounds").is_err());
        assert!(part.request(&source, "component-sums").is_err());
        assert!(part.request(&source, "component-properties").is_err());
        assert_eq!(read(&active), pair);
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn coincident_leaves_count_twice_but_shells_only_get_bounds() {
        let fixture = std::fs::read_to_string("tests/fixtures/nested.step").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let read = |name: &str, data: String| {
            let path = dir.path().join(name);
            std::fs::write(&path, data).unwrap();
            let model = crate::step::open(&path, crate::step::Format::Step).unwrap();
            SharedSession {
                visible: "1100".into(),
                ..Default::default()
            }
            .component_properties(&model.measure_source.unwrap(), model.length_unit)
            .unwrap()
        };
        let translated = fixture.replace("(14.,0.,4.)", "(-14.,-10.,-4.)");
        assert_eq!(
            read("translated.step", translated),
            "X 25 × Y 13 × Z 6 mm\nMin: X -17  Y -10  Z -4 mm\nMax: X 8  Y 3  Z 2 mm\nSum of 2 solids (overlaps counted per solid)\nArea: 184 mm² · Volume: 96 mm³\nVolume center: X -5.75  Y -2.25  Z -1 mm"
        );
        let coincident = fixture
            .replace("(14.,0.,4.)", "(0.,0.,0.)")
            .replace("(1.110223024625E-16,1.,0.)", "(1.,0.,0.)");
        assert_eq!(
            read("coincident.step", coincident),
            "X 8 × Y 3 × Z 2 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 8  Y 3  Z 2 mm\nSum of 2 solids (overlaps counted per solid)\nArea: 184 mm² · Volume: 96 mm³\nVolume center: X 4  Y 1.5  Z 1 mm"
        );
        let shells = fixture
            .replace(
                "ADVANCED_BREP_SHAPE_REPRESENTATION",
                "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
            )
            .replace(
                "MANIFOLD_SOLID_BREP('',#65)",
                "SHELL_BASED_SURFACE_MODEL('',(#65))",
            );
        assert_eq!(
            read("shells.step", shells),
            "X 14 × Y 8 × Z 6 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 14  Y 8  Z 6 mm\nNo sum. This measurement needs one valid closed solid."
        );
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn assembly_filters_share_world_coordinates_but_not_hidden_picks() {
        use crate::step;
        let path = std::path::Path::new("tests/fixtures/nested.step");
        let model = step::open(path, step::Format::Step).unwrap();
        let source = model.measure_source.unwrap();
        let all = SharedSession::default();
        let left = "auto -.55 -.43 2 0 0 -4 .001";
        let right = "auto .55 .43 2 0 0 -4 .001";
        let across = "faces -.55 -.43 2 0 0 -4 -.12 -.35 -2 0 0 4";
        let bounds = |session: &SharedSession| {
            parse(
                Tool::Bounds,
                &session.request(&source, "bounds").unwrap(),
                model.length_unit,
            )
            .unwrap()
            .text
        };
        assert_eq!(bounds(&all), "X 30 × Y 20 × Z 16 mm");
        let mut subset = all.clone();
        subset.visible = "1100".into();
        assert_eq!(bounds(&subset), "X 14 × Y 8 × Z 6 mm");
        // Top of the long block to the bottom of its turned neighbour:
        // 3 mm horizontal gap and 2 mm vertical gap.
        let distance = subset.request(&source, across).unwrap();
        assert_eq!(
            parse(Tool::Faces, &distance, model.length_unit)
                .unwrap()
                .text,
            "Minimum distance: 3.605551 mm"
        );
        subset.visible = "0010".into();
        assert_eq!(bounds(&subset), "X 8 × Y 3 × Z 2 mm");
        assert!(subset.request(&source, left).is_err());
        assert!(subset.request(&source, &format!("hover {left}")).is_err());
        assert!(subset.request(&source, across).is_err());
        assert_eq!(
            subset.request(&source, right).unwrap(),
            all.request(&source, right).unwrap()
        );
        assert!(all.request(&source, left).is_ok());
        assert!(subset.request(&source, left).is_err());
        assert_eq!(bounds(&all), "X 30 × Y 20 × Z 16 mm");
        for bad in ["0000", "100", "10000", "1x00"] {
            subset.visible = bad.into();
            assert!(subset.request(&source, "bounds").is_err());
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn native_session_reuses_the_box_for_bounds_edges_and_faces() {
        use crate::step;
        let path = std::env::current_dir()
            .unwrap()
            .join("tests/fixtures/box.step");
        let geom = step::open(&path, step::Format::Step).unwrap();
        let source = geom.measure_source.unwrap();
        let mut native = Session::start(&source).unwrap();
        for (command, tool, expected) in [
            ("bounds", Tool::Bounds, "X 20 × Y 10 × Z 6 mm"),
            ("edge 0 .4264 2 0 0 -4 .04", Tool::Edge, "Length: 20 mm"),
            (
                "faces 0 0 2 0 0 -4 0 0 -2 0 0 4",
                Tool::Faces,
                "Minimum distance: 6 mm",
            ),
        ] {
            assert_eq!(
                parse(tool, &native.query(command).unwrap(), geom.length_unit)
                    .unwrap()
                    .text,
                expected
            );
        }
        assert!(
            native
                .query("round 0 0 2 0 0 -4 .02")
                .unwrap()
                .starts_with("error ")
        );
        let edge = native.query("auto 0 .4264 2 0 0 -4 .04").unwrap();
        let edge = parse(Tool::Auto, &edge, geom.length_unit).unwrap();
        assert_eq!(edge.text, "Length: 20 mm");
        let Marks::Edge { at, path } = edge.marks else {
            panic!("expected an edge guide");
        };
        assert_eq!(path.len(), 2);
        assert!(
            ((path[1] - path[0]).length() as f64 * geom.units_per_normalized - 20.0).abs() < 1e-5
        );
        assert!((at - (path[0] + path[1]) * 0.5).length() < 1e-5);
        let face = native.query("auto 0 0 2 0 0 -4 .04").unwrap();
        assert!(matches!(
            parse(Tool::Auto, &face, geom.length_unit).unwrap().marks,
            Marks::FirstFace(_)
        ));
        source.verify().unwrap();
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn measures_a_sloped_cad_face_and_straight_edges_from_source_geometry() {
        use crate::step;
        let fixtures = std::env::current_dir().unwrap().join("tests/fixtures");
        let model = step::open(&fixtures.join("angle-wedge.step"), step::Format::Step).unwrap();
        let mut native = Session::start(&model.measure_source.unwrap()).unwrap();
        let mut pick = |ray| {
            let response = native.query(ray).unwrap();
            let reading = parse(Tool::Angle, &response, model.length_unit).unwrap();
            let Marks::AngleReference(reference) = reading.marks else {
                panic!("expected an angle reference")
            };
            reference
        };
        let slope = pick("angle 0 0 2 0 0 -4 .02");
        let base = pick("angle 0 0 -2 0 0 4 .02");
        let front = pick("angle 0 -.444 2 0 0 -4 .04");
        let side = pick("angle .855 0 2 0 0 -4 .01");
        let bottom = pick("angle .855 0 -2 0 0 4 .01");
        // The sloped and bottom edges meet at the wedge tip, not between
        // the two picks near the middle of the edges.
        let tip = Vec3::new(0.857493, 0.445566, -0.257248);
        for (first, second) in [(side, bottom), (bottom, side)] {
            let angle = Angle::between(first, second);
            assert!((angle.degrees - 30.0).abs() < 1e-8);
            assert!(angle.origin.abs_diff_eq(tip, 1e-6));
            for (end, reference) in [(angle.arc[0], first), (angle.arc[24], second)] {
                let [a, b] = reference.edge.unwrap();
                let t = (end - a).dot(b - a) / (b - a).length_squared();
                assert!((0.0..1.0).contains(&t));
                assert!(end.abs_diff_eq(a.lerp(b, t), 1e-6));
            }
        }
        assert_eq!(
            Reading::angle(slope, base).text,
            "Angle: 30° · Supplement: 150°"
        );
        assert!(front.edge.is_some() && side.edge.is_some());
        assert_eq!(Reading::angle(front, side).text, "Angle: 90°");
        assert_eq!(
            Reading::angle(base, side).text,
            "Angle: 30° · Supplement: 150°"
        );
        assert!(
            native
                .query("angle 1.5 0 2 0 0 -4 .02")
                .unwrap()
                .starts_with("error ")
        );
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn measures_a_hole_from_its_rim_and_its_wall_and_refuses_a_changed_source() {
        use crate::step;
        let fixture = std::fs::read("tests/fixtures/measurement-hole.step").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hole.step");
        std::fs::write(&path, &fixture).unwrap();
        let geometry = step::open(&path, step::Format::Step).unwrap();
        let source = geometry.measure_source.unwrap();
        let mut native = Session::start(&source).unwrap();
        for pick in ["round .18 0 2 0 0 -4 .045", "round -.65 0 2 1.6 0 -4 .02"] {
            let result = native.query(pick).unwrap();
            assert_eq!(
                parse(Tool::Round, &result, geometry.length_unit)
                    .unwrap()
                    .text,
                "Diameter: 4 mm · Radius: 2 mm"
            );
        }
        for pick in ["auto .18 0 2 0 0 -4 .045", "auto -.65 0 2 1.6 0 -4 .03"] {
            let result = native.query(pick).unwrap();
            let reading = parse(Tool::Auto, &result, geometry.length_unit).unwrap();
            assert_eq!(reading.text, "Diameter: 4 mm · Radius: 2 mm");
            assert_eq!(reading.label.as_deref(), Some("R 2 mm"));
            let Marks::Radius { center, at, rim } = reading.marks else {
                panic!("expected a radius guide");
            };
            assert_eq!(rim.len(), 49);
            for point in rim.into_iter().chain([at]) {
                assert!(
                    ((point - center).length() as f64 * geometry.units_per_normalized - 2.0).abs()
                        < 1e-5
                );
            }
        }
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        std::fs::write(&path, b"external edit").unwrap();
        assert!(source.verify().unwrap_err().contains("Reopen"));
    }
}
