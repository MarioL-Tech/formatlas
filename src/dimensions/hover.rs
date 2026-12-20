use std::{sync::Arc, time::Duration};

use eframe::egui::{self, Color32, Pos2, Stroke};
use glam::Vec3;

use super::{
    CadMesh, CadView, Dimensions, Fields, INVALID, Job, LoadResult, Marks, Ray, SharedSession,
    Tool, mesh,
};

#[derive(Clone, Copy, PartialEq)]
struct Target {
    tool: Tool,
    ray: Ray,
    snap: f32,
}

enum Guide {
    Vertex(Vec3),
    Paths(Vec<Vec<Vec3>>),
}

impl Target {
    fn guide(self, geometry: &CadMesh, session: SharedSession) -> LoadResult<Guide> {
        let Self { tool, ray, snap } = self;
        match geometry {
            CadMesh::Step(model) => {
                let source = model.measure_source.as_ref().ok_or(INVALID)?;
                let mode = match tool {
                    Tool::Auto => "auto",
                    Tool::Edge => "edge",
                    Tool::Round => "round",
                    Tool::Centers => "center",
                    Tool::Faces | Tool::Thickness | Tool::Area => "faces",
                    Tool::Angle => "angle",
                    _ => return Err(INVALID.into()),
                };
                let line = session.request(source, &format!("hover {mode} {ray} {snap}"))?;
                parse(&line)
            }
            CadMesh::Triangles(triangles) => {
                match mesh::pick(triangles, tool, ray, snap, None)?.marks {
                    Marks::FirstVertex { at, .. } => Ok(Guide::Vertex(at)),
                    Marks::Edge { path, .. } => Ok(Guide::Paths(vec![path])),
                    Marks::AngleReference(reference) => {
                        Ok(Guide::Paths(vec![reference.edge.ok_or(INVALID)?.to_vec()]))
                    }
                    _ => Err(INVALID.into()),
                }
            }
        }
    }
}

fn parse(line: &str) -> LoadResult<Guide> {
    let mut fields = Fields(
        line.strip_prefix("ok ")
            .ok_or(INVALID)?
            .split_ascii_whitespace(),
    );
    let count = fields
        .0
        .next()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=64).contains(n))
        .ok_or(INVALID)?;
    let mut paths = Vec::with_capacity(count);
    let mut points = 0;
    for _ in 0..count {
        let path = fields.path()?;
        points += path.len();
        if points > 512 {
            return Err(INVALID.into());
        }
        paths.push(path);
    }
    if fields.0.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(Guide::Paths(paths))
}

#[derive(Default)]
pub(super) struct Hover {
    target: Option<Target>,
    due: Option<f64>,
    pending: Option<(Target, Job<Guide>)>,
    guide: Option<Guide>,
}

impl Dimensions {
    pub fn hover(
        &mut self,
        ctx: &egui::Context,
        geometry: &Arc<CadMesh>,
        view: CadView,
        cursor: Option<Pos2>,
    ) {
        let target = cursor.zip(self.tool).map(|(at, active)| {
            let (origin, direction) = view.pick_ray(at);
            let tool = if self.first.is_some() {
                Tool::Faces
            } else {
                active
            };
            Target {
                tool,
                ray: Ray(origin, direction),
                snap: view.snap_distance(10.0),
            }
        });
        let now = ctx.input(|i| i.time);
        let hover = &mut self.hover;
        if target != hover.target {
            hover.target = target;
            hover.guide = None;
            hover.due = target.map(|_| now + 0.075);
        }
        // Never queue a scan for every pointer event. A late reply for an old
        // ray, zoom or tool must not replace the current highlight or reading.
        if let Some((submitted, job)) = &hover.pending {
            let Some(result) = job.poll() else { return };
            if Some(*submitted) == target {
                hover.guide = result.ok();
                hover.due = None;
            }
            hover.pending = None;
        }
        if let (Some(target), Some(due)) = (target, hover.due) {
            if now < due {
                ctx.request_repaint_after(Duration::from_secs_f64(due - now));
                return;
            }
            let session = self.session.clone();
            let geometry = Arc::clone(geometry);
            let job = Job::spawn(ctx, move || target.guide(&geometry, session));
            hover.pending = Some((target, job));
            hover.due = None;
        }
    }
}

impl Hover {
    pub(super) fn paint(&self, painter: &egui::Painter, view: CadView) {
        let color = Color32::from_rgb(74, 224, 255);
        match &self.guide {
            Some(Guide::Vertex(at)) => {
                painter.circle(
                    view.project(*at),
                    5.0,
                    color,
                    Stroke::new(1.0, Color32::BLACK),
                );
            }
            Some(Guide::Paths(paths)) => {
                for path in paths {
                    let points = path.iter().map(|&p| view.project(p)).collect();
                    // The black/gold guides drawn over this stroke are four
                    // points wide. Keep a cyan border when reusing an edge.
                    painter.add(egui::Shape::line(points, Stroke::new(6.0, color)));
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step;

    #[test]
    fn validates_hover_path_limits() {
        let Guide::Paths(paths) = parse("ok 1 2 0 0 0 1 0 0").unwrap() else {
            panic!()
        };
        assert_eq!(paths, [vec![Vec3::ZERO, Vec3::X]]);
        for line in [
            "ok 0",
            "ok 65",
            "ok 1 2 0 0 0 NaN 0 0",
            "ok 1 2 0 0 0 1 0 0 extra",
            "ok 1 50",
            "ok 2 2 0 0 0 1 0 0",
        ] {
            assert!(parse(line).is_err());
        }
        let path = format!(" 49{}", " 0 0 0".repeat(49));
        assert!(parse(&format!("ok 11{}", path.repeat(11))).is_err());
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn cad_hover_follows_tool_and_shares_click_session() {
        let path = std::fs::canonicalize("tests/fixtures/box.step").unwrap();
        let model = step::open(&path, step::Format::Step).unwrap();
        let source = model.measure_source.unwrap();
        let session = SharedSession::default();
        let guide = |mode: &str, y: f32| {
            let command = format!("hover {mode} 0 {y} 2 0 0 -4 .04");
            let Guide::Paths(paths) = parse(&session.request(&source, &command).unwrap()).unwrap()
            else {
                panic!()
            };
            paths
        };
        let edges = guide("auto", 0.4264);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].len(), 2);
        assert_eq!(guide("angle", 0.4264), edges);
        assert_eq!(guide("edge", 0.4264), edges);
        assert_eq!(guide("faces", 0.4264).len(), 4);
        assert_eq!(guide("auto", 0.0).len(), 4);
        let pid = || session.worker.lock().unwrap().as_ref().unwrap().child.id();
        let first = pid();
        assert!(
            session
                .request(&source, "hover round 0 0 2 0 0 -4 .04")
                .is_err()
        );
        let line = session
            .request(&source, "edge 0 .4264 2 0 0 -4 .04")
            .unwrap();
        let reading = super::super::parse(Tool::Edge, &line, model.length_unit).unwrap();
        assert_eq!(reading.text, "Length: 20 mm");
        let Marks::Edge { path, .. } = reading.marks else {
            panic!()
        };
        assert_eq!(path, edges[0]);
        assert_eq!(pid(), first);
    }
}
