//! A snapshot of the loaded tree, not the assembly's external references.
use super::{LoadResult, csv_text};
use crate::step::{Component, ComponentStyle, Geometry};
use std::collections::{HashMap, HashSet};

pub(crate) struct Inventory(Vec<Row>);

#[derive(Clone, Copy)]
struct NameCounts {
    first_row: usize,
    total: usize,
    visible: usize,
    triangles: usize,
    visible_triangles: usize,
}

struct Row {
    parent: Option<usize>,
    name: String,
    group: bool,
    leaves: usize,
    shown: usize,
    triangles: usize,
    visible_triangles: usize,
    same_name: Option<NameCounts>,
    style: Option<ComponentStyle>,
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
    pub(crate) fn snapshot(model: &Geometry, hidden: &HashSet<usize>) -> Self {
        let mut inventory = Self::from_rows(&model.components, hidden);
        if !model.colors.is_empty() {
            for (i, row) in inventory.0.iter_mut().enumerate() {
                row.style = model.component_style(i);
            }
        }
        inventory
    }

    pub(super) fn from_rows(components: &[Component], hidden: &HashSet<usize>) -> Self {
        let mut ancestors = Vec::new();
        let mut rows = Vec::with_capacity(components.len());
        let mut names = HashMap::new();
        for (i, component) in components.iter().enumerate() {
            ancestors.truncate(component.depth);
            let group = components
                .get(i + 1)
                .is_some_and(|next| next.depth > component.depth);
            let visible = !group && !hidden.contains(&i);
            let triangles = component.indices.len() / 3;
            let visible_triangles = if visible { triangles } else { 0 };
            // Match selection properties before redaction: two directory
            // prefixes can produce identical CSV labels for distinct names.
            if !group {
                let counts = names.entry(component.name.as_str()).or_insert(NameCounts {
                    first_row: i + 1,
                    total: 0,
                    visible: 0,
                    triangles: 0,
                    visible_triangles: 0,
                });
                counts.total += 1;
                counts.visible += usize::from(visible);
                counts.triangles += triangles;
                counts.visible_triangles += visible_triangles;
            }
            rows.push(Row {
                parent: ancestors.last().copied(),
                name: label(&component.name),
                group,
                leaves: usize::from(!group),
                shown: usize::from(visible),
                triangles,
                visible_triangles,
                same_name: None,
                style: None,
            });
            ancestors.push(i);
        }
        // Each child contributes exactly once, including repeated copies.
        for i in (0..rows.len()).rev() {
            if !rows[i].group {
                rows[i].same_name = Some(names[components[i].name.as_str()]);
            }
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
                "First same-name row",
                "Same-name components",
                "Visible same-name components",
                "Same-name display triangles",
                "Visible same-name display triangles",
                "Styled display triangles",
                "Display sRGB",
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
                    row.same_name.map(|n| n.first_row),
                    row.same_name.map(|n| n.total),
                    row.same_name.map(|n| n.visible),
                    row.same_name.map(|n| n.triangles),
                    row.same_name.map(|n| n.visible_triangles),
                    row.style.as_ref().map(|s| s.triangles),
                    row.style.map(|s| s.srgb),
                ))
                .map_err(|e| e.to_string())?;
        }
        writer.into_inner().map_err(|e| e.to_string())
    }
}
