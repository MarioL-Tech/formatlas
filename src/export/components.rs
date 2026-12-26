//! A snapshot of the loaded tree, not the assembly's external references.
use super::{LoadResult, csv_text};
use crate::step::Component;
use std::collections::HashSet;

pub(crate) struct Inventory(Vec<Row>);

struct Row {
    parent: Option<usize>,
    name: String,
    group: bool,
    leaves: usize,
    shown: usize,
    triangles: usize,
    visible_triangles: usize,
}

fn label(name: &str) -> String {
    // STEP joins occurrence and product with " / ". Strip directories
    // from either label before checking the resulting cell for formulas.
    let mut result = String::new();
    for part in name.split(" / ") {
        let base = part.rsplit(['/', '\\']).next().unwrap_or("").trim();
        if !base.is_empty() {
            if !result.is_empty() {
                result.push_str(" / ");
            }
            result.push_str(base);
        }
    }
    csv_text(if result.is_empty() {
        "Component"
    } else {
        &result
    })
}

impl Inventory {
    pub(crate) fn snapshot(components: &[Component], hidden: &HashSet<usize>) -> Self {
        let mut ancestors = Vec::new();
        let mut rows = Vec::with_capacity(components.len());
        for (i, component) in components.iter().enumerate() {
            ancestors.truncate(component.depth);
            let group = components
                .get(i + 1)
                .is_some_and(|next| next.depth > component.depth);
            let visible = !group && !hidden.contains(&i);
            let triangles = component.indices.len() / 3;
            rows.push(Row {
                parent: ancestors.last().copied(),
                name: label(&component.name),
                group,
                leaves: usize::from(!group),
                shown: usize::from(visible),
                triangles,
                visible_triangles: if visible { triangles } else { 0 },
            });
            ancestors.push(i);
        }
        // Each child contributes exactly once, including repeated copies.
        for i in (1..rows.len()).rev() {
            if let Some(parent) = rows[i].parent {
                rows[parent].leaves += rows[i].leaves;
                rows[parent].shown += rows[i].shown;
                rows[parent].visible_triangles += rows[i].visible_triangles;
            }
        }
        Self(rows)
    }

    pub(super) fn csv(self) -> LoadResult<Vec<u8>> {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(Vec::new());
        writer
            .write_record([
                "Row",
                "Parent row",
                "Type",
                "Label",
                "Components",
                "Visible components",
                "Display triangles",
                "Visible display triangles",
            ])
            .map_err(|e| e.to_string())?;
        for (i, row) in self.0.into_iter().enumerate() {
            writer
                .serialize((
                    i + 1,
                    row.parent.map(|p| p + 1),
                    if row.group { "Group" } else { "Component" },
                    row.name,
                    row.leaves,
                    row.shown,
                    row.triangles,
                    row.visible_triangles,
                ))
                .map_err(|e| e.to_string())?;
        }
        writer.into_inner().map_err(|e| e.to_string())
    }
}
