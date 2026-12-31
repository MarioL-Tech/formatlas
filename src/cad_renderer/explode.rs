//! Temporary display placements. Never change document geometry or measurement inputs.
use std::{ops::Range, sync::Arc};

use eframe::egui;
use glam::{Vec3, Vec4};

use super::CadMesh;
use crate::{loaders::Job, step::Geometry};

struct Bounds {
    indices: Range<usize>,
    limits: [Vec3; 2],
    center: Vec3,
    half: Vec3,
}

pub struct Placement {
    indices: Range<usize>,
    limits: [Vec3; 2],
    // Same operation in the vertex shader and occurrence picker:
    // (original position + xyz) * w, with one common scale for all parts.
    transform: Vec4,
}

#[cfg(test)]
pub fn spread_for_test(model: &Geometry, axis: usize) -> Arc<[Placement]> {
    Layout::new(bounds(model, || false).unwrap()).arrange(Some(axis), 1.0)
}

/// Consume ordered, disjoint ranges of complete leaves. Start each draw
/// pass or pick with the full placement slice, including hidden leaves.
pub fn pieces<'a>(
    range: Range<usize>,
    placements: &mut Option<&'a [Placement]>,
) -> impl Iterator<Item = (Range<usize>, Vec4)> + use<'a> {
    pick_pieces(range, placements).map(|(range, transform, _)| (range, transform))
}

pub fn pick_pieces<'a>(
    range: Range<usize>,
    placements: &mut Option<&'a [Placement]>,
) -> impl Iterator<Item = (Range<usize>, Vec4, Option<[Vec3; 2]>)> + use<'a> {
    let mut selected = &[][..];
    if let Some(rows) = placements {
        selected = super::take_leaves(rows, &range, |p| p.indices.start);
    }
    placements
        .is_none()
        .then_some((range, Vec4::W, None))
        .into_iter()
        .chain(
            selected
                .iter()
                .map(|p| (p.indices.clone(), p.transform, Some(p.limits))),
        )
}

fn bounds(model: &Geometry, mut cancelled: impl FnMut() -> bool) -> Option<Vec<Bounds>> {
    let mut parts = Vec::new();
    for (i, row) in model.components.iter().enumerate() {
        if model
            .components
            .get(i + 1)
            .is_some_and(|next| next.depth > row.depth)
        {
            continue;
        }
        // As in picking, reduce four lanes together and discard the normal lane.
        let mut lo = Vec4::splat(f32::INFINITY);
        let mut hi = Vec4::splat(f32::NEG_INFINITY);
        for block in model.indices[row.indices.clone()].chunks(8192) {
            if cancelled() {
                return None;
            }
            for &idx in block {
                let point = Vec4::from_slice(&model.vertices[idx as usize]);
                lo = lo.min(point);
                hi = hi.max(point);
            }
        }
        let (lo, hi) = (lo.truncate(), hi.truncate());
        parts.push(Bounds {
            indices: row.indices.clone(),
            // Reconstructing these from center ± half can round inward.
            limits: [lo, hi],
            center: (lo + hi) * 0.5,
            half: (hi - lo) * 0.5,
        });
    }
    Some(parts)
}

// Include hidden leaves in the layout so isolating or showing a part never
// moves the other occurrences. Axis order breaks center ties by tree order.
fn offsets(parts: &[Bounds], axis: Option<usize>) -> Vec<Vec3> {
    let mut offsets = vec![Vec3::ZERO; parts.len()];
    if let Some(axis) = axis {
        let mut order: Vec<_> = (0..parts.len()).collect();
        order.sort_by(|&a, &b| parts[a].center[axis].total_cmp(&parts[b].center[axis]));
        // Add a gap at every boundary, never compress existing gaps.
        let mut spread = 0.;
        for pair in order.windows(2) {
            let (a, b) = (&parts[pair[0]], &parts[pair[1]]);
            let overlap = a.center[axis] + a.half[axis] - (b.center[axis] - b.half[axis]);
            spread += overlap.max(0.) + 0.08;
            offsets[pair[1]][axis] = spread;
        }
        for offset in &mut offsets {
            offset[axis] -= spread * 0.5;
        }
    } else {
        let center = parts.iter().map(|p| p.center).sum::<Vec3>() / parts.len() as f32;
        for (offset, part) in offsets.iter_mut().zip(parts) {
            *offset = part.center - center;
        }
    }
    offsets
}

struct Layout {
    parts: Vec<Bounds>,
    axis: Option<usize>,
    offsets: Vec<Vec3>,
}

impl Layout {
    fn new(parts: Vec<Bounds>) -> Self {
        Self {
            parts,
            axis: None,
            offsets: Vec::new(),
        }
    }

    fn arrange(&mut self, axis: Option<usize>, amount: f32) -> Arc<[Placement]> {
        // Moving the slider changes neither the sort order nor the gaps
        // at full spread. Keep just the current layout for this model.
        if self.offsets.is_empty() || self.axis != axis {
            self.offsets = offsets(&self.parts, axis);
            self.axis = axis;
        }
        let factor = if axis.is_some() { amount } else { 2. * amount };
        let displaced = self
            .parts
            .iter()
            .zip(&self.offsets)
            .map(|(p, offset)| (p, *offset * factor));
        // Fit the displaced bounds at any orbit angle without changing the user's zoom.
        let radius = displaced
            .clone()
            .map(|(p, delta)| ((p.center + delta).abs() + p.half).length())
            .fold(1_f32, f32::max);
        displaced
            .map(|(p, delta)| Placement {
                indices: p.indices.clone(),
                limits: p.limits,
                transform: delta.extend(radius.recip()),
            })
            .collect()
    }
}

pub struct Explosion {
    pub enabled: bool,
    percent: u32,
    axis: Option<usize>,
    layout: Option<Layout>,
    pending: Option<(Job<Vec<Bounds>>, Arc<()>)>,
    pub placements: Option<Arc<[Placement]>>,
}

impl Default for Explosion {
    fn default() -> Self {
        Self {
            enabled: false,
            percent: 60,
            axis: None,
            layout: None,
            pending: None,
            placements: None,
        }
    }
}

impl Explosion {
    /// Return true when an outstanding component click no longer applies.
    pub fn toolbar(&mut self, ui: &mut egui::Ui, mesh: &Arc<CadMesh>, section: bool) -> bool {
        let CadMesh::Step(model) = mesh.as_ref() else {
            return false;
        };
        // A chain of groups containing just one part cannot be spread apart.
        if !model
            .components
            .windows(2)
            .any(|w| w[1].depth <= w[0].depth)
        {
            return false;
        }
        let mut changed = ui.add_enabled(!section, egui::Button::selectable(self.enabled, "Explode"))
            .on_hover_text("Spread parts for inspection only. Sections and measurements pause until you turn Explode off.")
            .on_disabled_hover_text("Turn off Section to spread the parts.")
            .clicked();
        if changed {
            self.enabled = !self.enabled;
        }
        if !self.enabled {
            self.placements = None;
            return changed;
        }
        if ui.available_size_before_wrap().x < 330. {
            ui.end_row();
        }
        for (label, axis) in [
            ("Radial", None),
            ("X", Some(0)),
            ("Y", Some(1)),
            ("Z", Some(2)),
        ] {
            changed |= ui.selectable_value(&mut self.axis, axis, label).changed();
        }
        changed |= ui.add(egui::Slider::new(&mut self.percent, 1..=100).suffix("%"))
            .on_hover_text("Display separation, not a physical distance. Use an axis to separate parts with the same center.")
            .changed();
        if let Some(result) = self.pending.as_ref().and_then(|(job, _)| job.poll()) {
            self.pending = None;
            match result {
                Ok(parts) => {
                    if self.axis.is_none() && parts.iter().all(|p| p.center == parts[0].center) {
                        self.axis = Some(0);
                    }
                    self.layout = Some(Layout::new(parts));
                }
                Err(error) => {
                    self.enabled = false;
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    return true;
                }
            }
            changed = true;
        }
        if let Some(layout) = &mut self.layout {
            if changed {
                self.placements = Some(layout.arrange(self.axis, self.percent as f32 / 100.));
            }
        } else {
            if self.pending.is_none() {
                // Other workers can outlive the tab and retain the mesh.
                let lifetime = Arc::new(());
                let request = Arc::downgrade(&lifetime);
                let mesh = Arc::downgrade(mesh);
                let job = Job::spawn(ui.ctx(), move || {
                    let mesh = mesh.upgrade().ok_or("Closed model.")?;
                    let CadMesh::Step(model) = mesh.as_ref() else {
                        unreachable!()
                    };
                    bounds(model, || request.strong_count() == 0)
                        .ok_or_else(|| "Closed model.".into())
                });
                self.pending = Some((job, lifetime));
            }
            ui.spinner();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_during_a_large_leaf_discards_even_completed_leaves() {
        use crate::step::{Component, LengthUnit};
        let mut model = Geometry {
            vertices: vec![[0., 0., 0., 1., 0., 0.], [1., 1., 1., -1., 0., 0.]],
            indices: vec![0; 9003],
            components: [0..3, 3..9003]
                .into_iter()
                .map(|indices| Component {
                    name: "Part".into(),
                    depth: 0,
                    indices,
                })
                .collect(),
            display_bounds: [Vec3::ZERO, Vec3::ONE],
            colors: vec![],
            coarse: false,
            units_per_normalized: 1.,
            length_unit: LengthUnit::Millimeters,
            measure_source: None,
        };
        model.indices[9002] = 1;
        let mut checks = 0;
        assert!(
            bounds(&model, || {
                checks += 1;
                checks == 3
            })
            .is_none()
        );
        assert_eq!(checks, 3);
        let complete = bounds(&model, || false).unwrap();
        assert_eq!(complete.len(), 2);
        assert_eq!(complete[0].center, Vec3::ZERO);
        assert_eq!(complete[0].half, Vec3::ZERO);
        assert_eq!(complete[1].center, Vec3::splat(0.5));
        assert_eq!(complete[1].half, Vec3::splat(0.5));
    }

    fn parts() -> [Bounds; 3] {
        // Out of spatial order, two coincident copies and a distant part.
        std::array::from_fn(|i| Bounds {
            center: Vec3::splat([0.6, -0.5, -0.5][i]),
            limits: [
                Vec3::splat([0.5, -0.6, -0.6][i]),
                Vec3::splat([0.7, -0.4, -0.4][i]),
            ],
            half: Vec3::splat(0.1),
            indices: 3 * i..3 * i + 3,
        })
    }

    #[test]
    fn slider_reuses_spread_but_refits_each_snapshot_and_switches_axes() {
        let mut layout = Layout::new(parts().into());
        let full = layout.arrange(Some(0), 1.);
        let offsets = layout.offsets.as_ptr();
        let quarter = layout.arrange(Some(0), 0.25);
        assert_eq!(offsets, layout.offsets.as_ptr());
        assert!(quarter[0].transform.w > full[0].transform.w);
        for (old, new) in full.iter().zip(quarter.iter()) {
            assert_eq!(new.transform.x, old.transform.x * 0.25);
            assert_eq!(new.limits, old.limits);
        }
        let along_y = layout.arrange(Some(1), 1.);
        assert_eq!(along_y[0].transform.x, 0.);
        assert_eq!(along_y[0].transform.y, full[0].transform.x);
        let radial = layout.arrange(None, 1.);
        assert_eq!(radial[1].transform, radial[2].transform);
        assert_ne!(radial[0].transform.z, 0.);
        let back = layout.arrange(Some(0), 1.);
        for (old, new) in full.iter().zip(back.iter()) {
            assert_eq!(new.transform, old.transform);
        }
    }

    #[test]
    fn axis_spread_separates_ties_without_reordering_draws_or_closing_gaps() {
        let mut layout = Layout::new(parts().into());
        for axis in 0..3 {
            let placements = layout.arrange(Some(axis), 1.);
            let parts = &layout.parts;
            let at = |i: usize| parts[i].center[axis] + placements[i].transform[axis];
            assert!(at(1) + 0.2 < at(2));
            assert!(at(2) + 1.1 < at(0));
            for (p, draw) in parts.iter().zip(placements.iter()) {
                assert_eq!(draw.indices, p.indices);
                assert_eq!(draw.transform.w, placements[0].transform.w);
                let extent = (p.center + draw.transform.truncate()).abs() + p.half;
                assert!(extent.length() * draw.transform.w <= 1.00001);
            }
        }
    }

    #[test]
    fn radial_layout_preserves_relative_offsets_and_filtered_draws() {
        let placements = Layout::new(parts().into()).arrange(None, 0.5);
        let (first, last) = (placements[0].transform, placements[2].transform);
        assert_eq!(last, placements[1].transform);
        assert!(
            (first - last)
                .truncate()
                .abs_diff_eq(Vec3::splat(1.1), 1e-6)
        );
        assert_eq!(
            pieces(3..9, &mut Some(&placements)).collect::<Vec<_>>(),
            [(3..6, last), (6..9, last)]
        );
        assert_eq!(
            pieces(0..9, &mut None).collect::<Vec<_>>(),
            [(0..9, Vec4::W)]
        );
    }

    #[test]
    fn placement_cursor_covers_long_gaps_and_adjacent_highlight_ranges() {
        let poses: Vec<_> = (0..100)
            .map(|i| Placement {
                indices: 3 * i..3 * i + 3,
                limits: [Vec3::ZERO; 2],
                transform: Vec4::new(i as f32, 0., 0., 1.),
            })
            .collect();
        for start in [0, 1, 15, 16, 17, 18, 60] {
            for count in [1, 15, 16, 17, 18, 30] {
                let mut cursor = Some(poses.as_slice());
                let end = start + count;
                for span in [start..end, end..end + 1, 99..100] {
                    let got = pieces(3 * span.start..3 * span.end, &mut cursor);
                    assert!(got.eq(poses[span].iter().map(|p| (p.indices.clone(), p.transform))));
                }
            }
        }
    }

    #[test]
    fn placement_cursor_skips_hidden_leaves_and_restarts_each_pass() {
        let poses = Layout::new(parts().into()).arrange(Some(0), 1.0);
        for _ in 0..2 {
            let mut cursor = Some(poses.as_ref());
            let first = pieces(0..3, &mut cursor);
            let last = pieces(6..9, &mut cursor);
            assert_eq!(first.collect::<Vec<_>>(), [(0..3, poses[0].transform)]);
            assert_eq!(last.collect::<Vec<_>>(), [(6..9, poses[2].transform)]);
            assert!(cursor.unwrap().is_empty());
        }
    }
}
