use std::{collections::HashSet, ops::Range, sync::Arc};

use eframe::egui;

use crate::{cad_renderer::CadMesh, loaders::Job, step::Component};

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub(super) selected: Option<usize>,
    scroll_to_selection: bool,
    collapsed: HashSet<usize>,
    hidden: HashSet<usize>,
    pub visible: Option<Arc<[Range<usize>]>>,
    pub(super) pending: Option<Job<Option<usize>>>,
}

#[derive(Clone, Copy)]
enum Action {
    Hide,
    Show,
    Isolate,
    All,
}

fn is_group(rows: &[Component], i: usize) -> bool {
    rows.get(i + 1)
        .is_some_and(|next| next.depth > rows[i].depth)
}

impl Panel {
    pub fn pick(
        &mut self,
        ctx: &egui::Context,
        mesh: &Arc<CadMesh>,
        (origin, direction): (glam::Vec3, glam::Vec3),
        plane: glam::Vec4,
    ) {
        if self.pending.is_some() {
            return;
        }
        let mesh = mesh.clone();
        let visible = self.visible.clone();
        self.pending = Some(Job::spawn(ctx, move || {
            let CadMesh::Step(model) = mesh.as_ref() else {
                return Ok(None);
            };
            Ok(super::pick::occurrence(
                model,
                visible.as_deref(),
                origin,
                direction,
                plane,
            ))
        }));
    }

    pub fn cancel_pick(&mut self) {
        self.pending = None;
    }

    pub(super) fn reveal(&mut self, rows: &[Component], index: usize) {
        self.open = true;
        self.selected = Some(index);
        self.scroll_to_selection = true;
        let mut depth = rows[index].depth;
        for i in (0..index).rev() {
            if rows[i].depth < depth {
                self.collapsed.remove(&i);
                depth = rows[i].depth;
            }
        }
    }

    pub fn highlight(&self, rows: &[Component]) -> Option<Range<usize>> {
        self.selected
            .filter(|_| self.open)
            .map(|i| rows[i].indices.clone())
    }

    fn apply(&mut self, rows: &[Component], action: Action) -> Option<String> {
        let selection = &rows[self.selected.unwrap_or(0)].indices;
        let mut hidden = HashSet::new();
        let mut any_visible = false;
        for (i, row) in rows.iter().enumerate() {
            if is_group(rows, i) {
                continue;
            }
            let member = selection.contains(&row.indices.start);
            let hide = match action {
                Action::Hide => member || self.hidden.contains(&i),
                Action::Show => !member && self.hidden.contains(&i),
                Action::Isolate => !member,
                Action::All => false,
            };
            if hide {
                hidden.insert(i);
            } else {
                any_visible = true;
            }
        }
        if !any_visible || hidden == self.hidden {
            return None;
        }
        Some(self.set_hidden(rows, hidden))
    }

    /// Saved visibility is in leaf order. Groups own no triangles of their own.
    pub fn apply_saved_visibility(&mut self, rows: &[Component], mask: &[bool]) -> String {
        let leaves = (0..rows.len()).filter(|&i| !is_group(rows, i));
        debug_assert_eq!(leaves.clone().count(), mask.len());
        let hidden = leaves
            .zip(mask)
            .filter_map(|(i, &visible)| (!visible).then_some(i))
            .collect();
        self.set_hidden(rows, hidden)
    }

    fn set_hidden(&mut self, rows: &[Component], hidden: HashSet<usize>) -> String {
        self.cancel_pick();
        self.selected = None;
        self.hidden = hidden;
        if self.hidden.is_empty() {
            self.visible = None;
            return String::new();
        }
        let mut mask = String::new();
        let mut visible: Vec<Range<usize>> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if is_group(rows, i) {
                continue;
            }
            if self.hidden.contains(&i) {
                mask.push('0');
            } else {
                mask.push('1');
                if let Some(last) = visible.last_mut()
                    && last.end == row.indices.start
                {
                    last.end = row.indices.end;
                } else {
                    visible.push(row.indices.clone());
                }
            }
        }
        self.visible = Some(visible.into());
        mask
    }

    fn controls(&self, ui: &mut egui::Ui, rows: &[Component]) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            if let Some(i) = self.selected {
                let selection = &rows[i].indices;
                let mut inside = false;
                let mut outside = false;
                let mut hidden = false;
                for (j, row) in rows.iter().enumerate() {
                    if is_group(rows, j) {
                        continue;
                    }
                    if selection.contains(&row.indices.start) {
                        hidden |= self.hidden.contains(&j);
                        inside |= !self.hidden.contains(&j);
                    } else {
                        outside |= !self.hidden.contains(&j);
                    }
                }
                if inside
                    && ui
                        .add_enabled(outside, egui::Button::new("Hide"))
                        .on_disabled_hover_text("Keep at least one component visible.")
                        .clicked()
                {
                    action = Some(Action::Hide);
                }
                if hidden && ui.button("Show").clicked() {
                    action = Some(Action::Show);
                }
                if i != 0 && ui.button("Isolate").clicked() {
                    action = Some(Action::Isolate);
                }
            }
            if !self.hidden.is_empty() && ui.button("Show all").clicked() {
                action = Some(Action::All);
            }
        });
        action
    }

    fn visible_rows(&self, rows: &[Component]) -> Vec<usize> {
        let mut hidden_below = usize::MAX;
        let mut visible = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if row.depth <= hidden_below {
                visible.push(i);
                hidden_below = if self.collapsed.contains(&i) {
                    row.depth
                } else {
                    usize::MAX
                };
            }
        }
        visible
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Component]) -> Option<String> {
        if let Some(result) = self.pending.as_ref().and_then(Job::poll) {
            self.pending = None;
            if let Ok(index) = result {
                if let Some(i) = index {
                    self.reveal(rows, i);
                } else {
                    self.selected = None;
                }
                ui.ctx().request_repaint();
            }
        }
        if !self.open || rows.is_empty() {
            return None;
        }
        let mut change = None;
        egui::SidePanel::right(ui.id().with("assembly"))
            .default_width(220.0)
            .width_range(140.0..=(ui.available_width() * 0.45).clamp(140.0, 420.0))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("Components");
                    if self.selected.is_some() && ui.small_button("Clear").clicked() {
                        self.cancel_pick();
                        self.selected = None;
                    }
                    if self.pending.is_some() {
                        ui.spinner();
                    }
                });
                if let Some(action) = self.controls(ui, rows) {
                    change = self.apply(rows, action);
                }
                ui.separator();
                let visible = self.visible_rows(rows);
                let height = ui.spacing().interact_size.y;
                let mut scroll = egui::ScrollArea::both();
                if std::mem::take(&mut self.scroll_to_selection)
                    && let Some(index) = self.selected
                {
                    let row = visible.partition_point(|&i| i < index);
                    let y = row as f32 * (height + ui.spacing().item_spacing.y);
                    scroll = scroll.scroll_offset(egui::vec2(
                        (rows[index].depth as f32 * 14.0 - 20.0).max(0.0),
                        (y - ui.available_height() * 0.5).max(0.0),
                    ));
                }
                scroll.show_rows(ui, height, visible.len(), |ui, range| {
                    for &index in &visible[range] {
                        let row = &rows[index];
                        ui.push_id(index, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(row.depth as f32 * 14.0);
                                if is_group(rows, index) {
                                    let collapsed = self.collapsed.contains(&index);
                                    if ui
                                        .add_sized(
                                            [22.0, height],
                                            egui::Button::new(if collapsed { "+" } else { "−" }),
                                        )
                                        .clicked()
                                    {
                                        if collapsed {
                                            self.collapsed.remove(&index);
                                        } else {
                                            self.collapsed.insert(index);
                                        }
                                    }
                                } else {
                                    ui.add_space(22.0 + ui.spacing().item_spacing.x);
                                }
                                let selected = self.selected == Some(index);
                                let mut name = egui::RichText::new(&row.name);
                                if self.hidden.contains(&index) {
                                    name = name.weak().strikethrough();
                                }
                                if ui.selectable_label(selected, name).clicked() {
                                    self.cancel_pick();
                                    self.selected = (!selected).then_some(index);
                                }
                            });
                        });
                    }
                });
            });
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_visibility_replaces_manual_filter_and_clears_pick() {
        let rows =
            [(0, 0..12), (1, 0..3), (1, 3..6), (1, 6..9), (1, 9..12)].map(|(depth, indices)| {
                Component {
                    depth,
                    indices,
                    name: "Block".into(),
                }
            });
        let mut panel = Panel::default();
        let mask = [true, true, false, true];
        assert_eq!(panel.apply_saved_visibility(&rows, &mask), "1101");
        assert_eq!(panel.visible.as_deref(), Some(&[0..6, 9..12][..]));
        panel.selected = Some(4);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("0001"));
        assert_eq!(panel.apply_saved_visibility(&rows, &mask), "1101");
        panel.selected = Some(2);
        panel.pending = Some(Job::spawn(&egui::Context::default(), || Ok(Some(2))));
        assert_eq!(panel.apply_saved_visibility(&rows, &mask), "1101");
        assert!(panel.selected.is_none());
        assert!(panel.pending.is_none());
        assert_eq!(panel.apply_saved_visibility(&rows, &[false; 4]), "0000");
        assert_eq!(panel.visible.as_deref(), Some(&[][..]));
        assert_eq!(panel.apply(&rows, Action::All).as_deref(), Some(""));
        assert!(panel.visible.is_none());
    }

    #[test]
    fn saved_visibility_skips_groups_even_when_a_parent_and_leaf_share_a_range() {
        let rows =
            [(0, 0..6), (1, 0..3), (2, 0..3), (1, 3..6), (2, 3..6)].map(|(depth, indices)| {
                Component {
                    depth,
                    indices,
                    name: "Repeated".into(),
                }
            });
        let mut panel = Panel::default();
        panel.collapsed.extend([0, 1, 3]);
        assert_eq!(panel.apply_saved_visibility(&rows, &[true, false]), "10");
        panel.reveal(&rows, 4);
        assert_eq!(panel.visible_rows(&rows), [0, 1, 3, 4]);
        assert_eq!(panel.hidden, HashSet::from([4]));
        assert_eq!(panel.highlight(&rows), Some(3..6));
        assert_eq!(panel.apply(&rows, Action::Show).as_deref(), Some(""));
        panel.reveal(&rows, 1);
        assert_eq!(panel.apply(&rows, Action::Hide).as_deref(), Some("01"));
        assert_eq!(panel.hidden, HashSet::from([2]));
    }

    #[test]
    fn hiding_and_collapsing_are_independent_for_repeated_occurrences() {
        let rows = [
            (0, 0..12),
            (1, 0..6),
            (2, 0..3),
            (2, 3..6),
            (1, 6..12),
            (2, 6..9),
            (2, 9..12),
        ]
        .map(|(depth, indices)| Component {
            depth,
            indices,
            name: "Block".into(),
        });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        assert_eq!(panel.visible_rows(&rows), [0, 1, 4, 5, 6]);
        panel.selected = Some(5);
        assert_eq!(panel.apply(&rows, Action::Hide).as_deref(), Some("1101"));
        assert_eq!(panel.visible.as_deref().unwrap(), [0..6, 9..12]);
        panel.selected = Some(1);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("1100"));
        panel.selected = Some(1);
        assert_eq!(panel.apply(&rows, Action::Hide), None);
        panel.selected = Some(5);
        assert_eq!(panel.apply(&rows, Action::Show).as_deref(), Some("1110"));
        assert_eq!(panel.apply(&rows, Action::All).as_deref(), Some(""));
        assert!(panel.visible.is_none());
        panel.collapsed.extend([0, 4]);
        panel.reveal(&rows, 3);
        assert_eq!(panel.visible_rows(&rows), [0, 1, 2, 3, 4]);
        assert_eq!(panel.highlight(&rows), Some(3..6));
    }
}
