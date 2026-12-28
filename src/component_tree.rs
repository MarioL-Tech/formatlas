//! Folding for depth-first occurrence lists. Row indices are stable even
//! when a repeated subassembly has the same name and children as another.
use std::{collections::HashSet, sync::Arc};

use eframe::egui;

pub fn visible_rows(depths: impl Iterator<Item = usize>, collapsed: &HashSet<usize>) -> Vec<usize> {
    let mut hidden_below = usize::MAX;
    let mut visible = Vec::new();
    for (i, depth) in depths.enumerate() {
        if depth <= hidden_below {
            visible.push(i);
            hidden_below = if collapsed.contains(&i) {
                depth
            } else {
                usize::MAX
            };
        }
    }
    visible
}

// Callers compare against one-based CSV numbers. Overflow, like #0,
// matches nothing rather than falling back to a substring search.
pub fn csv_number(query: &str) -> Option<usize> {
    let digits = query.strip_prefix('#')?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().unwrap_or(0))
}

pub struct SearchRows {
    pub visible: Arc<[usize]>,
    pub direct: Vec<usize>,
}

impl SearchRows {
    pub fn step(&self, selected: Option<usize>, forward: bool) -> Option<usize> {
        let hits = &self.direct;
        if hits.is_empty() {
            return None;
        }
        // The current selection may be a parent shown only for context.
        let at = if forward {
            hits.partition_point(|&i| selected.is_some_and(|s| i <= s)) % hits.len()
        } else {
            let before = hits.partition_point(|&i| selected.is_some_and(|s| i < s));
            before.checked_sub(1).unwrap_or(hits.len() - 1)
        };
        Some(hits[at])
    }

    pub fn navigation(&self, ui: &mut egui::Ui, selected: Option<usize>) -> Option<usize> {
        let count = self.direct.len();
        if count == 0 {
            return None;
        }
        let mut target = None;
        ui.horizontal_wrapped(|ui| {
            for (label, hint, forward) in [
                ("Prev", "Previous match", false),
                ("Next", "Next match", true),
            ] {
                if ui.small_button(label).on_hover_text(hint).clicked() {
                    target = self.step(selected, forward);
                }
            }
            let current = target
                .or(selected)
                .and_then(|i| self.direct.binary_search(&i).ok());
            ui.weak(match current {
                Some(i) => format!("{} / {count}", i + 1),
                None => format!("– / {count}"),
            });
        });
        target
    }
}

/// Keep matches and their ancestors without modifying the saved folds.
pub fn matching_rows<T>(
    rows: &[T],
    depth: impl Fn(&T) -> usize,
    mut matches: impl FnMut(usize, &T) -> bool,
) -> SearchRows {
    let mut indices = Vec::new();
    let mut direct = Vec::new();
    let mut below = 0;
    for (i, row) in rows.iter().enumerate().rev() {
        let level = depth(row);
        let hit = matches(i, row);
        if hit {
            direct.push(i);
        }
        if hit || level < below {
            indices.push(i);
            below = level;
        }
    }
    indices.reverse();
    direct.reverse();
    SearchRows {
        visible: indices.into(),
        direct,
    }
}

pub fn reveal(index: usize, depth_at: impl Fn(usize) -> usize, collapsed: &mut HashSet<usize>) {
    let mut depth = depth_at(index);
    for i in (0..index).rev() {
        if depth == 0 {
            break;
        }
        if depth_at(i) < depth {
            collapsed.remove(&i);
            depth = depth_at(i);
        }
    }
}

pub fn toggle(ui: &mut egui::Ui, index: usize, collapsed: &mut HashSet<usize>) -> bool {
    let closed = collapsed.contains(&index);
    if ui
        .add_sized(
            [22.0, ui.spacing().interact_size.y],
            egui::Button::new(if closed { "+" } else { "−" }),
        )
        .on_hover_text(if closed { "Expand" } else { "Collapse" })
        .clicked()
    {
        if closed {
            collapsed.remove(&index);
        } else {
            collapsed.insert(index);
        }
        return true;
    }
    false
}
