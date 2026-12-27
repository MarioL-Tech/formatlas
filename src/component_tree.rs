//! Folding for depth-first occurrence lists. Row indices are stable even
//! when a repeated subassembly has the same name and children as another.
use std::collections::HashSet;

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

/// Keep matches and their ancestors without modifying the saved folds.
/// Visit every row in reverse order, even a parent already kept for context.
pub fn matching_rows<T>(
    rows: &[T],
    depth: impl Fn(&T) -> usize,
    mut matches: impl FnMut(usize, &T) -> bool,
) -> Vec<usize> {
    let mut indices = Vec::new();
    let mut below = 0;
    for (i, row) in rows.iter().enumerate().rev() {
        let level = depth(row);
        if matches(i, row) || level < below {
            indices.push(i);
            below = level;
        }
    }
    indices.reverse();
    indices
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
