use std::{collections::HashSet, ops::Range, sync::Arc};

use eframe::egui;

mod properties;

use crate::{
    cad_renderer::{CadMesh, explode::Placement},
    component_tree,
    loaders::{Job, LoadResult},
    step::Component,
};

type Pick = Box<dyn FnOnce(std::sync::Weak<()>) -> LoadResult<Option<usize>> + Send>;

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub(super) selected: Option<usize>,
    scroll_to_selection: bool,
    collapsed: HashSet<usize>,
    query: String,
    hidden_only: bool,
    folded: Option<Arc<[usize]>>,
    filtered: Option<component_tree::SearchRows>,
    isolate_matches: Option<usize>,
    hide_matches: Option<usize>,
    pub(super) hidden: HashSet<usize>,
    before_isolation: Option<HashSet<usize>>,
    pub visible: Option<Arc<[Range<usize>]>>,
    pub(super) pending: Option<Job<Option<usize>>>,
    pick_lifetime: Option<Arc<()>>,
    queued: Option<Pick>,
    bounds: Arc<super::pick::Bounds>,
    selection: Option<properties::Selection>,
    properties: properties::Properties,
}

#[derive(Clone, Copy)]
enum Action {
    Hide,
    HideMatches,
    Show,
    ShowMatches,
    Isolate,
    IsolateVisible,
    IsolateSameName,
    IsolateMatches,
    ExitIsolation,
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
        placements: Option<Arc<[Placement]>>,
    ) {
        let mesh = mesh.clone();
        let visible = self.visible.clone();
        let bounds = self.bounds.clone();
        self.submit_pick(
            ctx,
            Box::new(move |lifetime| {
                let CadMesh::Step(model) = mesh.as_ref() else {
                    return Ok(None);
                };
                Ok(super::pick::occurrence(
                    model,
                    &bounds,
                    visible.as_deref(),
                    (origin, direction),
                    plane,
                    placements.as_deref(),
                    || lifetime.strong_count() == 0,
                ))
            }),
        );
    }

    fn submit_pick(&mut self, ctx: &egui::Context, pick: Pick) {
        // Keep only the latest click behind a running triangle scan.
        if self.pending.is_some() {
            // Interrupt the old scan, but wait for it to finish before
            // starting another. Dropping the panel also expires its token.
            self.pick_lifetime = None;
            self.queued = Some(pick);
        } else {
            let lifetime = Arc::new(());
            let token = Arc::downgrade(&lifetime);
            self.pick_lifetime = Some(lifetime);
            self.pending = Some(Job::spawn(ctx, move || pick(token)));
        }
    }

    fn poll_pick(&mut self, ctx: &egui::Context, rows: &[Component]) {
        let Some(result) = self.pending.as_ref().and_then(Job::poll) else {
            return;
        };
        self.pending = None;
        self.pick_lifetime = None;
        if let Some(pick) = self.queued.take() {
            // Never flash the obsolete hit or clear selection for an old miss.
            self.submit_pick(ctx, pick);
        } else if let Ok(index) = result {
            if let Some(i) = index {
                self.reveal(rows, i);
            } else {
                self.selected = None;
            }
            ctx.request_repaint();
        }
    }

    pub fn cancel_pick(&mut self) {
        self.pick_lifetime = None;
        self.queued = None;
        self.pending = None;
    }

    pub(super) fn reveal(&mut self, rows: &[Component], index: usize) {
        self.open = true;
        self.selected = Some(index);
        self.scroll_to_selection = true;
        if self
            .filtered
            .as_ref()
            .is_some_and(|hits| hits.visible.binary_search(&index).is_ok())
        {
            return;
        }
        self.query.clear();
        self.hidden_only = false;
        self.filtered = None;
        self.isolate_matches = None;
        self.hide_matches = None;
        let before = self.collapsed.len();
        component_tree::reveal(index, |i| rows[i].depth, &mut self.collapsed);
        if self.collapsed.len() != before {
            self.folded = None;
        }
    }

    pub fn highlight(&self, rows: &[Component]) -> Option<Range<usize>> {
        self.selected
            .filter(|_| self.open)
            .map(|i| rows[i].indices.clone())
    }

    // Hidden only makes direct hits hidden leaves, never context groups.
    // If every hidden leaf matches, Show all already does the same job.
    fn hidden_matches(&self) -> Option<&[usize]> {
        let hits = &self.filtered.as_ref()?.direct;
        (self.hidden_only && !hits.is_empty() && hits.len() < self.hidden.len()).then_some(hits)
    }

    fn apply(&mut self, rows: &[Component], action: Action) -> Option<String> {
        if let Action::ExitIsolation = action {
            let previous = self.before_isolation.take()?;
            return Some(self.set_hidden(rows, previous));
        }
        if let Action::ShowMatches = action {
            let hits = self.hidden_matches()?;
            let mut hidden = self.hidden.clone();
            for i in hits {
                hidden.remove(i);
            }
            self.before_isolation = None;
            return Some(self.set_hidden(rows, hidden));
        }
        if let Action::IsolateSameName = action {
            let selection = self.selection.as_ref()?;
            if self.selected != Some(selection.index) {
                return None;
            }
            selection.isolate_same_name_count(self.hidden.len())?;
        }
        let mut hidden = HashSet::new();
        let matches = match action {
            Action::IsolateMatches => {
                self.isolate_matches?;
                let hits = &self.filtered.as_ref()?.direct[..];
                // Unmatched rows bound the hidden leaves, even in nested trees.
                hidden.reserve(rows.len() - hits.len());
                hits
            }
            Action::HideMatches => {
                hidden.reserve(self.hidden.len() + self.hide_matches?);
                &self.filtered.as_ref()?.direct[..]
            }
            _ => &[],
        };
        let selection = &rows[self.selected.unwrap_or(0)];
        let mut matches = matches.iter().copied().peekable();
        let mut any_visible = false;
        for (i, row) in rows.iter().enumerate() {
            // Direct hits are in tree order. Consume group hits too, but
            // never include their children unless they match independently.
            let matched = matches.next_if_eq(&i).is_some();
            if is_group(rows, i) {
                continue;
            }
            let member = selection.indices.contains(&row.indices.start);
            let hide = match action {
                Action::Hide => member || self.hidden.contains(&i),
                Action::HideMatches => matched || self.hidden.contains(&i),
                Action::Show => !member && self.hidden.contains(&i),
                Action::Isolate => !member,
                Action::IsolateVisible => !member || self.hidden.contains(&i),
                Action::IsolateSameName => row.name != selection.name,
                Action::IsolateMatches => !matched,
                Action::ExitIsolation | Action::ShowMatches => unreachable!(),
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
        // Moving between isolated parts should not lose the original view.
        if let Action::Isolate
        | Action::IsolateVisible
        | Action::IsolateSameName
        | Action::IsolateMatches = action
        {
            self.before_isolation
                .get_or_insert_with(|| std::mem::take(&mut self.hidden));
        } else {
            self.before_isolation = None;
        }
        Some(self.set_hidden(rows, hidden))
    }

    /// Saved visibility is in leaf order. Groups own no triangles of their own.
    pub fn apply_saved_visibility(&mut self, rows: &[Component], mask: &[bool]) -> String {
        self.before_isolation = None;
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
        // A different set of namesakes can be visible even when the
        // selected leaf, its own mask and the name count all stay the same.
        self.properties.update(None);
        self.selected = None;
        self.selection = None;
        self.hidden = hidden;
        if self.hidden_only {
            self.hidden_only = !self.hidden.is_empty();
            self.filter_changed(rows);
        } else {
            self.refresh_match_actions(rows);
        }
        if self.hidden.is_empty() {
            self.visible = None;
            return String::new();
        }
        // Mark hidden row IDs once instead of hashing every leaf. The
        // measurement mask below skips groups; its offsets are not row IDs.
        let mut hidden_rows = vec![false; rows.len()];
        for &i in &self.hidden {
            hidden_rows[i] = true;
        }
        let mut mask = String::with_capacity(rows.len());
        let mut visible: Vec<Range<usize>> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if is_group(rows, i) {
                continue;
            }
            if hidden_rows[i] {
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

    // The panel belongs to one immutable tree. Visibility changes go through
    // set_hidden, even when a saved state immediately reselects the same row.
    fn refresh_selection(&mut self, rows: &[Component]) {
        if self.selection.as_ref().map(|s| s.index) != self.selected {
            self.selection = self
                .selected
                .map(|i| properties::Selection::new(rows, i, self.visible.as_deref()));
        }
    }

    fn controls(
        &self,
        ui: &mut egui::Ui,
        selection: Option<&properties::Selection>,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            if let Some(s) = selection {
                if s.shown > 0
                    && ui
                        .add_enabled(s.outside, egui::Button::new("Hide"))
                        .on_disabled_hover_text("Keep at least one component visible.")
                        .clicked()
                {
                    action = Some(Action::Hide);
                }
                if s.shown < s.leaves && ui.button("Show").clicked() {
                    action = Some(Action::Show);
                }
                if self.selected != Some(0)
                    && ui
                        .button("Isolate")
                        .on_hover_text("Show the entire selection, including hidden parts. Hide everything else.")
                        .clicked()
                {
                    action = Some(Action::Isolate);
                }
                if s.outside && s.shown > 0 && s.shown < s.leaves
                    && ui
                        .button("Isolate visible")
                        .on_hover_text("Hide everything outside this group. Keep hidden parts hidden.")
                        .clicked()
                {
                    action = Some(Action::IsolateVisible);
                }
                if let Some(count) = s.isolate_same_name_count(self.hidden.len())
                    && ui.button(format!("Isolate same name ({count})"))
                        .on_hover_text("Show all components with this exact name, including hidden copies and those outside the search. They may be different parts.")
                        .clicked()
                {
                    action = Some(Action::IsolateSameName);
                }
            }
            if let Some(count) = self.isolate_matches
                && ui.button(format!("Isolate matches ({count})"))
                    .on_hover_text("Show matching parts, including hidden copies. Group names do not bring in their children.")
                    .clicked()
            {
                action = Some(Action::IsolateMatches);
            }
            if let Some(count) = self.hide_matches
                && ui.button(format!("Hide matches ({count})"))
                    .on_hover_text("Hide visible matching parts across the tree. Other parts stay as they are. Ends isolation.")
                    .clicked()
            {
                action = Some(Action::HideMatches);
            }
            if self.before_isolation.is_some()
                && ui
                    .button("Exit isolation")
                    .on_hover_text("Restore visibility from before the first isolation.")
                    .clicked()
            {
                action = Some(Action::ExitIsolation);
            }
            if !self.hidden.is_empty() && ui.button("Show all").clicked() {
                action = Some(Action::All);
            }
            if let Some(hits) = self.hidden_matches()
                && ui
                    .button(format!("Show matches ({})", hits.len()))
                    .on_hover_text("Show only the matching hidden parts. Keep other parts as they are. Ends isolation.")
                    .clicked()
            {
                action = Some(Action::ShowMatches);
            }
        });
        action
    }

    fn filter_changed(&mut self, rows: &[Component]) {
        self.cancel_pick();
        self.selected = None;
        self.scroll_to_selection = false;
        // Labels and row numbers stay fixed for the lifetime of the model.
        // Don't lowercase every label again on each frame while orbiting.
        let query = self.query.trim().to_lowercase();
        self.filtered = (self.hidden_only || !query.is_empty()).then(|| {
            let number = component_tree::csv_number(&query);
            component_tree::matching_rows(
                rows,
                |row| row.depth,
                |i, row| {
                    if self.hidden_only && !self.hidden.contains(&i) {
                        false
                    } else if query.is_empty() {
                        true
                    } else if let Some(target) = number {
                        target == i + 1
                    } else {
                        row.name.to_lowercase().contains(&query)
                    }
                },
            )
        });
        self.refresh_match_actions(rows);
    }

    // Recompute only on search or visibility edits, not on every frame.
    fn refresh_match_actions(&mut self, rows: &[Component]) {
        self.isolate_matches = None;
        self.hide_matches = None;
        let Some(hits) = self.filtered.as_ref().filter(|_| !self.hidden_only) else {
            return;
        };
        let parts = hits.direct.iter().filter(|&&i| !is_group(rows, i));
        let count = parts.clone().count();
        if count < 2 {
            return;
        }
        let leaves = (0..rows.len()).filter(|&i| !is_group(rows, i)).count();
        let visible = leaves - self.hidden.len();
        let shown = parts.filter(|i| !self.hidden.contains(i)).count();
        let already_isolated = visible == count && shown == count;
        self.isolate_matches = (count < leaves && !already_isolated).then_some(count);
        self.hide_matches = (shown >= 2 && shown < visible).then_some(shown);
    }

    fn select_match(&mut self, rows: &[Component], index: usize) {
        self.cancel_pick();
        self.reveal(rows, index);
    }

    fn visible_rows(&mut self, rows: &[Component]) -> Arc<[usize]> {
        // The panel owns one immutable tree. Search temporarily bypasses
        // folds; hiding geometry never removes a row from the tree.
        let indices = self
            .filtered
            .as_ref()
            .map(|hits| &hits.visible)
            .unwrap_or_else(|| {
                self.folded.get_or_insert_with(|| {
                    component_tree::visible_rows(rows.iter().map(|row| row.depth), &self.collapsed)
                        .into()
                })
            });
        Arc::clone(indices)
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &crate::step::Geometry,
        dimensions: Option<&super::Dimensions>,
    ) -> Option<String> {
        let rows = &model.components;
        self.poll_pick(ui.ctx(), rows);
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
                let mut reset = false;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.hidden_only || !self.query.is_empty(), egui::Button::new("×").small())
                        .on_hover_text("Clear search and Hidden only")
                        .clicked()
                    {
                        self.query.clear();
                        self.hidden_only = false;
                        reset = true;
                    }
                    reset |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.query)
                                .id_salt("component-search")
                                .hint_text("Name or #row")
                                .char_limit(256)
                                .desired_width(f32::INFINITY),
                        )
                        .on_hover_text(
                            "Filter the tree only. Group actions still affect all descendants.",
                        )
                        .changed();
                });
                if !self.hidden.is_empty() {
                    reset |= ui.checkbox(&mut self.hidden_only, format!("Hidden only ({})", self.hidden.len()))
                        .on_hover_text("Find hidden components without changing visibility. Groups are shown for context.")
                        .changed();
                }
                if reset {
                    self.filter_changed(rows);
                }
                if let Some(i) = self
                    .filtered
                    .as_ref()
                    .and_then(|hits| hits.navigation(ui, self.selected))
                {
                    self.select_match(rows, i);
                }
                self.refresh_selection(rows);
                if let Some(action) = self.controls(ui, self.selection.as_ref()) {
                    change = self.apply(rows, action);
                }
                if let Some(target) =
                    self.properties
                        .show(ui, model, self.selection.as_ref(), dimensions, &self.hidden)
                {
                    self.cancel_pick();
                    self.reveal(rows, target);
                }
                ui.separator();
                let visible = self.visible_rows(rows);
                if visible.is_empty() {
                    ui.weak("No matching components");
                    return;
                }
                let height = ui.spacing().interact_size.y;
                let mut scroll = egui::ScrollArea::both();
                if reset {
                    scroll = scroll.scroll_offset(egui::Vec2::ZERO);
                }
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
                                if self.filtered.is_some() {
                                    ui.weak(format!("#{}", index + 1));
                                } else if is_group(rows, index) {
                                    if component_tree::toggle(ui, index, &mut self.collapsed) {
                                        self.folded = None;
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

    impl Panel {
        fn step_match(&mut self, rows: &[Component], forward: bool) {
            if let Some(i) = self
                .filtered
                .as_ref()
                .and_then(|hits| hits.step(self.selected, forward))
            {
                self.select_match(rows, i);
            }
        }
    }

    #[test]
    fn redraws_share_row_lists_until_a_fold_opens_or_the_query_changes() {
        let rows = [(0, 0..6), (1, 0..3), (2, 0..3), (1, 3..6)].map(|(depth, indices)| Component {
            depth,
            indices,
            name: "Part".into(),
        });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        let folded = panel.visible_rows(&rows);
        assert_eq!(&*folded, [0, 1, 3]);
        panel.reveal(&rows, 3);
        panel.apply(&rows, Action::Hide).unwrap();
        assert!(Arc::ptr_eq(&folded, &panel.visible_rows(&rows)));

        panel.query = "#3".into();
        panel.filter_changed(&rows);
        let found = panel.visible_rows(&rows);
        panel.step_match(&rows, true);
        assert!(Arc::ptr_eq(&found, &panel.visible_rows(&rows)));
        assert_eq!(&*found, [0, 1, 2]);
        panel.query.clear();
        panel.filter_changed(&rows);
        assert!(Arc::ptr_eq(&folded, &panel.visible_rows(&rows)));
        panel.reveal(&rows, 2);
        assert_eq!(&*panel.visible_rows(&rows), [0, 1, 2, 3]);
        assert_eq!(&*folded, [0, 1, 3]);
        assert_eq!(&*found, [0, 1, 2]);
    }

    #[test]
    fn isolate_same_name_uses_exact_leaves_and_restores_the_original_view() {
        let rows = [
            (0, 0..21, "Root"),
            (1, 0..12, "Bolt"),
            (2, 0..3, "Bolt"),
            (2, 3..6, "BOLT"),
            (2, 6..12, "Bolt cap"),
            (1, 12..18, "Bolt"),
            (1, 18..21, "Bolt "),
        ]
        .map(|(depth, indices, name)| Component {
            depth,
            indices,
            name: name.into(),
        });
        let mut panel = Panel::default();
        panel.apply_saved_visibility(&rows, &[false, true, true, false, false]);
        for i in [0, 1, 3, 4, 6] {
            panel.reveal(&rows, i);
            panel.refresh_selection(&rows);
            assert!(panel.apply(&rows, Action::IsolateSameName).is_none());
        }
        panel.collapsed.insert(1);
        panel.hidden_only = true;
        panel.query = "#6".into();
        panel.filter_changed(&rows);
        panel.reveal(&rows, 5);
        panel.refresh_selection(&rows);
        let selection = panel.selection.as_ref().unwrap();
        assert_eq!(
            selection.isolate_same_name_count(panel.hidden.len()),
            Some(2)
        );
        assert_eq!(
            panel.apply(&rows, Action::IsolateSameName).as_deref(),
            Some("10010")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [0..3, 12..18]);
        assert!(panel.hidden_only && panel.visible_rows(&rows).is_empty());
        assert!(panel.selected.is_none() && panel.selection.is_none());
        panel.reveal(&rows, 5);
        panel.refresh_selection(&rows);
        assert!(panel.apply(&rows, Action::IsolateSameName).is_none());
        assert_eq!(
            panel.apply(&rows, Action::Isolate).as_deref(),
            Some("00010")
        );
        assert_eq!(
            panel.apply(&rows, Action::ExitIsolation).as_deref(),
            Some("01100")
        );
        assert!(panel.collapsed.contains(&1));
    }

    #[test]
    fn matching_groups_do_not_block_later_leaf_hits() {
        let rows = [
            (0, 0..12, "Kit"),
            (1, 0..6, "Kit"),
            (2, 0..3, "Nut"),
            (2, 3..6, "Kit"),
            (1, 6..12, "Kit"),
            (2, 6..9, "Bolt"),
            (2, 9..12, "Kit"),
        ]
        .map(|(depth, indices, name)| Component {
            depth,
            indices,
            name: name.into(),
        });
        let mut panel = Panel {
            query: "kit".into(),
            ..Default::default()
        };
        panel.filter_changed(&rows);
        assert_eq!(panel.isolate_matches, Some(2));
        assert_eq!(
            panel.apply(&rows, Action::IsolateMatches).as_deref(),
            Some("0101")
        );
    }

    #[test]
    fn hide_matches_counts_only_visible_leaves_and_preserves_other_parts() {
        let rows = [
            (0, 0..18, "Root"),
            (1, 0..9, "Bolt kit"),
            (2, 0..3, "Bolt"),
            (2, 3..6, "Nut"),
            (2, 6..9, "Bolt"),
            (1, 9..15, "Kit"),
            (2, 9..12, "BOLT"),
            (2, 12..15, "Pin"),
            (1, 15..18, "Cap"),
        ]
        .map(|(depth, indices, name)| Component {
            depth,
            indices,
            name: name.into(),
        });
        let mut panel = Panel {
            query: "bolt".into(),
            ..Default::default()
        };
        panel.collapsed.insert(1);
        panel.filter_changed(&rows);
        assert_eq!(panel.hide_matches, Some(3));
        panel.apply_saved_visibility(&rows, &[true, false, false, true, false, false]);
        assert!(panel.apply(&rows, Action::HideMatches).is_none());
        panel.apply_saved_visibility(&rows, &[true, true, false, false, false, false]);
        assert!(panel.apply(&rows, Action::HideMatches).is_none());
        panel.apply_saved_visibility(&rows, &[true, true, false, true, false, true]);
        assert_eq!(panel.hide_matches, Some(2));
        assert_eq!(panel.isolate_matches, Some(3));
        panel.selected = Some(1);
        assert_eq!(
            panel.apply(&rows, Action::HideMatches).as_deref(),
            Some("010001")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [3..6, 15..18]);
        assert!(panel.selected.is_none() && panel.hide_matches.is_none());
        assert_eq!(panel.query, "bolt");
        assert!(panel.collapsed.contains(&1));
        assert!(panel.apply(&rows, Action::HideMatches).is_none());
        panel.hidden_only = true;
        panel.filter_changed(&rows);
        assert!(panel.hide_matches.is_none());
        assert_eq!(
            panel.apply(&rows, Action::ShowMatches).as_deref(),
            Some("111101")
        );
        panel.hidden_only = false;
        panel.filter_changed(&rows);
        panel.selected = Some(1);
        panel.apply(&rows, Action::Isolate).unwrap();
        assert_eq!(panel.hide_matches, Some(2));
        assert_eq!(
            panel.apply(&rows, Action::HideMatches).as_deref(),
            Some("010000")
        );
        assert!(panel.apply(&rows, Action::ExitIsolation).is_none());
        panel.apply(&rows, Action::All).unwrap();
        assert_eq!(panel.hide_matches, Some(3));
        panel.reveal(&rows, 8);
        assert!(panel.apply(&rows, Action::HideMatches).is_none());
    }

    #[test]
    fn isolate_matches_uses_only_direct_parts_and_keeps_first_restore_point() {
        let rows = [
            (0, 0..15, "Root"),
            (1, 0..9, "Bolt kit"),
            (2, 0..3, "Bolt"),
            (2, 3..6, "Nut"),
            (2, 6..9, "Pin"),
            (1, 9..12, "BOLT"),
            (1, 12..15, "Nut"),
        ]
        .map(|(depth, indices, name)| Component {
            depth,
            indices,
            name: name.into(),
        });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        panel.apply_saved_visibility(&rows, &[false, true, true, true, false]);
        panel.query = "bolt".into();
        panel.filter_changed(&rows);
        panel.selected = Some(1);
        assert_eq!(panel.isolate_matches, Some(2));
        assert_eq!(
            panel.apply(&rows, Action::IsolateMatches).as_deref(),
            Some("10010")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [0..3, 9..12]);
        assert!(panel.selected.is_none() && panel.isolate_matches.is_none());
        assert!(panel.apply(&rows, Action::IsolateMatches).is_none());
        panel.query = "nut".into();
        panel.hidden_only = true;
        panel.filter_changed(&rows);
        assert!(panel.apply(&rows, Action::IsolateMatches).is_none());
        panel.hidden_only = false;
        panel.filter_changed(&rows);
        assert_eq!(
            panel.apply(&rows, Action::IsolateMatches).as_deref(),
            Some("01001")
        );
        assert_eq!(
            panel.apply(&rows, Action::ExitIsolation).as_deref(),
            Some("01110")
        );
        assert_eq!(panel.isolate_matches, Some(2));
        assert!(panel.collapsed.contains(&1));
        panel.reveal(&rows, 4);
        assert!(panel.isolate_matches.is_none());
        for query in ["kit", "#3", "pin", "missing"] {
            panel.query = query.into();
            panel.filter_changed(&rows);
            assert!(panel.isolate_matches.is_none());
        }
    }

    #[test]
    fn show_matches_restores_only_direct_hidden_hits_across_branches() {
        let rows = [
            (0, 0..15, "Root"),
            (1, 0..9, "Bolt kit"),
            (2, 0..3, "Bolt"),
            (2, 3..6, "Nut"),
            (2, 6..9, "Pin"),
            (1, 9..12, "BOLT"),
            (1, 12..15, "Nut"),
        ]
        .map(|(depth, indices, name)| Component {
            depth,
            indices,
            name: name.into(),
        });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        panel.selected = Some(4);
        assert_eq!(
            panel.apply(&rows, Action::Isolate).as_deref(),
            Some("00100")
        );
        panel.query = "bolt".into();
        panel.filter_changed(&rows);
        assert!(panel.apply(&rows, Action::ShowMatches).is_none());
        assert!(panel.before_isolation.is_some());
        panel.hidden_only = true;
        panel.filter_changed(&rows);
        panel.reveal(&rows, 1);
        assert_eq!(panel.hidden_matches().unwrap(), [2, 5]);
        assert_eq!(
            panel.apply(&rows, Action::ShowMatches).as_deref(),
            Some("10110")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [0..3, 6..12]);
        assert!(panel.before_isolation.is_none() && panel.selected.is_none());
        assert!(panel.hidden_only && panel.visible_rows(&rows).is_empty());
        assert_eq!(panel.query, "bolt");
        assert!(panel.collapsed.contains(&1));
        assert!(panel.apply(&rows, Action::ShowMatches).is_none());
        panel.query = "nut".into();
        panel.filter_changed(&rows);
        assert!(panel.hidden_matches().is_none());
        panel.query = "#4".into();
        panel.filter_changed(&rows);
        assert_eq!(
            panel.apply(&rows, Action::ShowMatches).as_deref(),
            Some("11110")
        );
    }

    #[test]
    fn hidden_search_tracks_occurrences_across_visibility_changes() {
        let rows =
            [(0, 0..9), (1, 0..6), (2, 0..3), (2, 3..6), (1, 6..9)].map(|(depth, indices)| {
                Component {
                    depth,
                    indices,
                    name: "Bolt".into(),
                }
            });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        panel.apply_saved_visibility(&rows, &[false, true, false]);
        let before = panel.visible.clone();
        panel.hidden_only = true;
        panel.filter_changed(&rows);
        assert_eq!(&*panel.visible_rows(&rows), [0, 1, 2, 4]);
        panel.step_match(&rows, true);
        assert_eq!(panel.selected, Some(2));
        assert_eq!(panel.visible, before);
        assert_eq!(panel.apply(&rows, Action::Show).as_deref(), Some("110"));
        assert_eq!(&*panel.visible_rows(&rows), [0, 4]);
        panel.query = "#4".into();
        panel.filter_changed(&rows);
        assert!(panel.visible_rows(&rows).is_empty());
        panel.apply_saved_visibility(&rows, &[true, false, false]);
        assert_eq!(&*panel.visible_rows(&rows), [0, 1, 3]);
        panel.apply_saved_visibility(&rows, &[true; 3]);
        assert!(!panel.hidden_only);
        assert_eq!(panel.query, "#4");
        assert_eq!(&*panel.visible_rows(&rows), [0, 1, 3]);
        panel.apply_saved_visibility(&rows, &[true, false, true]);
        panel.hidden_only = true;
        panel.filter_changed(&rows);
        panel.reveal(&rows, 4);
        assert!(!panel.hidden_only && panel.query.is_empty());
        assert_eq!(&*panel.visible_rows(&rows), [0, 1, 4]);
    }

    #[test]
    fn tree_search_keeps_occurrences_folds_and_visibility_independent() {
        let rows = [
            (0, "Frame", 0..12),
            (1, "Left", 0..6),
            (2, "Hülse", 0..3),
            (2, "Bolt", 3..6),
            (1, "Right", 6..12),
            (2, "Hülse", 6..9),
            (2, "Bolt", 9..12),
        ]
        .map(|(depth, name, indices)| Component {
            depth,
            name: name.into(),
            indices,
        });
        let mut panel = Panel::default();
        panel.collapsed.extend([1, 4]);
        panel.apply_saved_visibility(&rows, &[true, true, false, true]);
        let before = panel.visible.clone();
        for (query, expected) in [
            (" HÜL ", &[0, 1, 2, 4, 5][..]),
            ("#6", &[0, 4, 5]),
            ("#0", &[]),
            ("#999999999999999999999999", &[]),
            ("Left", &[0, 1]),
            ("  ", &[0, 1, 4]),
        ] {
            panel.query = query.into();
            panel.filter_changed(&rows);
            assert_eq!(panel.visible_rows(&rows).as_ref(), expected);
            assert_eq!(panel.hidden, HashSet::from([5]));
            assert_eq!(panel.visible, before);
        }
        panel.query = "bolt".into();
        panel.filter_changed(&rows);
        panel.reveal(&rows, 3);
        assert_eq!(panel.query, "bolt");
        assert_eq!(panel.collapsed, HashSet::from([1, 4]));
        panel.reveal(&rows, 2);
        assert!(panel.query.is_empty());
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 2, 3, 4]);
        assert_eq!(panel.highlight(&rows), Some(0..3));
        let ctx = egui::Context::default();
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(2))));
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(3))));
        panel.query = "#6".into();
        panel.filter_changed(&rows);
        assert!(panel.selected.is_none());
        assert!(panel.pending.is_none() && panel.queued.is_none());
        panel.selected = Some(4);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("0011"));
    }

    #[test]
    fn stepping_search_skips_context_but_visits_matching_groups_and_hidden_parts() {
        let rows = [
            (0, "Root", 0..6),
            (1, "Pin set", 0..3),
            (2, "Pin", 0..3),
            (1, "Pair", 3..6),
            (2, "Pin", 3..6),
        ]
        .map(|(depth, name, indices)| Component {
            depth,
            name: name.into(),
            indices,
        });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        panel.apply_saved_visibility(&rows, &[true, false]);
        panel.query = "pin".into();
        panel.filter_changed(&rows);
        assert_eq!(panel.filtered.as_ref().unwrap().direct, [1, 2, 4]);
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 2, 3, 4]);
        let ctx = egui::Context::default();
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(0))));
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(1))));
        for (forward, expected) in [(false, 4), (true, 1), (true, 2), (true, 4), (false, 2)] {
            panel.step_match(&rows, forward);
            assert_eq!(panel.selected, Some(expected));
            assert!(panel.scroll_to_selection);
            assert!(panel.pending.is_none() && panel.queued.is_none());
        }
        for (forward, expected) in [(true, 4), (false, 2)] {
            panel.reveal(&rows, 3);
            panel.step_match(&rows, forward);
            assert_eq!(panel.selected, Some(expected));
        }
        assert_eq!(panel.hidden, HashSet::from([4]));
        assert_eq!(panel.collapsed, HashSet::from([1]));
        panel.query = "#3".into();
        panel.filter_changed(&rows);
        panel.step_match(&rows, true);
        assert_eq!(panel.selected, Some(2));
        panel.reveal(&rows, 4);
        assert!(panel.filtered.is_none());
        panel.step_match(&rows, false);
        assert_eq!(panel.selected, Some(4));
    }

    #[test]
    fn scan_token_expires_on_replacement_cancellation_and_panel_drop() {
        use std::{sync::mpsc, time::Duration};

        let ctx = egui::Context::default();
        for action in 0..3 {
            let mut panel = Panel::default();
            let (send, receive) = mpsc::channel();
            let (resume, wait) = mpsc::channel();
            panel.submit_pick(
                &ctx,
                Box::new(move |token| {
                    send.send(token.strong_count()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    send.send(token.strong_count()).unwrap();
                    Ok(None)
                }),
            );
            let count = || receive.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(count(), 1);
            match action {
                0 => panel.submit_pick(&ctx, Box::new(|_| Ok(None))),
                1 => panel.cancel_pick(),
                _ => drop(panel),
            }
            resume.send(()).unwrap();
            assert_eq!(count(), 0);
        }
    }

    #[test]
    fn rapid_picks_run_only_first_and_last_and_apply_only_last() {
        use std::{
            sync::mpsc,
            time::{Duration, Instant},
        };

        let ctx = egui::Context::default();
        let rows = [0, 1, 1].map(|depth| Component {
            depth,
            indices: 0..3,
            name: "Repeated".into(),
        });
        for (first, last) in [(Some(1), None), (None, Some(2))] {
            let mut panel = Panel {
                selected: Some(0),
                ..Panel::default()
            };
            let (tx, rx) = mpsc::channel();
            for i in 0..100 {
                let tx = tx.clone();
                panel.submit_pick(
                    &ctx,
                    Box::new(move |_| {
                        tx.send(i).unwrap();
                        Ok(if i == 0 { first } else { last })
                    }),
                );
            }
            drop(tx);
            let deadline = Instant::now() + Duration::from_secs(5);
            while panel.pending.is_some() {
                assert!(Instant::now() < deadline);
                assert_eq!(panel.selected, Some(0));
                assert!(!panel.open);
                panel.poll_pick(&ctx, &rows);
                std::thread::yield_now();
            }
            assert!(panel.queued.is_none());
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), [0, 99]);
            assert_eq!(panel.selected, last);
            assert_eq!(panel.open, last.is_some());
        }
    }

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
        assert_eq!(panel.apply(&rows, Action::ExitIsolation), None);
        panel.selected = Some(2);
        let ctx = egui::Context::default();
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(2))));
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(4))));
        assert!(panel.queued.is_some());
        assert_eq!(panel.apply_saved_visibility(&rows, &mask), "1101");
        assert!(panel.selected.is_none());
        assert!(panel.pending.is_none());
        assert!(panel.queued.is_none());
        assert_eq!(panel.apply_saved_visibility(&rows, &[false; 4]), "0000");
        assert_eq!(panel.visible.as_deref(), Some(&[][..]));
        assert_eq!(panel.apply(&rows, Action::All).as_deref(), Some(""));
        assert!(panel.visible.is_none());
    }

    #[test]
    fn isolate_visible_keeps_hidden_children_and_restores_the_original_view() {
        let rows = [
            (0, 0..12),
            (1, 0..9),
            (2, 0..6),
            (3, 0..3),
            (3, 3..6),
            (2, 6..9),
            (1, 9..12),
        ]
        .map(|(depth, indices)| Component {
            depth,
            indices,
            name: "Copy".into(),
        });
        let mut panel = Panel::default();
        panel.apply_saved_visibility(&rows, &[true, false, true, true]);
        panel.query = "#2".into();
        panel.filter_changed(&rows);
        panel.selected = Some(1);
        assert_eq!(
            panel.apply(&rows, Action::IsolateVisible).as_deref(),
            Some("1010")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [0..3, 6..9]);
        assert_eq!(panel.query, "#2");
        panel.selected = Some(2);
        assert_eq!(
            panel.apply(&rows, Action::IsolateVisible).as_deref(),
            Some("1000")
        );
        panel.selected = Some(4);
        assert_eq!(panel.apply(&rows, Action::IsolateVisible), None);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("0100"));
        assert_eq!(
            panel.apply(&rows, Action::ExitIsolation).as_deref(),
            Some("1011")
        );
        assert_eq!(panel.hidden, HashSet::from([4]));
    }

    #[test]
    fn exit_isolation_restores_the_first_mask_across_search_and_repeated_parts() {
        let rows =
            [(0, 0..9), (1, 0..6), (2, 0..3), (2, 3..6), (1, 6..9)].map(|(depth, indices)| {
                Component {
                    depth,
                    indices,
                    name: "Copy".into(),
                }
            });
        let mut panel = Panel::default();
        panel.collapsed.insert(1);
        panel.apply_saved_visibility(&rows, &[true, false, true]);
        panel.selected = Some(1);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("110"));
        panel.query = "#4".into();
        panel.filter_changed(&rows);
        panel.selected = Some(3);
        assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("010"));
        panel.selected = Some(3);
        assert_eq!(panel.apply(&rows, Action::Hide), None);
        let ctx = egui::Context::default();
        panel.submit_pick(&ctx, Box::new(|_| Ok(Some(3))));
        panel.submit_pick(&ctx, Box::new(|_| Ok(None)));
        assert_eq!(
            panel.apply(&rows, Action::ExitIsolation).as_deref(),
            Some("101")
        );
        assert_eq!(panel.visible.as_deref().unwrap(), [0..3, 6..9]);
        assert_eq!(panel.hidden, HashSet::from([3]));
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 3]);
        assert!(panel.collapsed.contains(&1));
        assert!(panel.selected.is_none() && panel.pending.is_none() && panel.queued.is_none());
        assert_eq!(panel.apply(&rows, Action::ExitIsolation), None);

        for edit in [Action::Hide, Action::Show, Action::All] {
            panel.apply_saved_visibility(&rows, &[true, false, true]);
            panel.selected = Some(1);
            panel.apply(&rows, Action::Isolate).unwrap();
            panel.selected = Some(if matches!(edit, Action::Hide) { 2 } else { 4 });
            panel.apply(&rows, edit).unwrap();
            assert_eq!(panel.apply(&rows, Action::ExitIsolation), None);
        }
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
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 3, 4]);
        assert_eq!(panel.hidden, HashSet::from([4]));
        assert_eq!(panel.highlight(&rows), Some(3..6));
        assert_eq!(panel.apply(&rows, Action::Show).as_deref(), Some(""));
        panel.reveal(&rows, 1);
        assert_eq!(panel.apply(&rows, Action::Hide).as_deref(), Some("01"));
        assert_eq!(panel.hidden, HashSet::from([2]));
    }

    #[test]
    fn saved_visibility_coalesces_adjacent_leaves_across_nested_groups() {
        let rows = [
            (0, 0..30),
            (1, 0..9),
            (2, 0..6),
            (2, 6..9),
            (1, 9..30),
            (2, 9..21),
            (3, 9..21),
            (2, 21..30),
        ]
        .map(|(depth, indices)| Component {
            depth,
            indices,
            name: "Repeated".into(),
        });
        let mut panel = Panel::default();
        let merged = 6..21;
        for (mask, bits, ranges) in [
            (
                [false, true, true, false],
                "0110",
                std::slice::from_ref(&merged),
            ),
            ([true, false, false, true], "1001", &[0..6, 21..30][..]),
        ] {
            assert_eq!(panel.apply_saved_visibility(&rows, &mask), bits);
            assert_eq!(panel.visible.as_deref(), Some(ranges));
            panel.selected = Some(5);
            assert_eq!(panel.apply(&rows, Action::Isolate).as_deref(), Some("0010"));
            assert_eq!(
                panel.apply(&rows, Action::ExitIsolation).as_deref(),
                Some(bits)
            );
            assert_eq!(panel.visible.as_deref(), Some(ranges));
        }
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
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 4, 5, 6]);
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
        assert_eq!(panel.visible_rows(&rows).as_ref(), [0, 1, 2, 3, 4]);
        assert_eq!(panel.highlight(&rows), Some(3..6));
    }
}
