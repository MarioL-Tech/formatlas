use crate::loaders::LoadResult;
use std::ops::Range;

pub(super) const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 5120; // Includes root and groups; see native/step_assembly.cpp.
const INVALID: &str = "Invalid STEP assembly table.";

#[derive(Debug)]
pub struct Component {
    pub depth: usize,
    pub name: String,
    pub indices: Range<usize>,
}

pub(crate) struct ComponentStyle {
    pub triangles: usize,
    pub srgb: String,
}

impl super::Geometry {
    pub(crate) fn component_style(&self, index: usize) -> Option<ComponentStyle> {
        let row = &self.components[index];
        if self.colors.is_empty()
            || self
                .components
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth)
        {
            return None;
        }
        // The decoder requires all three corners to agree. Count each
        // indexed triangle once, never unused vertices or the fallback blue.
        let mut triangles = 0;
        let mut first = None;
        let mut mixed = false;
        for face in self.indices[row.indices.clone()].chunks_exact(3) {
            let rgba = self.colors[face[0] as usize];
            if rgba[3] != 0 {
                triangles += 1;
                mixed |= *first.get_or_insert(rgba) != rgba;
            }
        }
        let srgb = match first {
            None => String::new(),
            Some(_) if mixed => "Mixed".into(),
            Some([r, g, b, _]) => format!("#{r:02X}{g:02X}{b:02X}"),
        };
        Some(ComponentStyle { triangles, srgb })
    }
}

// Rows follow the same depth-first traversal as the indexed face mesh.
// Leaves own consecutive triangles. Groups cover exactly their descendants.
pub(super) fn decode(bytes: &[u8], indices: usize) -> LoadResult<Vec<Component>> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if bytes.len() > MAX_BYTES || !bytes.ends_with(b"\n") {
        return Err(INVALID.into());
    }
    let rows = bytes
        .strip_prefix(b"formatlas-components-v1\n")
        .ok_or(INVALID)?;
    let text = String::from_utf8_lossy(rows);
    let mut components: Vec<Component> = Vec::new();
    let mut parents: Vec<usize> = Vec::new();
    let mut start = 0usize;
    for row in text.lines() {
        let mut fields = row.splitn(3, '\t');
        let depth = fields
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or(INVALID)?;
        let triangles = fields
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or(INVALID)?;
        let name = fields.next().ok_or(INVALID)?;
        if components.len() >= MAX_ROWS
            || depth > 32
            || depth > parents.len()
            || (depth == 0) != components.is_empty()
            || name.chars().any(char::is_control)
        {
            return Err(INVALID.into());
        }
        parents.truncate(depth);
        let end = triangles
            .checked_mul(3)
            .and_then(|n| start.checked_add(n))
            .filter(|&n| n <= indices)
            .ok_or(INVALID)?;
        if triangles == 0 {
            parents.push(components.len());
        } else {
            for &parent in &parents {
                components[parent].indices.end = end;
            }
        }
        components.push(Component {
            depth,
            name: if name.trim().is_empty() {
                "Component".into()
            } else {
                name.trim().into()
            },
            indices: start..end,
        });
        start = end;
    }
    if components.len() < 2 || start != indices || components.iter().any(|c| c.indices.is_empty()) {
        return Err(INVALID.into());
    }
    Ok(components)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximum_tree_fits_even_with_full_occurrence_and_product_labels() {
        let label = "A".repeat(192);
        let leaf = format!("1\t1\t{label} / {label}\n");
        let mut table = format!("formatlas-components-v1\n0\t0\t{label}\n");
        table.push_str(&leaf.repeat(5119));
        let rows = decode(table.as_bytes(), 5119 * 3).unwrap();
        assert_eq!(rows.len(), 5120);
        assert_eq!(rows[0].indices, 0..5119 * 3);
        assert_eq!(rows[5119].indices, 5118 * 3..5119 * 3);
        table.push_str(&leaf);
        assert!(table.len() < MAX_BYTES);
        assert!(decode(table.as_bytes(), 5120 * 3).is_err());
    }

    #[test]
    fn only_accepts_complete_bounded_trees() {
        let parse = |rows| decode(format!("formatlas-components-v1\n{rows}").as_bytes(), 6);
        let tree = parse("0\t0\tRoot\n1\t1\tLeft\n1\t1\tRight\n").unwrap();
        assert_eq!(tree[0].indices, 0..6);
        assert_eq!(tree[1].indices, 0..3);
        assert_eq!(tree[2].indices, 3..6);
        for bad in [
            "0\t0\tRoot\n1\t1\tMissing\n",
            "0\t0\tRoot\n1\t3\tOverflow\n",
            "0\t0\tRoot\n1\t0\tEmpty\n1\t2\tPart\n",
            "0\t0\tRoot\n2\t2\tNested\n",
            "0\t0\tRoot\n1\t1\tLeaf\n2\t1\tChild\n",
            "0\t1\tOne\n0\t1\tTwo\n",
            "0\t0\tRoot\n1\t18446744073709551615\tOverflow\n",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
