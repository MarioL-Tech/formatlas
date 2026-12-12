use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use eframe::egui::{self, Color32, Stroke};
use glam::{DVec3, Vec3};

use crate::{
    cad_renderer::CadView,
    loaders::{Job, LoadResult},
    step::{LengthUnit, MeasureSource},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Auto,
    Edge,
    Faces,
    Round,
    Bounds,
}

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Edge => "Edge length",
            Self::Faces => "Face distance",
            Self::Round => "Diameter / radius",
            Self::Bounds => "Overall size",
        }
    }

    fn prompt(self, first: bool) -> &'static str {
        match self {
            Self::Auto if first => Self::Faces.prompt(true),
            Self::Auto => "Click a face, edge, or round feature",
            Self::Edge => "Click just inside a CAD edge",
            Self::Faces if first => "Click the second face; you can rotate the model first",
            Self::Faces => "Click the first face",
            Self::Round => "Click a cylinder, sphere, or just inside a circular rim",
            Self::Bounds => "",
        }
    }
}

#[derive(Clone, Copy)]
struct Ray(Vec3, Vec3);

impl std::fmt::Display for Ray {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self(a, b) = self;
        write!(out, "{} {} {} {} {} {}", a.x, a.y, a.z, b.x, b.y, b.z)
    }
}

struct Reading {
    text: String,
    markers: Vec<Vec3>,
    first_face: bool,
}

fn number(value: f64) -> String {
    if value != 0.0 && !(0.000_1..1e8).contains(&value) {
        format!("{value:.6e}")
    } else {
        format!("{value:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}

fn parse(tool: Tool, line: &str, unit: LengthUnit) -> LoadResult<Reading> {
    let bad = "Invalid dimension response from Open Cascade.";
    let label = unit.label();
    let mut fields = line
        .strip_prefix("ok ")
        .ok_or(bad)?
        .split_ascii_whitespace();
    let tool = if tool == Tool::Auto {
        match fields.next() {
            Some("edge") => Tool::Edge,
            Some("round") => Tool::Round,
            Some("face") => Tool::Auto,
            _ => return Err(bad.into()),
        }
    } else {
        tool
    };
    let first_face = tool == Tool::Auto;
    let mut next = || {
        fields
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|x| x.is_finite())
            .ok_or(bad)
    };
    let mut nonnegative = || next().and_then(|x| if x < 0.0 { Err(bad) } else { Ok(x) });
    let text = if first_face {
        Tool::Faces.prompt(true).into()
    } else {
        let x = nonnegative()?;
        match tool {
            Tool::Edge => format!("Length: {} {label}", number(x)),
            Tool::Faces => format!("Minimum distance: {} {label}", number(x)),
            Tool::Round if (x * 2.0).is_finite() => format!(
                "Diameter: {} {label} · Radius: {} {label}",
                number(x * 2.0),
                number(x)
            ),
            Tool::Round => return Err(bad.into()),
            Tool::Bounds => format!(
                "X {} × Y {} × Z {} {label}",
                number(x),
                number(nonnegative()?),
                number(nonnegative()?)
            ),
            Tool::Auto => unreachable!(),
        }
    };
    let mut markers = Vec::new();
    for _ in 0..match tool {
        Tool::Faces => 2,
        Tool::Bounds => 0,
        _ => 1,
    } {
        let point = DVec3::new(next()?, next()?, next()?).as_vec3();
        if !point.is_finite() {
            return Err(bad.into());
        }
        markers.push(point);
    }
    if fields.next().is_some() {
        return Err(bad.into());
    }
    Ok(Reading {
        text,
        markers,
        first_face,
    })
}

struct Session {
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
            // Both handles exist because both were explicitly piped.
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        // CAD transfer can print diagnostics before the protocol header.
        for _ in 0..128 {
            if let Some(scale) = session
                .line()?
                .trim_end()
                .strip_prefix("formatlas-dimensions-v2 ")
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

    fn line(&mut self) -> LoadResult<String> {
        let mut line = String::new();
        let length = (&mut self.output)
            .take(8193)
            .read_line(&mut line)
            .map_err(|error| format!("Could not read the CAD measurement: {error}"))?;
        if length == 0 {
            return Err("The CAD measurement helper stopped. Make sure the file still opens and the helper is up to date.".into());
        }
        if length > 8192 || !line.ends_with('\n') {
            return Err("Invalid response from the CAD measurement helper.".into());
        }
        Ok(line)
    }

    fn query(&mut self, command: &str) -> LoadResult<String> {
        writeln!(self.input, "{command}")
            .map_err(|error| format!("Could not send the CAD measurement: {error}"))?;
        self.line()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Dimensions {
    tool: Option<Tool>,
    first: Option<Ray>,
    session: Option<Session>,
    pending: Option<Pending>,
    result: Option<LoadResult<Reading>>,
}

struct Pending {
    job: Job<(Session, LoadResult<Reading>)>,
    auto_ray: Option<Ray>,
}

impl Dimensions {
    pub fn picking(&self) -> bool {
        self.tool.is_some_and(|tool| tool != Tool::Bounds) && self.pending.is_none()
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, source: &MeasureSource, unit: LengthUnit) {
        if let Some(pending) = &self.pending
            && let Some(result) = pending.job.poll()
        {
            let auto_ray = pending.auto_ray;
            self.pending = None;
            self.result = Some(match result {
                Ok((session, result)) => {
                    self.session = Some(session);
                    if result.as_ref().is_ok_and(|reading| reading.first_face) {
                        self.first = auto_ray;
                    }
                    result
                }
                Err(error) => Err(error),
            });
        }
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            if ui
                .selectable_label(self.tool.is_some(), "Measure")
                .clicked()
            {
                self.select(self.tool.is_none().then_some(Tool::Auto));
            }
            if let Some(active) = self.tool {
                ui.menu_button(active.label(), |ui| {
                    for tool in [
                        Tool::Auto,
                        Tool::Edge,
                        Tool::Faces,
                        Tool::Round,
                        Tool::Bounds,
                    ] {
                        if ui
                            .selectable_label(Some(tool) == self.tool, tool.label())
                            .clicked()
                        {
                            self.select(Some(tool));
                            if tool == Tool::Bounds {
                                self.start(ui.ctx(), source, unit, tool, "bounds".into(), None);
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
        match &self.result {
            Some(Ok(reading)) => {
                ui.strong(&reading.text);
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            None if self.pending.is_some() => {
                ui.spinner();
                ui.weak("Measuring CAD geometry…");
            }
            None => {
                if let Some(tool) = self.tool {
                    ui.weak(tool.prompt(self.first.is_some()));
                }
            }
        }
    }

    fn select(&mut self, tool: Option<Tool>) {
        self.tool = tool;
        self.result = None;
        self.first = None;
    }

    pub fn pick(
        &mut self,
        ui: &egui::Ui,
        source: &MeasureSource,
        unit: LengthUnit,
        view: CadView,
        at: egui::Pos2,
    ) {
        let Some(tool) = self.tool.filter(|_| self.picking()) else {
            return;
        };
        let (origin, direction) = view.pick_ray(at);
        let ray = Ray(origin, direction);
        let snap = view.snap_distance(10.0);
        let (tool, command, auto_ray) = match tool {
            Tool::Auto => match self.first.take() {
                Some(first) => (Tool::Faces, format!("faces {first} {ray}"), None),
                None => (tool, format!("auto {ray} {snap}"), Some(ray)),
            },
            Tool::Edge => (tool, format!("edge {ray} {snap}"), None),
            Tool::Round => (tool, format!("round {ray} {snap}"), None),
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
            Tool::Bounds => return,
        };
        self.start(ui.ctx(), source, unit, tool, command, auto_ray);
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
        let old_session = self.session.take();
        self.result = None;
        let job = Job::spawn(ctx, move || {
            source.verify()?;
            let mut session = match old_session {
                Some(session) => session,
                None => Session::start(&source)?,
            };
            let response = session.query(&command)?;
            source.verify()?;
            let result = if let Some(error) = response.trim_end().strip_prefix("error ") {
                Err(error.into())
            } else {
                parse(tool, &response, unit)
            };
            Ok((session, result))
        });
        self.pending = Some(Pending { job, auto_ray });
        ctx.request_repaint();
    }

    pub fn paint(&self, painter: &egui::Painter, view: CadView) {
        let Some(Ok(reading)) = &self.result else {
            return;
        };
        if let &[a, b] = reading.markers.as_slice() {
            painter.line_segment(
                [view.project(a), view.project(b)],
                Stroke::new(1.5, Color32::GOLD),
            );
        }
        for &point in &reading.markers {
            painter.circle(
                view.project(point),
                5.0,
                Color32::GOLD,
                Stroke::new(1.0, Color32::BLACK),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_native_values_without_converting_from_mesh_units() {
        let unit = LengthUnit::Millimeters;
        assert_eq!(
            parse(Tool::Bounds, "ok 20 10 6\n", unit).unwrap().text,
            "X 20 × Y 10 × Z 6 mm"
        );
        assert_eq!(
            parse(Tool::Edge, "ok 20 0.08 0.1 0.2\n", unit)
                .unwrap()
                .text,
            "Length: 20 mm"
        );
        assert_eq!(
            parse(Tool::Round, "ok 3 0 0 0\n", unit).unwrap().text,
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
        ] {
            assert!(parse(Tool::Edge, line, unit).is_err());
        }
        let face = parse(Tool::Auto, "ok face 0 0 .25\n", unit).unwrap();
        assert!(face.first_face);
        assert_eq!(face.markers, [Vec3::new(0.0, 0.0, 0.25)]);
        assert!(parse(Tool::Auto, "ok unknown 1 2 3\n", unit).is_err());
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
        assert!(!edge.first_face);
        let face = native.query("auto 0 0 2 0 0 -4 .04").unwrap();
        assert!(
            parse(Tool::Auto, &face, geom.length_unit)
                .unwrap()
                .first_face
        );
        source.verify().unwrap();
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
            assert!(!reading.first_face);
        }
        assert_eq!(std::fs::read(&path).unwrap(), fixture);
        std::fs::write(&path, b"external edit").unwrap();
        assert!(source.verify().unwrap_err().contains("Reopen"));
    }
}
