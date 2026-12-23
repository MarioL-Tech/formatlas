use super::{Component, HashSet, Job, is_group};
use crate::{dimensions::Dimensions, loaders::LoadResult, step::Geometry};
use eframe::egui;

pub(super) struct Selection {
    index: usize,
    mask: String,
    pub(super) leaves: usize,
    pub(super) shown: usize,
    pub(super) outside: bool,
}

impl Selection {
    pub(super) fn new(rows: &[Component], index: usize, hidden: &HashSet<usize>) -> Self {
        let mut mask = String::new();
        let mut leaves = 0;
        let mut shown = 0;
        let mut outside = false;
        for (i, row) in rows.iter().enumerate() {
            if is_group(rows, i) {
                continue;
            }
            let member = rows[index].indices.contains(&row.indices.start);
            let enabled = !hidden.contains(&i);
            let visible = member && enabled;
            outside |= !member && enabled;
            leaves += usize::from(member);
            shown += usize::from(visible);
            mask.push(if visible { '1' } else { '0' });
        }
        Self {
            index,
            mask,
            leaves,
            shown,
            outside,
        }
    }

    fn path(&self, rows: &[Component]) -> String {
        let mut depth = rows[self.index].depth;
        let mut path = vec![rows[self.index].name.as_str()];
        for row in rows[..self.index].iter().rev() {
            if depth == 0 {
                break;
            }
            if row.depth < depth {
                path.push(&row.name);
                depth = row.depth;
            }
        }
        path.reverse();
        path.join(" › ")
    }
}

#[derive(Default)]
pub(super) struct Properties {
    pending: Option<Job<String>>,
    target: Option<(usize, String)>,
    result: Option<LoadResult<String>>,
}

impl Properties {
    // Keep at most one worker outstanding, but never publish a late answer
    // under another row, even when both occurrences have the same name.
    fn update(&mut self, current: Option<&Selection>) {
        if let Some((index, mask)) = &self.target
            && !current.is_some_and(|s| s.index == *index && s.mask == *mask)
        {
            self.target = None;
            self.result = None;
        }
        if let Some(reply) = self.pending.as_ref().and_then(Job::poll) {
            self.pending = None;
            if self.target.is_some() {
                self.result = Some(reply);
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &Geometry,
        selection: Option<Selection>,
        dimensions: Option<&Dimensions>,
    ) {
        let rows = &model.components;
        self.update(selection.as_ref().filter(|_| dimensions.is_some()));
        let Some(s) = selection else { return };
        let height = if model.measure_source.is_some() {
            215.0
        } else {
            135.0
        };
        egui::TopBottomPanel::bottom(ui.id().with("properties"))
            .exact_height((ui.available_height() * 0.45).min(height))
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("details", s.index))
                    .show(ui, |ui| {
                        let kind = if is_group(rows, s.index) {
                            "Group"
                        } else {
                            "Component"
                        };
                        ui.strong(format!("{kind} · #{}", s.index + 1));
                        ui.label(s.path(rows));
                        ui.label(format!("Visible: {} / {}", s.shown, s.leaves))
                            .on_hover_text(
                                "Visible components in this selection. Groups are not counted.",
                            );
                        ui.weak(format!(
                            "{} display triangles",
                            rows[s.index].indices.len() / 3
                        ))
                        .on_hover_text(
                            "Full selection, including hidden components. Not a CAD face count.",
                        );
                        if model.measure_source.is_some() && s.shown > 0 {
                            self.measure(ui, model, s, dimensions);
                        }
                    });
            });
    }

    fn measure(
        &mut self,
        ui: &mut egui::Ui,
        model: &Geometry,
        s: Selection,
        dimensions: Option<&Dimensions>,
    ) {
        let Some(dimensions) = dimensions else {
            ui.weak("Measurements paused");
            return;
        };
        if let Some(result) = &self.result {
            ui.strong("Visible selection");
            match result {
                Ok(text) => ui.label(text.replace(" · ", "\n")),
                Err(error) => ui.colored_label(ui.visuals().error_fg_color, error),
            };
        } else if self.pending.is_some() {
            ui.spinner();
        } else if let Some(source) = &model.measure_source {
            let help =
                "Assembly XYZ bounds for visible components. Area and volume for one closed solid.";
            if ui.button("Measure selection").on_hover_text(help).clicked() {
                self.pending = Some(dimensions.component_properties(
                    ui.ctx(),
                    source,
                    model.length_unit,
                    s.mask.clone(),
                ));
                self.target = Some((s.index, s.mask));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<Component> {
        [
            (0, "Root", 0..21),
            (1, "Pair", 0..12),
            (2, "Block", 0..9),
            (2, "Block", 9..12),
            (1, "Pair", 12..21),
            (2, "Block", 12..21),
        ]
        .into_iter()
        .map(|(depth, name, indices)| Component {
            depth,
            name: name.into(),
            indices,
        })
        .collect()
    }

    #[test]
    fn component_scope_uses_only_visible_leaves_in_the_selected_branch() {
        let rows = rows();
        let hidden = HashSet::from([2]);
        let group = Selection::new(&rows, 1, &hidden);
        assert_eq!((group.leaves, group.shown, group.outside), (2, 1, true));
        assert_eq!(group.mask, "010");
        let part = Selection::new(&rows, 5, &hidden);
        assert_eq!(part.path(&rows), "Root › Pair › Block");
        assert_eq!(part.mask, "001");
        assert_eq!(Selection::new(&rows, 2, &hidden).shown, 0);
        let root = Selection::new(&rows, 0, &hidden);
        assert_eq!(root.mask, "011");
        assert!(!root.outside);
    }

    #[test]
    fn component_answers_are_scoped_to_both_row_and_filter() {
        let rows = rows();
        let current = Selection::new(&rows, 4, &HashSet::new());
        let mut state = Properties {
            result: Some(Ok("saved".into())),
            target: Some((4, "001".into())),
            ..Default::default()
        };
        state.update(Some(&current));
        assert!(state.result.is_some());
        state.update(Some(&Selection::new(&rows, 5, &HashSet::new())));
        assert!(state.result.is_none() && state.target.is_none());
        state.target = Some((1, "110".into()));
        state.update(Some(&Selection::new(&rows, 1, &HashSet::from([2]))));
        assert!(state.target.is_none());
        state.target = Some((1, "110".into()));
        state.update(None);
        assert!(state.target.is_none());
    }
}
