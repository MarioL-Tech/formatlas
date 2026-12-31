//! Inventory of saved component occurrences; no geometry or external links.

use std::collections::{HashMap, HashSet};

use roxmltree::{Document, Node, ParsingOptions};

use crate::loaders::LoadResult;

const NS: &str = "http://www.solidworks.com/sw2003/schema";
const MAX_NODES: u32 = 4096;
const MAX_XML_BYTES: usize = 4 * 1024 * 1024;
const MAX_LABEL_BYTES: usize = 1024;
const MAX_ROWS: usize = 4096;
const MAX_DEPTH: usize = 32;
const INVALID: &str = "Invalid or incomplete SOLIDWORKS assembly inventory.";
const LIMIT: &str = "This SOLIDWORKS assembly inventory exceeds the preview limits.";

#[derive(Debug)]
pub(super) struct Tree {
    pub configuration: String,
    pub stale: bool,
    pub rows: Vec<Row>,
    pub parts: Vec<Part>,
    pub graphics: Option<super::graphics::Layout>,
    pub inline: Option<Box<super::graphics::inline::Layout>>,
    pub split: Option<Box<super::graphics::split::Layout>>,
}

#[derive(Default, Debug)]
pub(super) struct Part {
    // Indices into the expanded tree, not the unexpanded reference table.
    pub copies: Vec<usize>,
    pub references: References,
}

fn parts(rows: &[Row]) -> Vec<Part> {
    let mut groups = HashMap::<Id, Part>::new();
    for (i, row) in rows.iter().enumerate().filter(|(_, row)| !row.assembly) {
        // A model identifies a saved definition and configuration. Neither
        // the basename nor a generated instance name is an identity.
        let part = groups.entry(row.model).or_default();
        part.copies.push(i);
        part.references.include(row);
    }
    let mut result: Vec<_> = groups.into_values().collect();
    result.sort_unstable_by_key(|part| (std::cmp::Reverse(part.copies.len()), part.copies[0]));
    result
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Hidden,
    Suppressed,
}

impl Filter {
    pub fn matches(self, row: &Row) -> bool {
        match self {
            Self::All => true,
            Self::Hidden => row.hidden,
            Self::Suppressed => row.suppressed,
        }
    }
}

impl Tree {
    // Find a group by any instance, but always show the complete count.
    // The second index is the copy to focus when opening that search hit.
    pub fn matching_parts(&self, query: &str) -> Vec<(usize, usize)> {
        let query = query.trim().to_lowercase();
        if let Some(group) = crate::component_tree::csv_number(&query) {
            return match group.checked_sub(1) {
                Some(i) if i < self.parts.len() => vec![(i, self.parts[i].copies[0])],
                _ => Vec::new(),
            };
        }
        self.parts
            .iter()
            .enumerate()
            .filter_map(|(i, part)| {
                let first = part.copies[0];
                let row = &self.rows[first];
                if query.is_empty()
                    || row.file.to_lowercase().contains(&query)
                    || row.configuration.to_lowercase().contains(&query)
                {
                    return Some((i, first));
                }
                part.copies
                    .iter()
                    .copied()
                    .find(|&j| self.rows[j].name.to_lowercase().contains(&query))
                    .map(|j| (i, j))
            })
            .collect()
    }

    pub fn instance_path(&self, index: usize) -> String {
        let mut names = Vec::new();
        let mut current = Some(index);
        while let Some(i) = current {
            names.push(self.rows[i].name.as_str());
            current = self.rows[i].parent;
        }
        names.reverse();
        names.join(" / ")
    }

    // Copies are in depth-first order. An ancestor at or before the last
    // hit also contains that hit, so its path is already visible.
    fn indexed_rows(&self, indices: &[usize], filter: Filter) -> crate::component_tree::SearchRows {
        let mut visible = Vec::new();
        let mut direct = Vec::new();
        for &i in indices {
            if !filter.matches(&self.rows[i]) {
                continue;
            }
            let start = visible.len();
            let mut current = Some(i);
            while let Some(j) = current {
                if direct.last().is_some_and(|&last| j <= last) {
                    break;
                }
                visible.push(j);
                current = self.rows[j].parent;
            }
            visible[start..].reverse();
            direct.push(i);
        }
        crate::component_tree::SearchRows {
            visible: visible.into(),
            direct,
        }
    }

    pub fn matching_rows(&self, query: &str, filter: Filter) -> crate::component_tree::SearchRows {
        use crate::component_tree::csv_number;

        let query = query.trim().to_lowercase();
        if let Some(number) = csv_number(&query) {
            let index = number.checked_sub(1).filter(|&i| i < self.rows.len());
            return self.indexed_rows(index.as_slice(), filter);
        }
        if let Some(group) = query.strip_prefix("part").and_then(csv_number) {
            let copies = group
                .checked_sub(1)
                .and_then(|i| self.parts.get(i))
                .map_or(&[][..], |part| &part.copies);
            return self.indexed_rows(copies, filter);
        }
        crate::component_tree::matching_rows(
            &self.rows,
            |row| row.depth,
            |_, row| {
                filter.matches(row)
                    && (query.is_empty()
                        || row.name.to_lowercase().contains(&query)
                        || row.file.to_lowercase().contains(&query))
            },
        )
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct References {
    pub total: usize,
    pub hidden: usize,
    pub suppressed: usize,
    pub both: usize,
}

impl References {
    fn include(&mut self, row: &Row) {
        // Count expanded parts, never the subassembly itself. The two
        // flags can come from different ancestors of the same copy.
        if row.assembly {
            self.total += row.references.total;
            self.hidden += row.references.hidden;
            self.suppressed += row.references.suppressed;
            self.both += row.references.both;
        } else {
            self.total += 1;
            self.hidden += usize::from(row.hidden);
            self.suppressed += usize::from(row.suppressed);
            self.both += usize::from(row.hidden && row.suppressed);
        }
    }

    pub fn neither(self) -> usize {
        self.total - self.hidden - (self.suppressed - self.both)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    model: Id,
    pub parent: Option<usize>,
    pub references: References,
    pub depth: usize,
    pub name: String,
    pub file: String,
    pub configuration: String,
    pub assembly: bool,
    pub hidden: bool,
    pub suppressed: bool,
    pub inherited_hidden: bool,
    pub inherited_suppression: bool,
    pub excluded: bool,
    pub virtual_part: bool,
    pub flexible: bool,
}

// Follow the expanded occurrence path, not the shared model definition.
// Each flag can come from a different row. Prefer the nearest direct flag.
pub(super) fn flag_sources(rows: &[Row], index: usize) -> (Option<usize>, Option<usize>) {
    let mut path = std::iter::successors(Some(index), |&i| rows[i].parent);
    let hidden = path
        .clone()
        .find(|&i| rows[i].hidden && !rows[i].inherited_hidden);
    let suppressed = path.find(|&i| rows[i].suppressed && !rows[i].inherited_suppression);
    (hidden, suppressed)
}

type Id = u64;

#[derive(Clone, Copy)]
struct File<'a> {
    basename: &'a str,
    assembly: bool,
}

struct Model<'a> {
    file: Id,
    configuration: &'a str,
    children: Vec<Occurrence<'a>>,
}

struct Occurrence<'a> {
    model: Id,
    name: &'a str,
    number: &'a str,
    hidden: bool,
    suppressed: bool,
    excluded: bool,
    virtual_part: bool,
    flexible: bool,
}

pub(super) fn document(bytes: &[u8]) -> LoadResult<Document<'_>> {
    if bytes.len() > MAX_XML_BYTES {
        return Err(LIMIT.into());
    }
    let source = std::str::from_utf8(bytes).map_err(|_| INVALID)?;
    Document::parse_with_options(
        source,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_NODES,
            ..Default::default()
        },
    )
    .map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => LIMIT.into(),
        _ => INVALID.into(),
    })
}

pub(super) fn objects<'a, 'input>(
    root: Node<'a, 'input>,
) -> LoadResult<HashMap<Id, Node<'a, 'input>>> {
    if !root.has_tag_name((NS, "swSolidWorks")) {
        return Err(INVALID.into());
    }
    // The global object count includes display state IDs, not just models.
    let mut objects = HashMap::new();
    for node in root.descendants().filter(Node::is_element) {
        if node.tag_name().namespace() != Some(NS) {
            return Err(INVALID.into());
        }
        if let Some(id) = node.attribute("id")
            && objects.insert(decimal(id)?, node).is_some()
        {
            return Err(INVALID.into());
        }
        if node
            .ancestors()
            .nth(MAX_DEPTH + 1)
            .is_some_and(|n| n.is_element())
        {
            return Err(LIMIT.into());
        }
    }

    check_count(root, objects.len())?;
    Ok(objects)
}

pub(super) fn parse(bytes: &[u8]) -> LoadResult<Tree> {
    let doc = document(bytes)?;
    let root = doc.root_element();
    let objects = objects(root)?;
    let mut sections = HashMap::new();
    for node in elements(
        root,
        &[
            "swHeader",
            "swModelList",
            "swConfigurationList",
            "swExtFeatureList",
        ],
    )? {
        check_count(node, node.children().filter(Node::is_element).count())?;
        if sections.insert(node.tag_name().name(), node).is_some() {
            return Err(INVALID.into());
        }
    }
    let section = |name| sections.get(name).copied().ok_or(INVALID);
    let mut files = HashMap::new();
    let mut root_file = None;
    for node in elements(section("swHeader")?, &["swFile"])? {
        leaf(node)?;
        let id = id_attr(node, "id")?;
        let assembly = match node.attribute("swDocType") {
            Some("ASSEMBLY") => true,
            Some("PART") => false,
            _ => return Err(INVALID.into()),
        };
        if root_file.is_none() {
            if !assembly {
                return Err(INVALID.into());
            }
            root_file = Some(id);
        }
        let path = attr(node, "swPath")?;
        let basename = path.rsplit(['/', '\\']).next().ok_or(INVALID)?;
        // A Windows drive-relative path can omit the directory separator.
        let basename = match basename.as_bytes() {
            [drive, b':', ..] if drive.is_ascii_alphabetic() => &basename[2..],
            _ => basename,
        };
        files.insert(
            id,
            File {
                basename: label(basename)?,
                assembly,
            },
        );
    }
    let root_file = root_file.ok_or(INVALID)?;

    let mut models = HashMap::new();
    let mut has_colors = false;
    for node in elements(section("swModelList")?, &["swModel"])? {
        let id = id_attr(node, "id")?;
        let file = id_attr(node, "swFileRef")?;
        let assembly = files.get(&file).ok_or(INVALID)?.assembly;
        let configuration = label(attr(node, "swConfigurationName")?)?;
        let mut occurrences = Vec::new();
        for occurrence in elements(node, &["swReference", "swPropertyList"])? {
            if !assembly {
                return Err(INVALID.into());
            }
            // Saved colors have object IDs, but are not occurrences.
            if occurrence.has_tag_name("swPropertyList") {
                if !matches!(root.attribute("swVersion"), Some("5000" | "10000"))
                    || occurrence.next_sibling_element().is_some()
                    || occurrences.is_empty()
                    || occurrence.attributes().len() != 1
                    || occurrence.first_element_child().is_none()
                {
                    return Err(INVALID.into());
                }
                has_colors = true;
                id_attr(occurrence, "id")?;
                for property in elements(occurrence, &["swProperty"])? {
                    leaf(property)?;
                    id_attr(property, "id")?;
                    if property.attributes().len() != 3
                        || attr(property, "swReference")?.is_empty()
                        || attr(property, "swColor")?.is_empty()
                    {
                        return Err(INVALID.into());
                    }
                    if root.attribute("swVersion") == Some("10000") {
                        if file != root_file || property.next_sibling_element().is_some() {
                            return Err(INVALID.into());
                        }
                        check_color(node, property, &occurrences)?;
                    }
                }
                continue;
            }
            leaf(occurrence)?;
            id_attr(occurrence, "id")?;
            let model = id_attr(occurrence, "swModelRef")?;
            // A reference can repeat the target's configuration. Do not
            // silently choose one if the saved records disagree.
            let target = objects.get(&model).ok_or(INVALID)?;
            for key in ["swConfigurationName", "swConfigurationId"] {
                if let Some(value) = occurrence.attribute(key)
                    && target.attribute(key) != Some(value)
                {
                    return Err(INVALID.into());
                }
            }
            let number = attr(occurrence, "swReferenceNumber")?;
            decimal(number)?;
            occurrences.push(Occurrence {
                model,
                name: label(attr(occurrence, "swName")?)?,
                number,
                hidden: flag(occurrence, "swHidden")?,
                suppressed: flag(occurrence, "swSuppressed")?,
                excluded: flag(occurrence, "swExcludeFromBOM")?,
                virtual_part: flag(occurrence, "swIsVirtualComponent")?,
                flexible: flag(occurrence, "swFlexible")?,
            });
        }
        models.insert(
            id,
            Model {
                file,
                configuration,
                children: occurrences,
            },
        );
    }

    let mut active = None;
    let mut configurations = HashSet::new();
    for node in elements(section("swConfigurationList")?, &["swConfiguration"])? {
        // Display-state tables and external features are not occurrence data.
        if elements(node, &["swDisplayStateList"])?.count() > 1 {
            return Err(INVALID.into());
        }
        id_attr(node, "id")?;
        let name = label(attr(node, "swName")?)?;
        let id = id_attr(node, "swModelRef")?;
        let model = models.get(&id).ok_or(INVALID)?;
        if !configurations.insert(name)
            || model.file != root_file
            || model.configuration != name
            || node
                .attribute("swID")
                .is_some_and(|value| objects[&id].attribute("swConfigurationId") != Some(value))
        {
            return Err(INVALID.into());
        }
        let stale = flag(node, "swConfigurationNeedsUpdate")?;
        if flag(node, "swMostRecentConfiguration")?
            && active.replace((id, name, stale, node)).is_some()
        {
            return Err(INVALID.into());
        }
    }
    let (active, configuration, stale, config_node) = active.ok_or(INVALID)?;

    // Validate even inactive models. Memoizing heights keeps shared models
    // cheap to check while detecting cycles and bounding recursion.
    let mut heights = HashMap::new();
    for &id in models.keys() {
        height(id, MAX_DEPTH + 1, &models, &mut heights)?;
    }
    let mut rows = Vec::new();
    expand(active, None, &models, &files, &mut rows)?;
    let graphics =
        if !stale && configurations.len() == 1 && root.attribute("swVersion") == Some("9000") {
            super::graphics::layout(objects[&active], config_node, &objects, &rows)
        } else {
            None
        };
    Ok(Tree {
        inline: if !stale
            && !has_colors
            && configurations.len() == 1
            && (matches!(
                root.attribute("swVersion"),
                Some("10000" | "11000" | "14000")
            ) || (root.attribute("swVersion") == Some("9000")
                && rows.len() == 2
                && files.len() == 3))
            && files.len() == models.len()
            && sections
                .get("swExtFeatureList")
                .is_none_or(|n| n.first_element_child().is_none())
        {
            super::graphics::inline::layout(
                objects[&active],
                config_node,
                &objects,
                &rows,
                files.len(),
            )
            .map(Box::new)
        } else {
            None
        },
        split: if !stale
            && configurations.len() == 1
            && root.attribute("swVersion") == Some("17000")
            && files.len() == rows.len() + 1
            && models.len() == files.len()
            && sections
                .get("swExtFeatureList")
                .is_none_or(|node| node.first_element_child().is_none())
        {
            super::graphics::split::layout(objects[&active], config_node, &objects, &rows)
                .map(Box::new)
        } else {
            None
        },
        configuration: configuration.into(),
        stale,
        parts: parts(&rows),
        rows,
        graphics,
    })
}

fn height(
    id: Id,
    remaining: usize,
    models: &HashMap<Id, Model<'_>>,
    heights: &mut HashMap<Id, Option<usize>>,
) -> LoadResult<usize> {
    let depth = match heights.get(&id) {
        Some(depth) => depth.ok_or(INVALID)?, // None means on the current DFS path.
        None => {
            let model = models.get(&id).ok_or(INVALID)?;
            heights.insert(id, None);
            let mut depth = 0;
            for child in &model.children {
                let remaining = remaining.checked_sub(1).ok_or(LIMIT)?;
                depth = depth.max(1 + height(child.model, remaining, models, heights)?);
            }
            heights.insert(id, Some(depth));
            depth
        }
    };
    if depth > remaining {
        Err(LIMIT.into())
    } else {
        Ok(depth)
    }
}

fn expand(
    id: Id,
    parent: Option<usize>,
    models: &HashMap<Id, Model<'_>>,
    files: &HashMap<Id, File<'_>>,
    rows: &mut Vec<Row>,
) -> LoadResult<()> {
    let (depth, parent_hidden, parent_suppressed) = parent.map_or((0, false, false), |i| {
        let row = &rows[i];
        (row.depth + 1, row.hidden, row.suppressed)
    });
    // All model/file references and the maximum graph depth are already checked.
    for child in &models[&id].children {
        if rows.len() == MAX_ROWS {
            return Err(LIMIT.into());
        }
        let model = &models[&child.model];
        let file = files[&model.file];
        let hidden = parent_hidden || child.hidden;
        let suppressed = parent_suppressed || child.suppressed;
        let index = rows.len();
        rows.push(Row {
            model: child.model,
            parent,
            references: References::default(),
            depth,
            name: format!("{}-{}", child.name, child.number),
            file: file.basename.into(),
            configuration: model.configuration.into(),
            assembly: file.assembly,
            hidden,
            suppressed,
            inherited_hidden: parent_hidden && !child.hidden,
            inherited_suppression: parent_suppressed && !child.suppressed,
            excluded: child.excluded,
            virtual_part: child.virtual_part,
            flexible: child.flexible,
        });
        expand(child.model, Some(index), models, files, rows)?;
        if let Some(i) = parent {
            let (ancestors, branch) = rows.split_at_mut(index);
            ancestors[i].references.include(&branch[0]);
        }
    }
    Ok(())
}

// The observed version-10000 record names one direct occurrence of the
// root assembly. Check its target and numeric fields without applying it.
fn check_color(
    model: Node<'_, '_>,
    property: Node<'_, '_>,
    occurrences: &[Occurrence<'_>],
) -> LoadResult<()> {
    let target = attr(property, "swReference")?;
    let parent = label(attr(model, "swName")?)?;
    let mut matches = occurrences
        .iter()
        .filter(|row| target == format!("{}-{}@{parent}", row.name, row.number));
    if matches.next().is_none() || matches.next().is_some() {
        return Err(INVALID.into());
    }
    let mut fields = attr(property, "swColor")?.split_ascii_whitespace();
    for _ in 0..3 {
        if decimal(fields.next().ok_or(INVALID)?)? > 0xffffff {
            return Err(INVALID.into());
        }
    }
    for _ in 0..6 {
        let value = fields
            .next()
            .ok_or(INVALID)?
            .parse::<f64>()
            .map_err(|_| INVALID)?;
        if !(0.0..=1.0).contains(&value) {
            return Err(INVALID.into());
        }
    }
    if fields.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(())
}

fn elements<'a, 'input>(
    node: Node<'a, 'input>,
    allowed: &[&str],
) -> LoadResult<impl Iterator<Item = Node<'a, 'input>>> {
    if node.children().any(|child| {
        (child.is_element() && !allowed.contains(&child.tag_name().name()))
            || (child.is_text() && child.text().is_some_and(|text| !text.trim().is_empty()))
    }) {
        return Err(INVALID.into());
    }
    Ok(node.children().filter(Node::is_element))
}

fn leaf(node: Node<'_, '_>) -> LoadResult<()> {
    elements(node, &[]).map(|_| ())
}

fn attr<'a>(node: Node<'a, '_>, name: &str) -> LoadResult<&'a str> {
    node.attribute(name).ok_or_else(|| INVALID.into())
}

pub(super) fn label(text: &str) -> LoadResult<&str> {
    if text.len() > MAX_LABEL_BYTES {
        return Err(LIMIT.into());
    }
    if text.trim().is_empty()
        || matches!(text, "." | "..")
        || text.contains(['/', '\\'])
        || text.chars().any(char::is_control)
    {
        return Err(INVALID.into());
    }
    Ok(text)
}

fn decimal(text: &str) -> LoadResult<Id> {
    // Also restrict the spelling, so a displayed reference number is bounded.
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INVALID.into());
    }
    text.parse().map_err(|_| INVALID.into())
}

fn id_attr(node: Node<'_, '_>, name: &str) -> LoadResult<Id> {
    decimal(attr(node, name)?)
}

fn check_count(node: Node<'_, '_>, count: usize) -> LoadResult<()> {
    if let Some(value) = node.attribute("swObjCount")
        && decimal(value)? != count as u64
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn flag(node: Node<'_, '_>, name: &str) -> LoadResult<bool> {
    match node.attribute(name) {
        Some("YES") => Ok(true),
        Some("NO") => Ok(false),
        _ => Err(INVALID.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &str = r#"<swFile id="1" swDocType="ASSEMBLY" swPath="C:\Example\Top.sldasm"/>
        <swFile id="2" swDocType="ASSEMBLY" swPath="/example/Sub.sldasm"/>
        <swFile id="3" swDocType="PART" swPath="C:\Example/mixed\Pin^Top.sldprt"/>"#;
    const CONFIGS: &str = r#"<swConfiguration id="6" swName="Active" swModelRef="10"
        swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="YES"/>
        <swConfiguration id="7" swName="Inactive" swModelRef="13" swMostRecentConfiguration="NO" swConfigurationNeedsUpdate="NO"/>"#;
    const MODELS: &str = r#"<swModel id="13" swFileRef="1" swConfigurationName="Inactive"/>
        <swModel id="10" swFileRef="1" swConfigurationName="Active">
            <swReference id="20" swModelRef="11" swName="Sub" swReferenceNumber="1" swTransform="ignored"
              swHidden="YES" swSuppressed="YES" swFlexible="YES" swExcludeFromBOM="YES" swIsVirtualComponent="NO"/>
            <swReference id="21" swModelRef="11" swName="Sub" swReferenceNumber="2"
              swHidden="NO" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="NO" swIsVirtualComponent="NO"/>
            <swReference id="22" swModelRef="12" swName="Pin" swReferenceNumber="5"
              swHidden="YES" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="NO" swIsVirtualComponent="NO"/>
        </swModel>
        <swModel id="11" swFileRef="2" swConfigurationName="Sub config">
            <swReference id="23" swModelRef="12" swName="Pin" swReferenceNumber="3" swIsVirtualComponent="YES"
              swHidden="NO" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="NO"/>
        </swModel>
        <swModel id="12" swFileRef="3" swConfigurationName="Long"/>"#;

    fn document(models: &str, configs: &str) -> String {
        format!(
            r#"<swSolidWorks xmlns="{NS}"><swHeader>{FILES}</swHeader>
            <swModelList>{models}</swModelList><swConfigurationList>{configs}</swConfigurationList>
            <swExtFeatureList/></swSolidWorks>"#
        )
    }

    #[test]
    fn trailing_color_properties_are_not_assembly_occurrences() {
        let props = r#"<swPropertyList id="30"><swProperty id="31" swReference="Sub-2@Top"
            swColor="16777215 0 12632256 1 1 0.7 0.1 0.75 0"/></swPropertyList>"#;
        let text = document(
            &MODELS.replacen("</swModel>", &format!("{props}</swModel>"), 1),
            CONFIGS,
        )
        .replace("<swSolidWorks ", r#"<swSolidWorks swVersion="5000" "#);
        let tree = parse(text.as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 5);
        assert!(tree.graphics.is_none() && tree.split.is_none() && tree.inline.is_none());
        for bad in [
            text.replace("5000", "9000"),
            text.replace("swColor", "swHidden"),
            text.replace("swProperty ", "swReference "),
            text.replace("31\"", "21\""),
            text.replace(
                "/></swPropertyList>",
                "><child/></swProperty></swPropertyList>",
            ),
        ] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn indexed_color_needs_one_direct_reference_and_valid_fields() {
        let props = r#"<swPropertyList id="30"><swProperty id="31" swReference="Pin-5@Top"
            swColor="15651274 0 12632256 1 1 0.5 0.4 0.75 0"/></swPropertyList>"#;
        let models = MODELS
            .replace(r#"id="10" swFileRef"#, r#"id="10" swName="Top" swFileRef"#)
            .replacen("</swModel>", &format!("{props}</swModel>"), 1);
        let text = document(&models, CONFIGS)
            .replace("<swSolidWorks ", r#"<swSolidWorks swVersion="10000" "#);
        let tree = parse(text.as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), 5);
        assert_eq!(tree.rows[4].name, "Pin-5");
        assert!(tree.inline.is_none());
        for bad in [
            text.replace("Pin-5@Top", "Pin-3@Top"),
            text.replace("Pin-5@Top", "Pin-5@Sub"),
            text.replace("15651274", "16777216"),
            text.replace("0.75", "NaN"),
            text.replace("0.75", "-0.5"),
            text.replace("0.75", "0 1"),
            text.replace("0.75", ""),
            text.replace("swColor", "swHidden"),
            text.replace("10000", "11000"),
        ] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn state_counts_skip_group_rows_and_ignore_saved_reference_flags() {
        let xml = graph(3, 2, 0)
            .replace(r#"id="103" swFileRef="2""#, r#"id="103" swFileRef="3""#)
            .replacen(r#"swHidden="NO""#, r#"swHidden="YES""#, 1);
        let tree = parse(xml.as_bytes()).unwrap();
        let mask = [true, false, true, true, false, false, false, true];
        let label = |i| crate::sldasm::state_label("View", &mask, &tree.rows, Some(i));
        assert_eq!(label(0), "View\n4/8 visible · Row #1: 3/4 visible");
        assert_eq!(label(2), "View\n4/8 visible · Row #3 shown");
        assert_eq!(label(7), "View\n4/8 visible · Row #8: 1/4 visible");
        assert_eq!(label(8), "View\n4/8 visible · Row #9: 0/2 visible");
        assert_eq!(label(9), "View\n4/8 visible · Row #10 hidden");
        assert_eq!(label(13), "View\n4/8 visible · Row #14 shown");
    }

    #[test]
    fn lists_saved_occurrences_depth_first_with_effective_flags() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        assert_eq!(tree.configuration, "Active");
        assert!(tree.stale);
        assert_eq!(
            tree.rows
                .iter()
                .map(|r| (r.depth, r.name.as_str()))
                .collect::<Vec<_>>(),
            [
                (0, "Sub-1"),
                (1, "Pin-3"),
                (0, "Sub-2"),
                (1, "Pin-3"),
                (0, "Pin-5")
            ],
        );
        let [first, inherited, second, visible, direct] = tree.rows.as_slice() else {
            unreachable!()
        };
        assert_eq!(
            (&*first.file, &*first.configuration),
            ("Sub.sldasm", "Sub config")
        );
        assert!(
            first.assembly && first.flexible && first.excluded && first.hidden && first.suppressed
        );
        assert!(!first.virtual_part);
        assert!(
            second.assembly
                && !second.hidden
                && !second.suppressed
                && !second.flexible
                && !second.excluded
        );
        for row in [inherited, visible, direct] {
            assert_eq!(
                (&*row.file, &*row.configuration),
                ("Pin^Top.sldprt", "Long")
            );
            assert!(!row.assembly && !row.excluded && !row.flexible);
        }
        assert!(inherited.hidden && inherited.suppressed && inherited.virtual_part);
        assert!(inherited.inherited_hidden && inherited.inherited_suppression);
        assert!(!first.inherited_hidden && !first.inherited_suppression);
        assert!(!visible.hidden && !visible.suppressed && visible.virtual_part);
        assert!(direct.hidden && !direct.suppressed && !direct.virtual_part);
    }

    #[test]
    fn occurrence_export_links_each_copy_to_its_parent_and_saved_parts_group() {
        let mut tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        tree.rows[1].name = "  =1,2".into();
        tree.rows[1].file = "@Pin.sldprt".into();
        tree.rows[1].configuration = "+Long".into();
        tree.configuration = "-Main".into();
        let snapshot = crate::sldasm::Occurrences::snapshot(&tree);
        drop(tree);
        let bytes = snapshot.csv().unwrap();
        let mut reader = csv::Reader::from_reader(bytes.as_slice());
        let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(
            rows[0].iter().collect::<Vec<_>>(),
            [
                "1",
                "",
                "Assembly",
                "Sub-1",
                "Sub.sldasm",
                "Sub config",
                "",
                "true",
                "true",
                "true",
                "false",
                "true",
                "'-Main",
                "true",
                "1",
                "1",
            ]
        );
        assert_eq!(
            rows[1].iter().collect::<Vec<_>>(),
            [
                "2",
                "1",
                "Part",
                "'  =1,2",
                "'@Pin.sldprt",
                "'+Long",
                "1",
                "true",
                "true",
                "false",
                "true",
                "false",
                "'-Main",
                "true",
                "1",
                "1",
            ]
        );
        assert_eq!(
            rows[3].iter().collect::<Vec<_>>(),
            [
                "4",
                "3",
                "Part",
                "Pin-3",
                "Pin^Top.sldprt",
                "Long",
                "1",
                "false",
                "false",
                "false",
                "true",
                "false",
                "'-Main",
                "true",
                "",
                "",
            ]
        );
        assert_eq!(&rows[4][1], "");
        assert_eq!(&rows[4][6], "1");
        assert_eq!((&rows[4][14], &rows[4][15]), ("5", ""));
    }

    #[test]
    fn saved_parts_csv_counts_expanded_references_not_parent_exclusions() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let bytes = crate::sldasm::Inventory::snapshot(&tree).csv().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert_eq!(
            text.lines().nth(1),
            Some("1,Pin^Top.sldprt,Long,3,2,1,0,2,Active,true,1,1")
        );
        assert!(!text.contains("Example"));
    }

    #[test]
    fn saved_parts_distinguish_overlapping_flags_from_separate_copies() {
        // Move suppression to the second subassembly. The first ten
        // columns stay the same but now every pin has exactly one flag.
        let separate = MODELS
            .replace(r#"swSuppressed="YES""#, r#"swSuppressed="NO""#)
            .replacen(
                r#"swHidden="NO" swSuppressed="NO""#,
                r#"swHidden="NO" swSuppressed="YES""#,
                1,
            );
        for (models, expected) in [(MODELS, "1,1"), (separate.as_str(), "0,0")] {
            let tree = parse(document(models, CONFIGS).as_bytes()).unwrap();
            let bytes = crate::sldasm::Inventory::snapshot(&tree).csv().unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(
                text.lines()
                    .next()
                    .unwrap()
                    .ends_with(",Hidden and suppressed,Neither hidden nor suppressed")
            );
            assert_eq!(
                text.lines().nth(1).unwrap(),
                format!("1,Pin^Top.sldprt,Long,3,2,1,0,2,Active,true,{expected}")
            );
        }
    }

    #[test]
    fn parts_count_repeated_subassemblies_without_counting_the_group() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        assert_eq!(tree.parts.len(), 1);
        assert_eq!(tree.parts[0].copies, [1, 3, 4]);
        assert_eq!(tree.parts[0].references.suppressed, 1);
        assert_eq!(tree.instance_path(1), "Sub-1 / Pin-3");
        assert_eq!(tree.instance_path(3), "Sub-2 / Pin-3");
        assert_eq!(tree.instance_path(4), "Pin-5");
        assert_eq!(tree.matching_parts("  PIN-5 "), [(0, 4)]);
        assert_eq!(tree.matching_parts("long"), [(0, 1)]);
        assert_eq!(tree.matching_parts("pin^top.sldprt"), [(0, 1)]);
        assert!(tree.matching_parts("example").is_empty());
        assert!(tree.matching_parts("sub").is_empty());
    }

    #[test]
    fn part_identity_is_the_model_not_the_file_or_configuration_label() {
        for config in ["Long", "Short"] {
            let models =
                MODELS.replace(
                    r#"swModelRef="12" swName="Pin" swReferenceNumber="5""#,
                    r#"swModelRef="14" swName="Pin" swReferenceNumber="5""#,
                ) + &format!(r#"<swModel id="14" swFileRef="3" swConfigurationName="{config}"/>"#);
            let tree = parse(document(&models, CONFIGS).as_bytes()).unwrap();
            assert_eq!(tree.parts.len(), 2);
            assert_eq!(tree.parts[0].copies, [1, 3]);
            assert_eq!(tree.parts[1].copies, [4]);
            let bytes = crate::sldasm::Inventory::snapshot(&tree).csv().unwrap();
            let csv = String::from_utf8(bytes).unwrap();
            assert_eq!(csv.lines().count(), 3);
            assert!(
                csv.lines()
                    .nth(2)
                    .unwrap()
                    .starts_with(&format!("2,Pin^Top.sldprt,{config},1,"))
            );
            assert_eq!(tree.matching_parts("pin"), [(0, 1), (1, 4)]);
            assert_eq!(tree.matching_parts("pin-5"), [(1, 4)]);
        }
    }

    #[test]
    fn part_order_prefers_quantity_then_first_occurrence() {
        let models = MODELS.replace(
            r#"<swReference id="20""#,
            r#"<swReference id="25" swModelRef="14" swName="Bolt" swReferenceNumber="1"
              swHidden="NO" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="YES" swIsVirtualComponent="NO"/>
              <swReference id="26" swModelRef="15" swName="Bolt" swReferenceNumber="2"
              swHidden="NO" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="NO" swIsVirtualComponent="NO"/>
              <swReference id="20""#,
        ) + r#"<swModel id="14" swFileRef="3" swConfigurationName="Z"/>
              <swModel id="15" swFileRef="3" swConfigurationName="A"/>"#;
        let tree = parse(document(&models, CONFIGS).as_bytes()).unwrap();
        assert_eq!(tree.matching_parts(""), [(0, 3), (1, 0), (2, 1)]);
        assert_eq!(tree.parts[0].copies, [3, 5, 6]);
        assert!(tree.rows[0].excluded);
        assert_eq!(tree.matching_parts("Bolt"), [(1, 0), (2, 1)]);
        assert_eq!(tree.matching_parts(" #01 "), [(0, 3)]);
        assert_eq!(tree.matching_parts("#3"), [(2, 1)]);
        assert!(tree.matching_parts("#4").is_empty());
        assert_eq!(tree.matching_rows("#3", Filter::All).direct, [2]);
        assert_eq!(tree.matching_rows("part#2", Filter::All).direct, [0]);
        assert_eq!(tree.matching_rows("part#3", Filter::All).direct, [1]);
    }

    #[test]
    fn saved_group_search_follows_copies_across_folded_branches() {
        let mut tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        tree.rows[0].name = "Part#1 bracket".into();
        let mut browse = crate::sldasm::Browse::default();
        browse.collapsed.extend([0, 2]);
        let folded = browse.indices(&tree);
        browse.filter = Filter::Suppressed;
        browse.show_group(0);
        browse.reveal(&tree, 3);
        assert_eq!(browse.query, "part#1");
        assert_eq!(browse.search(&tree).direct, [1, 3, 4]);
        assert_eq!(&*browse.indices(&tree), [0, 1, 2, 3, 4]);
        browse.filter = Filter::Hidden;
        assert_eq!(browse.search(&tree).direct, [1, 4]);
        browse.filter = Filter::Suppressed;
        assert_eq!(browse.search(&tree).direct, [1]);
        browse.filter = Filter::All;
        browse.query.clear();
        assert!(std::sync::Arc::ptr_eq(&folded, &browse.indices(&tree)));
        assert_eq!(
            tree.matching_rows(" PART#01 ", Filter::All).direct,
            [1, 3, 4]
        );
        assert_eq!(tree.matching_rows("part#1 br", Filter::All).direct, [0]);
        for query in ["part#0", "part#2", "part#18446744073709551616"] {
            assert!(tree.matching_rows(query, Filter::All).visible.is_empty());
        }
    }

    #[test]
    fn saved_csv_numbers_select_exact_copies_without_renumbering_filtered_rows() {
        let mut tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        tree.rows[0].name = "#4 bracket".into();
        let hits = tree.matching_rows(" #004 ", Filter::All);
        assert_eq!(&*hits.visible, [2, 3]);
        assert_eq!(hits.direct, [3]);
        assert_eq!(tree.matching_rows("#4", Filter::All).direct, [3]);
        assert_eq!(tree.matching_rows("#4 br", Filter::All).direct, [0]);
        assert_eq!(tree.matching_rows("#2", Filter::Suppressed).direct, [1]);
        assert!(
            tree.matching_rows("#4", Filter::Suppressed)
                .visible
                .is_empty()
        );
        assert_eq!(tree.matching_rows("#5", Filter::Hidden).direct, [4]);
        for query in ["#0", "#6", "#18446744073709551616"] {
            assert!(tree.matching_rows(query, Filter::All).visible.is_empty());
            assert!(tree.matching_parts(query).is_empty());
        }
    }

    #[test]
    fn switching_to_parts_preserves_only_compatible_search_and_part_selection() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse {
            part_query: "Pin-5".into(),
            ..Default::default()
        };
        assert_eq!(browse.select_parts(&tree, Some(0)), None);
        assert_eq!(browse.select_parts(&tree, Some(3)), Some(3));
        assert_eq!(browse.part_query, "Pin-5");
        browse.part_query = "Other".into();
        assert_eq!(browse.select_parts(&tree, Some(1)), Some(1));
        assert!(browse.part_query.is_empty());
    }

    #[test]
    fn returning_from_parts_reveals_only_the_chosen_copy() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse::default();
        browse.collapsed.extend([0, 2]);
        browse.filter = Filter::Suppressed;
        browse.parts = true;
        browse.part_query = "Pin".into();
        browse.reveal(&tree, tree.parts[0].copies[1]);
        assert!(!browse.parts);
        assert_eq!(browse.part_query, "Pin");
        assert_eq!(browse.indices(&tree).as_ref(), [0, 2, 3, 4]);
    }

    #[test]
    fn filtering_keeps_parent_paths_for_repeated_children() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let pins = tree.matching_rows("pin-3", Filter::All);
        assert_eq!(&*pins.visible, [0, 1, 2, 3]);
        assert_eq!(pins.direct, [1, 3]);
        assert_eq!(tree.matching_rows("SUB-2", Filter::All).direct, [2]);
        assert_eq!(
            &*tree.matching_rows(" .SLDPRT ", Filter::All).visible,
            [0, 1, 2, 3, 4]
        );
        assert!(
            tree.matching_rows("example", Filter::All)
                .visible
                .is_empty()
        );
    }

    #[test]
    fn filtering_distinguishes_hidden_from_suppressed_and_keeps_context() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        assert_eq!(&*tree.matching_rows("", Filter::Hidden).visible, [0, 1, 4]);
        assert_eq!(
            &*tree.matching_rows("pin", Filter::Suppressed).visible,
            [0, 1]
        );
        assert!(
            tree.matching_rows("Pin-5", Filter::Suppressed)
                .visible
                .is_empty()
        );
        let models = MODELS.replace(
            r#"swIsVirtualComponent="YES"
              swHidden="NO""#,
            r#"swIsVirtualComponent="YES" swHidden="YES""#,
        );
        let tree = parse(document(&models, CONFIGS).as_bytes()).unwrap();
        assert_eq!(
            &*tree.matching_rows("pin-3", Filter::Hidden).visible,
            [0, 1, 2, 3]
        );
        assert!(!tree.rows[2].hidden);
        assert!(!tree.rows[1].inherited_hidden && tree.rows[1].inherited_suppression);
    }

    #[test]
    fn filtering_temporarily_opens_paths_and_revealing_only_unfolds_ancestors() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse::default();
        browse.collapsed.extend([0, 2]);
        let folded = browse.indices(&tree);
        assert_eq!(folded.as_ref(), [0, 2, 4]);
        browse.filter = Filter::Suppressed;
        browse.query = "Pin".into();
        let hits = browse.indices(&tree);
        assert_eq!(hits.as_ref(), [0, 1]);
        browse.reveal(&tree, 1);
        assert!(std::sync::Arc::ptr_eq(&hits, &browse.indices(&tree)));
        assert!(browse.filtering());
        assert_eq!(browse.collapsed.len(), 2);
        browse.reveal(&tree, 3);
        assert!(!browse.filtering());
        assert_eq!(browse.indices(&tree).as_ref(), [0, 2, 3, 4]);
        assert_eq!(folded.as_ref(), [0, 2, 4]);
        assert!(tree.rows[1].suppressed && !tree.rows[3].suppressed);
    }

    #[test]
    fn navigation_skips_context_but_counts_matching_parents_and_inherited_flags() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse::default();
        browse.collapsed.extend([0, 2]);
        let folded = browse.indices(&tree);
        browse.query = "Pin-3".into();
        let hits = browse.search(&tree);
        assert_eq!(hits.step(None, false), Some(3));
        assert_eq!(hits.step(Some(2), true), Some(3));
        assert_eq!(hits.step(Some(2), false), Some(1));
        assert_eq!(hits.step(Some(3), true), Some(1));
        browse.filter = Filter::Suppressed;
        let hits = browse.search(&tree);
        assert_eq!(hits.direct, [1]);
        assert_eq!(hits.step(Some(1), true), Some(1));
        browse.query.clear();
        let hits = browse.search(&tree);
        assert_eq!(hits.direct, [0, 1]);
        assert_eq!(hits.step(Some(1), true), Some(0));
        browse.filter = Filter::All;
        assert!(std::sync::Arc::ptr_eq(&folded, &browse.indices(&tree)));
    }

    #[test]
    fn saved_search_keys_include_filter_and_preserve_matching_copy() {
        let tree = parse(document(MODELS, CONFIGS).as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse::default();
        let all = browse.indices(&tree);
        for query in ["Pin", "no matches", "Pin-5", ""] {
            browse.query = query.into();
            browse.part_query = query.into();
            for filter in [Filter::All, Filter::Hidden, Filter::Suppressed] {
                browse.filter = filter;
                let expected = tree.matching_rows(query, filter);
                let rows = browse.indices(&tree);
                assert_eq!(rows.as_ref(), expected.visible.as_ref());
                assert!(std::sync::Arc::ptr_eq(&rows, &browse.indices(&tree)));
                assert_eq!(browse.matching_parts(&tree), tree.matching_parts(query));
            }
        }
        browse.filter = Filter::All;
        assert!(std::sync::Arc::ptr_eq(&all, &browse.indices(&tree)));
    }

    #[test]
    fn selects_only_the_active_configuration() {
        let configs = CONFIGS
            .replace(
                "swMostRecentConfiguration=\"YES\"",
                "swMostRecentConfiguration=\"OLD\"",
            )
            .replace(
                "swMostRecentConfiguration=\"NO\"",
                "swMostRecentConfiguration=\"YES\"",
            )
            .replace("=\"OLD\"", "=\"NO\"");
        let tree = parse(document(MODELS, &configs).as_bytes()).unwrap();
        assert_eq!(tree.configuration, "Inactive");
        assert!(!tree.stale);
        assert!(tree.rows.is_empty());
    }

    #[test]
    fn refuses_conflicting_saved_configuration_references() {
        let xml = document(MODELS, CONFIGS)
            .replace(
                r#"swConfigurationName="Sub config""#,
                r#"swConfigurationName="Sub config" swConfigurationId="42""#,
            )
            .replace(
                r#"id="20""#,
                r#"id="20" swConfigurationName="Sub config" swConfigurationId="42""#,
            );
        assert!(parse(xml.as_bytes()).is_ok());
        for (change, id) in [("Other", "42"), ("Sub config", "43")] {
            let bad = xml.replace(
                r#"id="20" swConfigurationName="Sub config" swConfigurationId="42""#,
                &format!(r#"id="20" swConfigurationName="{change}" swConfigurationId="{id}""#),
            );
            assert_eq!(parse(bad.as_bytes()).unwrap_err(), INVALID);
        }
    }

    #[test]
    fn rejects_invalid_data_without_echoing_it() {
        let good = document(MODELS, CONFIGS);
        for (old, new) in [
            (NS, "urn:wrong"),
            ("<swFile id=\"2\"", "<swFile xmlns=\"\" id=\"2\""),
            ("<swModelList>", "<swHeader/><swModelList>"),
            ("<swModelList>", "<swModelList swObjCount=\"3\">"),
            ("<swHeader>", "<swHeader swObjCount=\"4\">"),
            ("<swSolidWorks ", "<swSolidWorks swObjCount=\"2\" "),
            (
                "<swExtFeatureList/>",
                "<swExtFeatureList><x id=\"1\"/></swExtFeatureList>",
            ),
            ("<swModelList>", "<swModelList>unexpected text"),
            ("<swModelList>", "<swModelList><swFile/>"),
            ("id=\"20\"", "id=\"011\""),
            ("id=\"20\"", "id=\"-20\""),
            ("swModelRef=\"11\"", "swModelRef=\"404\""),
            ("swFileRef=\"2\"", "swFileRef=\"404\""),
            ("swFileRef=\"2\"", "swFileRef=\"3\""),
            ("swName=\"Sub\"", "swName=\"/example/Sub\""),
            ("swHidden=\"YES\"", "swHidden=\"true\""),
            ("swSuppressed=\"YES\"", ""),
            (
                "swMostRecentConfiguration=\"NO\"",
                "swMostRecentConfiguration=\"YES\"",
            ),
            (
                "swMostRecentConfiguration=\"YES\"",
                "swMostRecentConfiguration=\"NO\"",
            ),
            ("swModelRef=\"10\"", "swModelRef=\"11\""),
            ("swModelRef=\"10\"", "swModelRef=\"13\""),
            ("swModelRef=\"13\"", "swModelRef=\"404\""),
        ] {
            assert_eq!(
                parse(good.replacen(old, new, 1).as_bytes()).unwrap_err(),
                INVALID,
                "{old} -> {new}"
            );
        }
        assert_eq!(parse(b"\xff").unwrap_err(), INVALID);
        let dtd = format!("<!DOCTYPE swSolidWorks>{good}");
        assert_eq!(parse(dtd.as_bytes()).unwrap_err(), INVALID);
    }

    #[test]
    fn rejects_cycles_even_in_inactive_models() {
        let models = MODELS.replace(
            r#"swConfigurationName="Inactive"/>"#,
            r#"swConfigurationName="Inactive"><swReference id="24" swModelRef="13"
              swName="Loop" swReferenceNumber="1" swSuppressed="YES" swHidden="NO" swFlexible="NO"
              swExcludeFromBOM="NO" swIsVirtualComponent="NO"/></swModel>"#,
        );
        assert_eq!(
            parse(document(&models, CONFIGS).as_bytes()).unwrap_err(),
            INVALID
        );
    }

    fn graph(levels: usize, fanout: usize, extra_root_refs: usize) -> String {
        use std::fmt::Write as _;
        const FLAGS: &str = r#"swHidden="NO" swSuppressed="NO" swFlexible="NO" swExcludeFromBOM="NO" swIsVirtualComponent="NO""#;
        let mut models = String::new();
        for level in 0..=levels {
            let id = 100 + level;
            let (file, config) = if level == 0 {
                (1, "Active")
            } else {
                (2, "Default")
            };
            write!(
                models,
                r#"<swModel id="{id}" swFileRef="{file}" swConfigurationName="{config}">"#
            )
            .unwrap();
            if level < levels {
                for i in 0..fanout {
                    let occ = 1000 + level * fanout + i;
                    let next = id + 1;
                    write!(models, r#"<swReference id="{occ}" swName="Sub" swReferenceNumber="{i}" swModelRef="{next}" {FLAGS}/>"#).unwrap();
                }
            }
            if level == 0 {
                for i in 0..extra_root_refs {
                    let occ = 4000 + i;
                    let leaf = 100 + levels;
                    write!(models, r#"<swReference id="{occ}" swName="Extra" swReferenceNumber="{i}" swModelRef="{leaf}" {FLAGS}/>"#).unwrap();
                }
            }
            models.push_str("</swModel>");
        }
        document(
            &models,
            r#"<swConfiguration id="6" swName="Active" swModelRef="100" swMostRecentConfiguration="YES" swConfigurationNeedsUpdate="NO"/>"#,
        )
    }

    #[test]
    fn saved_flags_point_to_the_nearest_direct_row_in_each_copy() {
        let xml = graph(3, 2, 0)
            .replace(r#"id="103" swFileRef="2""#, r#"id="103" swFileRef="3""#)
            .replacen(r#"swHidden="NO""#, r#"swHidden="YES""#, 1)
            .replace(
                r#"swModelRef="102" swHidden="NO" swSuppressed="NO""#,
                r#"swModelRef="102" swHidden="NO" swSuppressed="YES""#,
            )
            .replace(
                r#"swReferenceNumber="1" swModelRef="103" swHidden="NO""#,
                r#"swReferenceNumber="1" swModelRef="103" swHidden="YES""#,
            );
        let tree = parse(xml.as_bytes()).unwrap();
        let bytes = crate::sldasm::Occurrences::snapshot(&tree).csv().unwrap();
        let mut reader = csv::Reader::from_reader(&bytes[..]);
        let headers = reader.headers().unwrap();
        assert_eq!(
            (&headers[14], &headers[15]),
            ("Hidden by row", "Suppressed by row")
        );
        let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
        for (i, hidden, suppressed) in [
            (2, "1", "2"),
            (3, "4", "2"),
            (5, "1", "5"),
            (9, "", "9"),
            (10, "11", "9"),
        ] {
            assert_eq!((&rows[i][14], &rows[i][15]), (hidden, suppressed));
        }
        // All eight pins inherit suppression. Four inherit hidden
        // from the first branch; two more set it directly in the second.
        assert_eq!(tree.rows[0].references.both, 4);
        assert_eq!(tree.rows[7].references.both, 2);
        assert_eq!(tree.parts[0].references.both, 6);
        assert_eq!(tree.parts[0].references.neither(), 0);
        assert_eq!(
            crate::sldasm::reference_flags(&tree.rows, 2),
            "Hidden by row #1 · Suppressed by row #2"
        );
        assert_eq!(
            crate::sldasm::reference_flags(&tree.rows, 3),
            "Hidden · Suppressed by row #2"
        );
    }

    #[test]
    fn branch_totals_follow_expanded_copies_and_overlap_inherited_flags() {
        let xml = graph(3, 2, 0)
            .replace(r#"id="103" swFileRef="2""#, r#"id="103" swFileRef="3""#)
            .replacen(r#"swHidden="NO""#, r#"swHidden="YES""#, 1)
            .replacen(r#"swSuppressed="NO""#, r#"swSuppressed="YES""#, 1);
        let tree = parse(xml.as_bytes()).unwrap();
        let mut browse = crate::sldasm::Browse::default();
        browse.collapsed.extend([0, 7]);
        browse.filter = Filter::Suppressed;
        browse.query = "Pin".into();
        assert_eq!(browse.indices(&tree).as_ref(), [0, 1, 2, 3, 4, 5, 6]);
        for (i, total, flagged) in [(0, 4, 4), (1, 2, 2), (7, 4, 0), (8, 2, 0)] {
            assert_eq!(
                tree.rows[i].references,
                References {
                    total,
                    hidden: flagged,
                    suppressed: flagged,
                    both: flagged,
                }
            );
            assert_eq!(tree.rows[i].references.neither(), total - flagged);
        }
        assert_eq!(tree.rows[0].parent, None);
        assert_eq!(tree.rows[2].parent, Some(1));
        assert_eq!(tree.rows[9].parent, Some(8));
        browse.reveal(&tree, tree.rows[2].parent.unwrap());
        assert!(browse.filter == Filter::Suppressed);
        assert_eq!(browse.query, "Pin");
        assert_eq!(browse.collapsed.len(), 2);
        assert_eq!(tree.parts[0].copies.len(), 8);
        assert_eq!(tree.parts[0].references.both, 4);
        assert_eq!(tree.parts[0].references.neither(), 4);
    }

    #[test]
    fn indexed_copies_share_context_only_between_included_hits() {
        let xml = graph(3, 2, 0).replace(r#"id="103" swFileRef="2""#, r#"id="103" swFileRef="3""#);
        let mut tree = parse(xml.as_bytes()).unwrap();
        let copies = &tree.parts[0].copies;
        assert_eq!(copies.len(), 8);
        for &index in &[copies[1], copies[2], copies[3], copies[6]] {
            tree.rows[index].hidden = true;
        }
        let hits = tree.matching_rows("part#1", Filter::Hidden);
        assert_eq!(hits.direct, [copies[1], copies[2], copies[3], copies[6]]);
        let scan = crate::component_tree::matching_rows(
            &tree.rows,
            |row| row.depth,
            |i, row| row.hidden && copies.contains(&i),
        );
        assert_eq!(hits.visible, scan.visible);
    }

    #[test]
    fn bounds_occurrence_depth_and_expanded_rows() {
        let tree = parse(graph(MAX_DEPTH + 1, 1, 0).as_bytes()).unwrap();
        assert_eq!(tree.rows.last().unwrap().depth, MAX_DEPTH);
        assert_eq!(
            parse(graph(MAX_DEPTH + 2, 1, 0).as_bytes()).unwrap_err(),
            LIMIT
        );
        let tree = parse(graph(11, 2, 2).as_bytes()).unwrap();
        assert_eq!(tree.rows.len(), MAX_ROWS);
        assert!(tree.rows.iter().all(|r| r.references.total == 0));
        assert_eq!(parse(graph(11, 2, 3).as_bytes()).unwrap_err(), LIMIT);
    }

    #[test]
    fn bounds_xml_size_node_count_and_depth_and_display_text() {
        assert_eq!(parse(&vec![b' '; MAX_XML_BYTES + 1]).unwrap_err(), LIMIT);
        let good = document(MODELS, CONFIGS);
        let many = format!(
            "<swExtFeatureList>{}</swExtFeatureList>",
            "<x/>".repeat(MAX_NODES as usize)
        );
        let deep = format!(
            "<swExtFeatureList>{}{}</swExtFeatureList>",
            "<x>".repeat(MAX_DEPTH),
            "</x>".repeat(MAX_DEPTH)
        );
        for extension in [many, deep] {
            assert_eq!(
                parse(good.replace("<swExtFeatureList/>", &extension).as_bytes()).unwrap_err(),
                LIMIT
            );
        }
        let long = good.replace(
            "swName=\"Sub\"",
            &format!("swName=\"{}\"", "x".repeat(MAX_LABEL_BYTES + 1)),
        );
        assert_eq!(parse(long.as_bytes()).unwrap_err(), LIMIT);
    }
}
