use super::{Component, HashSet, Job, Range, is_group};
use crate::{dimensions::Dimensions, loaders::LoadResult, step::Geometry};
use eframe::egui;
use std::cell::OnceCell;

#[derive(Default)]
struct SameName {
    total: usize,
    shown: usize,
    triangles: usize,
    visible_triangles: usize,
    next: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Selection,
    SameName,
}

pub(super) struct Selection {
    pub(super) index: usize,
    path: String,
    parent: Option<usize>,
    mask: String,
    pub(super) leaves: usize,
    pub(super) shown: usize,
    first_hidden: Option<usize>,
    same_name: SameName,
    visible_triangles: usize,
    most_triangles: Option<(usize, usize)>,
    color_detail: OnceCell<Option<String>>,
    pub(super) outside: bool,
}

impl Selection {
    // The mesh is immutable. Don't rescan its triangles on redraw.
    fn color_detail(&self, model: &Geometry) -> Option<&str> {
        self.color_detail
            .get_or_init(|| {
                let style = model.component_style(self.index)?;
                let total = model.components[self.index].indices.len() / 3;
                Some(if style.triangles == 0 {
                    "No styled triangles".into()
                } else {
                    format!(
                        "Color: {} · {} / {total} styled",
                        style.srgb, style.triangles
                    )
                })
            })
            .as_deref()
    }

    pub(super) fn isolate_same_name_count(&self, hidden: usize) -> Option<usize> {
        // The visibility mask has one ASCII digit per leaf, including hidden ones.
        // A group has no same-name count. Leave the entire tree to Show all.
        let leaves = self.mask.len();
        let count = self.same_name.total;
        let already_isolated = self.same_name.shown == count && leaves - hidden == count;
        (count > 1 && count < leaves && !already_isolated).then_some(count)
    }

    fn can_measure(&self, scope: Scope) -> bool {
        self.shown > 0 && (scope == Scope::Selection || self.same_name.shown > 1)
    }

    // Build the extra leaf mask only when the user requests it, not
    // on every selection or redraw of the properties panel.
    fn measurement_mask(
        &self,
        scope: Scope,
        rows: &[Component],
        hidden: &HashSet<usize>,
    ) -> String {
        if scope == Scope::Selection {
            return self.mask.clone();
        }
        let mut mask = String::with_capacity(self.mask.len());
        for (i, row) in rows.iter().enumerate() {
            if !is_group(rows, i) {
                let include = row.name == rows[self.index].name && !hidden.contains(&i);
                mask.push(if include { '1' } else { '0' });
            }
        }
        mask
    }

    pub(super) fn new(
        rows: &[Component],
        index: usize,
        mut ranges: Option<&[Range<usize>]>,
    ) -> Self {
        let mut mask = String::with_capacity(rows.len());
        let mut leaves = 0;
        let mut shown = 0;
        let mut first_hidden = None;
        let mut same_name = SameName::default();
        let mut first = None;
        let leaf = !is_group(rows, index);
        let mut visible_triangles = 0;
        let mut most_triangles = None;
        let mut outside = false;
        for (i, row) in rows.iter().enumerate() {
            if is_group(rows, i) {
                continue;
            }
            let member = rows[index].indices.contains(&row.indices.start);
            // Draw ranges cover complete leaves in index order. Consume
            // each once, even when it spans several sibling groups.
            let enabled = ranges.as_mut().is_none_or(|ranges| {
                if ranges.first().is_some_and(|r| r.end <= row.indices.start) {
                    *ranges = &ranges[1..];
                }
                ranges.first().is_some_and(|r| r.start <= row.indices.start)
            });
            let count = row.indices.len() / 3;
            // Equal labels need not mean equal geometry or display detail.
            if leaf && row.name == rows[index].name {
                same_name.total += 1;
                same_name.triangles += count;
                if enabled {
                    same_name.shown += 1;
                    same_name.visible_triangles += count;
                }
                if i < index {
                    first.get_or_insert(i);
                } else if i > index {
                    same_name.next.get_or_insert(i);
                }
            }
            let visible = member && enabled;
            outside |= !member && enabled;
            leaves += usize::from(member);
            shown += usize::from(visible);
            if visible {
                visible_triangles += count;
                // Skip a selected leaf itself. Keep the first occurrence on ties.
                if i != index && most_triangles.is_none_or(|(_, best)| count > best) {
                    most_triangles = Some((i, count));
                }
            } else if member && i != index {
                first_hidden.get_or_insert(i);
            }
            mask.push(if visible { '1' } else { '0' });
        }
        same_name.next = same_name.next.or(first);
        let mut depth = rows[index].depth;
        let mut path = vec![rows[index].name.as_str()];
        let mut parent = None;
        for (i, row) in rows[..index].iter().enumerate().rev() {
            if depth == 0 {
                break;
            }
            if row.depth < depth {
                parent.get_or_insert(i);
                path.push(&row.name);
                depth = row.depth;
            }
        }
        path.reverse();
        Self {
            index,
            path: path.join(" › "),
            parent,
            mask,
            leaves,
            shown,
            first_hidden,
            same_name,
            visible_triangles,
            most_triangles,
            color_detail: OnceCell::new(),
            outside,
        }
    }
}

#[derive(Default)]
pub(super) struct Properties {
    pending: Option<Job<String>>,
    target: Option<(usize, Scope)>,
    result: Option<LoadResult<String>>,
}

impl Properties {
    // Keep at most one worker outstanding, but never publish a late answer
    // under another row, even when both occurrences have the same name.
    // Panel::set_hidden also invalidates the target on every visibility edit.
    pub(super) fn update(&mut self, current: Option<&Selection>) {
        if let Some((index, _)) = self.target
            && current.map(|s| s.index) != Some(index)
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
        selection: Option<&Selection>,
        dimensions: Option<&Dimensions>,
        hidden: &HashSet<usize>,
    ) -> Option<usize> {
        let rows = &model.components;
        self.update(selection.filter(|_| dimensions.is_some()));
        let s = selection?;
        let mut jump = None;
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
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{kind} · #{}", s.index + 1));
                            if let Some(i) = s.parent
                                && ui
                                    .small_button(format!("Parent #{}", i + 1))
                                    .on_hover_text(format!("Select {}", rows[i].name))
                                    .clicked()
                            {
                                jump = Some(i);
                            }
                        });
                        ui.label(&s.path);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("Visible: {} / {}", s.shown, s.leaves))
                                .on_hover_text(
                                    "Visible components in this selection. Groups are not counted.",
                                );
                            if let Some(i) = s.first_hidden
                                && ui.small_button(format!("First hidden #{}", i + 1))
                                    .on_hover_text(format!(
                                        "Select {} without showing it. Clears the search if needed to reveal the row.",
                                        rows[i].name
                                    ))
                                    .clicked()
                            {
                                jump = Some(i);
                            }
                        });
                        let total = rows[s.index].indices.len() / 3;
                        ui.weak(if s.visible_triangles == total {
                            format!("{total} display triangles")
                        } else {
                            format!(
                                "{} / {total} display triangles visible",
                                s.visible_triangles
                            )
                        })
                        .on_hover_text(
                            "Component visibility only, before clipping. Not a CAD face count.",
                        );
                        if let Some(detail) = s.color_detail(model) {
                            ui.label(detail).on_hover_text(
                                "Saved sRGB on this component's display triangles, even if hidden. Mixed means several colors. Unstyled triangles don't count. Not a material.",
                            );
                        }
                        if let Some(i) = s.same_name.next {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!(
                                    "Same name: {} / {} visible",
                                    s.same_name.shown, s.same_name.total
                                ))
                                .on_hover_text("Exact component names across the whole tree, including this row. Names do not establish part identity.");
                                if ui.small_button(format!("Next #{}", i + 1))
                                    .on_hover_text("Select the next component with this name, even if hidden. Clears the search if needed.")
                                    .clicked()
                                {
                                    jump = Some(i);
                                }
                            });
                            ui.weak(format!(
                                "Same-name triangles: {} / {} visible",
                                s.same_name.visible_triangles, s.same_name.triangles
                            ))
                            .on_hover_text("Display triangles across all components with this name, before clipping. Each component contributes its own count.");
                        }
                        if let Some((i, count)) = s.most_triangles {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Most triangles:");
                                if ui.small_button(format!("#{} · {count}", i + 1))
                                    .on_hover_text(format!(
                                        "Select {}. Includes visible parts outside the search. Clears the search if needed to show the row.",
                                        rows[i].name
                                    ))
                                    .clicked()
                                {
                                    jump = Some(i);
                                }
                            });
                        }
                        if model.measure_source.is_some() && s.shown > 0 {
                            self.measure(ui, model, s, dimensions, hidden);
                        }
                    });
            });
        jump
    }

    fn measure(
        &mut self,
        ui: &mut egui::Ui,
        model: &Geometry,
        s: &Selection,
        dimensions: Option<&Dimensions>,
        hidden: &HashSet<usize>,
    ) {
        let Some(dimensions) = dimensions else {
            ui.weak("Measurements paused");
            return;
        };
        if self.pending.is_some() {
            ui.spinner();
            return;
        }
        let Some(source) = &model.measure_source else {
            return;
        };
        let active = self.target.map(|(_, scope)| scope);
        if let (Some(scope), Some(result)) = (active, &self.result) {
            match scope {
                Scope::Selection => ui.strong("Visible selection"),
                Scope::SameName => ui.strong(format!("Same name · {} visible", s.same_name.shown)),
            };
            match result {
                Ok(text) => ui.label(text.replace(" · ", "\n")),
                Err(error) => ui.colored_label(ui.visuals().error_fg_color, error),
            };
        }
        for scope in [Scope::Selection, Scope::SameName] {
            if !s.can_measure(scope) || active == Some(scope) {
                continue;
            }
            let (button, help) = match scope {
                Scope::Selection => (
                    ui.button("Measure selection"),
                    "Size and min/max coordinates along the assembly axes for visible components. If each is one closed solid, also show area, volume and volume center. Overlaps count per solid.",
                ),
                Scope::SameName => (
                    ui.button(format!("Measure same name ({})", s.same_name.shown)),
                    "Measure all visible components with this exact name, even outside the search. They may be different parts. The center is weighted by volume, not material. Overlaps count per solid.",
                ),
            };
            if button.on_hover_text(help).clicked() {
                self.pending = Some(dimensions.component_properties(
                    ui.ctx(),
                    source,
                    model.length_unit,
                    s.measurement_mask(scope, &model.components, hidden),
                ));
                self.target = Some((s.index, scope));
                self.result = None;
                return;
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
    fn color_detail_belongs_to_the_placement_not_its_name_or_visibility() {
        let mut bytes = b"formatlas-mesh-v4\n3 9 detail mm 1\n".to_vec();
        bytes.extend([0; 9 * 24]);
        for i in 0u32..9 {
            bytes.extend(i.to_le_bytes());
        }
        bytes.extend(b"formatlas-colors-v1\n");
        for rgba in [[0; 4], [102, 51, 204, 255], [0; 4]] {
            bytes.extend(rgba.repeat(3));
        }
        bytes.extend(b"formatlas-components-v1\n0\t0\tFrame\n1\t2\tPin\n1\t1\tPin\n");
        let model = crate::step::decode(&bytes).unwrap();
        let rows = &model.components;
        let mut panel = super::super::Panel::default();
        panel.apply_saved_visibility(rows, &[false, true]);
        for (i, expected) in [
            (1, Some("Color: #6633CC · 1 / 2 styled")),
            (2, Some("No styled triangles")),
            (0, None),
        ] {
            panel.reveal(rows, i);
            panel.refresh_selection(rows);
            let s = panel.selection.as_ref().unwrap();
            assert_eq!(s.color_detail(&model), expected);
        }
    }

    #[test]
    fn same_name_wraps_across_branches_without_showing_hidden_parts() {
        use super::super::{Action, Panel};

        let mut rows = rows();
        rows[1].name = "Block".into();
        let mut panel = Panel::default();
        panel.reveal(&rows, 3);
        panel.apply(&rows, Action::Isolate).unwrap();
        panel.query = "#4".into();
        panel.filter_changed(&rows);
        panel.reveal(&rows, 3);
        for target in [5, 2, 3] {
            panel.refresh_selection(&rows);
            let s = panel.selection.as_ref().unwrap();
            let names = &s.same_name;
            assert_eq!((names.shown, names.total, names.next), (1, 3, Some(target)));
            assert_eq!((names.visible_triangles, names.triangles), (1, 7));
            assert_eq!(s.mask, if s.index == 3 { "010" } else { "000" });
            panel.select_match(&rows, target);
            assert!(panel.query.is_empty());
        }
        assert_eq!(
            panel.apply(&rows, Action::ExitIsolation).as_deref(),
            Some("")
        );
        for name in ["block", "Block plate", "Block "] {
            rows[3].name = name.into();
            for i in [1, 3] {
                let s = Selection::new(&rows, i, panel.visible.as_deref());
                assert_eq!(s.same_name.next, None);
            }
            let s = Selection::new(&rows, 2, panel.visible.as_deref());
            assert_eq!(
                (s.same_name.visible_triangles, s.same_name.triangles),
                (6, 6)
            );
            assert_eq!(
                (s.same_name.shown, s.same_name.total, s.same_name.next),
                (2, 2, Some(5))
            );
        }
    }

    #[test]
    fn same_name_detail_changes_when_the_visible_copy_changes() {
        use super::super::Panel;

        let rows = rows();
        let mut panel = Panel::default();
        for (mask, expected) in [
            ([true, false, false], 3),
            ([false, true, false], 1),
            ([false, false, false], 0),
        ] {
            panel.apply_saved_visibility(&rows, &mask);
            panel.reveal(&rows, 5);
            panel.refresh_selection(&rows);
            let selection = panel.selection.as_ref().unwrap();
            assert_eq!(selection.visible_triangles, 0);
            assert_eq!(selection.same_name.triangles, 7);
            assert_eq!(selection.same_name.visible_triangles, expected);
        }
    }

    #[test]
    fn measure_same_name_uses_visible_exact_leaves_even_outside_search() {
        use super::super::Panel;

        let mut rows = rows();
        rows[1].name = "Block".into();
        let mut panel = Panel::default();
        panel.apply_saved_visibility(&rows, &[true, false, true]);
        panel.query = "#3".into();
        panel.filter_changed(&rows);
        panel.reveal(&rows, 2);
        panel.refresh_selection(&rows);
        let s = panel.selection.as_ref().unwrap();
        assert!(s.can_measure(Scope::SameName));
        assert_eq!(
            s.measurement_mask(Scope::Selection, &rows, &panel.hidden),
            "100"
        );
        assert_eq!(
            s.measurement_mask(Scope::SameName, &rows, &panel.hidden),
            "101"
        );
        assert_eq!(panel.query, "#3");
        assert_eq!(panel.hidden, HashSet::from([3]));
        for i in [0, 1, 3, 4] {
            let s = Selection::new(&rows, i, panel.visible.as_deref());
            assert!(!s.can_measure(Scope::SameName));
        }
        for name in ["block", "Block plate", "Block "] {
            rows[5].name = name.into();
            let s = Selection::new(&rows, 2, panel.visible.as_deref());
            assert!(!s.can_measure(Scope::SameName));
        }
    }

    #[test]
    #[ignore = "requires formatlas-step-mesh on PATH"]
    fn same_name_measures_placed_step_solids_not_their_common_parent() {
        let model = crate::step::open(
            std::path::Path::new("tests/fixtures/nested.step"),
            crate::step::Format::Step,
        )
        .unwrap();
        let s = Selection::new(&model.components, 2, None);
        let dimensions = Dimensions::default();
        let read = |scope| {
            dimensions
                .component_properties(
                    &egui::Context::default(),
                    model.measure_source.as_ref().unwrap(),
                    model.length_unit,
                    s.measurement_mask(scope, &model.components, &HashSet::new()),
                )
                .wait()
                .unwrap()
        };
        let single = read(Scope::Selection);
        assert_eq!(
            single,
            "X 8 × Y 3 × Z 2 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 8  Y 3  Z 2 mm\nArea: 92 mm² · Volume: 48 mm³\nVolume center: X 4  Y 1.5  Z 1 mm"
        );
        assert_eq!(
            read(Scope::SameName),
            "X 30 × Y 20 × Z 12 mm\nMin: X 0  Y 0  Z 0 mm\nMax: X 30  Y 20  Z 12 mm\nSum of 2 solids (overlaps counted per solid)\nArea: 184 mm² · Volume: 96 mm³\nVolume center: X 15  Y 10  Z 6 mm"
        );
        assert_eq!(read(Scope::Selection), single);
    }

    #[test]
    fn selection_follows_merged_separate_and_empty_draw_ranges() {
        let rows = rows();
        let mut panel = super::super::Panel::default();
        for bits in 0..8 {
            let shown = [1, 2, 4].map(|bit| bits & bit != 0);
            panel.apply_saved_visibility(&rows, &shown);
            let selection = |i| Selection::new(&rows, i, panel.visible.as_deref());
            let root = selection(0);
            let mask: String = shown
                .map(|b| if b { '1' } else { '0' })
                .into_iter()
                .collect();
            assert_eq!(root.mask, mask);
            assert_eq!(selection(1).outside, shown[2]);
            for (j, i) in [2, 3, 5].into_iter().enumerate() {
                let part = selection(i);
                assert_eq!(part.shown, usize::from(shown[j]));
                assert_eq!(part.same_name.shown, root.shown);
                assert_eq!(part.outside, root.shown > part.shown);
            }
        }
    }

    #[test]
    fn component_scope_uses_only_visible_leaves_in_the_selected_branch() {
        let rows = rows();
        let visible = Some(std::slice::from_ref(&(9..21)));
        let group = Selection::new(&rows, 1, visible);
        assert_eq!((group.leaves, group.shown, group.outside), (2, 1, true));
        assert_eq!(group.mask, "010");
        let part = Selection::new(&rows, 5, visible);
        assert_eq!(
            (part.path.as_str(), part.parent),
            ("Root › Pair › Block", Some(4))
        );
        assert_eq!(part.mask, "001");
        assert_eq!(Selection::new(&rows, 2, visible).shown, 0);
        let root = Selection::new(&rows, 0, visible);
        assert_eq!(root.mask, "011");
        assert!(!root.outside);
    }

    #[test]
    fn first_hidden_stays_in_the_group_and_never_changes_visibility() {
        use super::super::{Action, Panel};

        let rows = rows();
        let mut panel = Panel::default();
        assert_eq!(
            Selection::new(&rows, 0, panel.visible.as_deref()).first_hidden,
            None
        );
        panel.apply_saved_visibility(&rows, &[false, false, true]);
        for (i, expected) in [(0, Some(2)), (1, Some(2)), (2, None), (4, None)] {
            assert_eq!(
                Selection::new(&rows, i, panel.visible.as_deref()).first_hidden,
                expected
            );
        }

        panel.apply_saved_visibility(&rows, &[true, false, true]);
        panel.reveal(&rows, 1);
        assert_eq!(panel.apply(&rows, Action::IsolateVisible).unwrap(), "100");
        panel.collapsed.extend([1, 4]);
        panel.query = "#5".into();
        panel.filter_changed(&rows);
        panel.reveal(&rows, 4);
        panel.refresh_selection(&rows);
        let target = panel.selection.as_ref().unwrap().first_hidden.unwrap();
        assert_eq!(target, 5);
        panel.reveal(&rows, target);
        panel.refresh_selection(&rows);
        assert!(panel.query.is_empty());
        assert_eq!(panel.collapsed, HashSet::from([1]));
        assert_eq!(panel.selection.as_ref().unwrap().mask, "000");
        assert_eq!(panel.hidden, HashSet::from([3, 5]));
        assert_eq!(panel.apply(&rows, Action::ExitIsolation).unwrap(), "101");
    }

    #[test]
    fn most_triangles_follows_visible_occurrences_not_names_or_search_hits() {
        use super::super::Panel;

        let rows = rows();
        let mut panel = Panel {
            query: "#1".into(),
            ..Default::default()
        };
        panel.filter_changed(&rows);
        panel.reveal(&rows, 0);
        panel.refresh_selection(&rows);
        let (target, count) = panel.selection.as_ref().unwrap().most_triangles.unwrap();
        assert_eq!((target, count), (2, 3));
        panel.reveal(&rows, target);
        assert!(panel.query.is_empty());
        panel.refresh_selection(&rows);
        assert_eq!(panel.selection.as_ref().unwrap().most_triangles, None);

        panel.apply_saved_visibility(&rows, &[false, true, true]);
        for (index, expected) in [(0, Some((5, 3))), (1, Some((3, 1))), (4, Some((5, 3)))] {
            panel.reveal(&rows, index);
            panel.refresh_selection(&rows);
            assert_eq!(panel.selection.as_ref().unwrap().most_triangles, expected);
        }
        panel.apply_saved_visibility(&rows, &[false, false, true]);
        panel.reveal(&rows, 1);
        panel.refresh_selection(&rows);
        assert_eq!(panel.selection.as_ref().unwrap().most_triangles, None);
    }

    #[test]
    fn parent_is_the_actual_ancestor_even_when_names_and_ranges_repeat() {
        let rows = rows();
        let visible = Some(std::slice::from_ref(&(9..21)));
        let expected = [
            (None, 4),
            (Some(0), 1),
            (Some(1), 0),
            (Some(1), 1),
            (Some(0), 3),
            (Some(4), 3),
        ];
        for (i, (parent, triangles)) in expected.into_iter().enumerate() {
            let selection = Selection::new(&rows, i, visible);
            assert_eq!(selection.parent, parent);
            assert_eq!(selection.visible_triangles, triangles);
        }
    }

    #[test]
    fn selection_survives_redraws_but_not_changes_to_the_same_rows_visibility() {
        use super::super::{Action, Panel};

        let rows = rows();
        let mut panel = Panel::default();
        panel.reveal(&rows, 1);
        panel.refresh_selection(&rows);
        let mask = panel.selection.as_ref().unwrap().mask.as_ptr();
        panel.refresh_selection(&rows);
        assert_eq!(panel.selection.as_ref().unwrap().mask.as_ptr(), mask);

        panel.apply_saved_visibility(&rows, &[false, true, true]);
        panel.reveal(&rows, 1);
        panel.refresh_selection(&rows);
        let group = panel.selection.as_ref().unwrap();
        assert_eq!((group.mask.as_str(), group.visible_triangles), ("010", 1));
        panel.apply(&rows, Action::Isolate).unwrap();
        assert!(panel.selection.is_none());
        panel.reveal(&rows, 1);
        panel.refresh_selection(&rows);
        let group = panel.selection.as_ref().unwrap();
        assert_eq!((group.mask.as_str(), group.visible_triangles), ("110", 4));
        assert!(!group.outside);
        panel.apply(&rows, Action::ExitIsolation).unwrap();
        panel.reveal(&rows, 1);
        panel.refresh_selection(&rows);
        assert_eq!(panel.selection.as_ref().unwrap().mask, "010");

        panel.reveal(&rows, 4);
        panel.refresh_selection(&rows);
        let other = panel.selection.as_ref().unwrap();
        assert_eq!(
            (other.path.as_str(), other.mask.as_str()),
            ("Root › Pair", "001")
        );
        panel.selected = None;
        panel.refresh_selection(&rows);
        assert!(panel.selection.is_none());
    }

    #[test]
    fn component_answers_are_scoped_to_both_row_and_filter() {
        let rows = rows();
        let current = Selection::new(&rows, 4, None);
        let mut state = Properties {
            result: Some(Ok("saved".into())),
            target: Some((4, Scope::Selection)),
            ..Default::default()
        };
        state.update(Some(&current));
        assert!(state.result.is_some());
        state.update(Some(&Selection::new(&rows, 5, None)));
        assert!(state.result.is_none() && state.target.is_none());
        state.target = Some((1, Scope::Selection));
        state.update(None);
        assert!(state.target.is_none());
        state.target = Some((1, Scope::Selection));
        let mut panel = super::super::Panel {
            properties: state,
            ..Default::default()
        };
        panel.apply_saved_visibility(&rows, &[false, true, true]);
        assert!(panel.properties.target.is_none());
    }

    #[test]
    fn same_name_answer_expires_when_a_different_copy_is_visible() {
        let rows = rows();
        let mut panel = super::super::Panel::default();
        panel.apply_saved_visibility(&rows, &[true, true, false]);
        let first = Selection::new(&rows, 2, panel.visible.as_deref());
        panel.properties.target = Some((2, Scope::SameName));
        panel.properties.result = Some(Ok("two solids".into()));
        panel.properties.update(Some(&first));
        assert!(panel.properties.result.is_some());
        panel.apply_saved_visibility(&rows, &[true, false, true]);
        let other = Selection::new(&rows, 2, panel.visible.as_deref());
        assert_eq!(first.mask, other.mask);
        assert_eq!(first.same_name.shown, other.same_name.shown);
        panel.properties.update(Some(&other));
        assert!(panel.properties.result.is_none() && panel.properties.target.is_none());
    }
}
