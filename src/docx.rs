//! Bounded, read-only view of the WordprocessingML main document part.

use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek},
    path::Path,
    sync::Arc,
};

use eframe::egui::{self, RichText};
use roxmltree::{Document, Node, ParsingOptions};
use url::Url;
use zip::{ZipArchive, result::ZipError};

use crate::loaders::LoadResult;

const PACKAGE_LIMIT: u64 = 64 * 1024 * 1024;
const ENTRY_LIMIT: usize = 4096;
const METADATA_LIMIT: u64 = 512 * 1024;
const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
const PARAGRAPH_LIMIT: usize = 4000;
const SPAN_LIMIT: usize = 12000;
const TEXT_LIMIT: usize = 256 * 1024;
const PREVIEW_LIMIT: &str = "This DOCX exceeds the text preview's size limit.";

const PACKAGE_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CONTENT_TYPE_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const DOCX_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STRICT_WORD_NS: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_REL_NS: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

#[derive(Debug, PartialEq, Eq)]
enum Link {
    Web(Arc<str>),
    Bookmark(String),
}

struct Span {
    text: String,
    link: Option<Link>,
}

pub struct Docx {
    paragraphs: Vec<Vec<Span>>,
    bookmarks: HashMap<String, usize>,
    pending_jump: Option<usize>,
}

impl Docx {
    pub fn open(path: &Path) -> LoadResult<Self> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let size = file.metadata().map_err(|error| error.to_string())?.len();
        if size > PACKAGE_LIMIT {
            return Err(PREVIEW_LIMIT.into());
        }
        Self::read(file)
    }

    fn read(file: impl Read + Seek) -> LoadResult<Self> {
        let mut archive =
            ZipArchive::new(file).map_err(|error| format!("Cannot open DOCX package: {error}"))?;
        if archive.len() > ENTRY_LIMIT {
            return Err(PREVIEW_LIMIT.into());
        }
        let root_xml = required_part(&mut archive, "_rels/.rels", METADATA_LIMIT)?;
        let root = xml(&root_xml, "_rels/.rels")?;
        let mut documents = relationships(&root)?.filter(|node| rel_type(*node, "officeDocument"));
        let Some(main) = documents.next() else {
            return Err("The DOCX package has no main document relationship.".into());
        };
        if documents.next().is_some() {
            return Err("The DOCX package has multiple main document relationships.".into());
        }
        if !matches!(main.attribute("TargetMode"), None | Some("Internal")) {
            return Err("The DOCX main document must be inside the package.".into());
        }
        let part = main
            .attribute("Target")
            .and_then(local_part_name)
            .ok_or("Invalid DOCX main document part name.")?;

        let types_xml = required_part(&mut archive, "[Content_Types].xml", METADATA_LIMIT)?;
        let types = xml(&types_xml, "[Content_Types].xml")?;
        if !is_docx_part(types.root_element(), part) {
            return Err("The package does not declare a standard DOCX main document.".into());
        }

        let main_xml = required_part(&mut archive, part, DOCUMENT_LIMIT)?;
        let (dir, filename) = part.rsplit_once('/').unwrap_or(("", part));
        let prefix = if dir.is_empty() { "" } else { "/" };
        let rels_part = format!("{dir}{prefix}_rels/{filename}.rels");
        let rels_xml = read_part(&mut archive, &rels_part, METADATA_LIMIT)?;
        let rels = rels_xml
            .as_deref()
            .map(|source| xml(source, &rels_part))
            .transpose()?;
        let mut links = HashMap::new();
        if let Some(rels) = &rels {
            for node in relationships(rels)? {
                if let Some(id) = node.attribute("Id") {
                    let url = if rel_type(node, "hyperlink")
                        && node.attribute("TargetMode") == Some("External")
                    {
                        node.attribute("Target").and_then(web_url)
                    } else {
                        None
                    };
                    if links.insert(id, url).is_some() {
                        return Err(
                            "The DOCX main document contains duplicate relationship IDs.".into(),
                        );
                    }
                }
            }
        }
        Self::from_document(&xml(&main_xml, part)?, &links)
    }

    fn from_document(
        doc: &Document<'_>,
        links: &HashMap<&str, Option<Arc<str>>>,
    ) -> LoadResult<Self> {
        let root = doc.root_element();
        let ns = root.tag_name().namespace().unwrap_or_default();
        if !matches!(ns, WORD_NS | STRICT_WORD_NS) || !root.has_tag_name((ns, "document")) {
            return Err("The DOCX main part is not a WordprocessingML document.".into());
        }
        let body = root
            .children()
            .find(|node| node.has_tag_name((ns, "body")))
            .ok_or("The DOCX document has no readable body.")?;
        let rel_ns = if ns == WORD_NS { REL_NS } else { STRICT_REL_NS };
        let mut paragraphs = Vec::new();
        let mut bookmarks = HashMap::new();
        let (mut text_len, mut span_count) = (0, 0);
        // Flatten ordinary tables in document order without descending into other
        // containers, e.g. drawings, objects, field code or alternate content.
        let mut stack = vec![body.children()];
        while let Some(children) = stack.last_mut() {
            let Some(node) = children.next() else {
                stack.pop();
                continue;
            };
            if node.tag_name().namespace() != Some(ns) {
                continue;
            }
            match node.tag_name().name() {
                "tbl" | "tr" | "tc" => stack.push(node.children()),
                "p" => {
                    if paragraphs.len() == PARAGRAPH_LIMIT {
                        return Err(PREVIEW_LIMIT.into());
                    }
                    let mut spans = Vec::new();
                    let mut field = Field::default();
                    for inline in node.children() {
                        if inline.has_tag_name((ns, "r")) {
                            field.run(inline, ns, &mut spans);
                        } else if inline.has_tag_name((ns, "hyperlink"))
                            || inline.has_tag_name((ns, "fldSimple"))
                        {
                            let link = if inline.has_tag_name((ns, "fldSimple")) {
                                inline
                                    .attribute((ns, "instr"))
                                    .and_then(reference_link)
                                    .filter(|_| {
                                        !inline.descendants().any(|child| {
                                            child != inline
                                                && (child.has_tag_name((ns, "fldSimple"))
                                                    || child.has_tag_name((ns, "fldChar")))
                                        })
                                    })
                            } else if let Some(id) = inline.attribute((rel_ns, "id")) {
                                links.get(id).and_then(|url| url.clone()).map(Link::Web)
                            } else {
                                inline
                                    .attribute((ns, "anchor"))
                                    .filter(|anchor| !anchor.is_empty())
                                    .map(|anchor| Link::Bookmark(anchor.to_owned()))
                            };
                            let mut text = String::new();
                            for child in inline.children() {
                                if child.has_tag_name((ns, "r")) {
                                    text.push_str(&run_text(child, ns));
                                }
                                add_bookmark(child, ns, paragraphs.len(), &mut bookmarks);
                            }
                            if field.depth == 0 {
                                append_span(&mut spans, text, link);
                            } else {
                                field.invalid = true;
                                field.text.push_str(&text);
                            }
                        }
                        add_bookmark(inline, ns, paragraphs.len(), &mut bookmarks);
                    }
                    // An unclosed field must not link the rest of the paragraph.
                    append_span(&mut spans, field.text, None);
                    text_len += spans.iter().map(|span| span.text.len()).sum::<usize>();
                    span_count += spans.len();
                    if text_len > TEXT_LIMIT || span_count > SPAN_LIMIT {
                        return Err(PREVIEW_LIMIT.into());
                    }
                    paragraphs.push(spans);
                }
                _ => {}
            }
        }
        Ok(Self {
            paragraphs,
            bookmarks,
            pending_jump: None,
        })
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.weak("Body and table text only. Cross-references show saved values. Page layout, formatting, images and embedded content are not shown.");
        let jump = self.pending_jump.take();
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                crate::documents::text_preview_frame().show(ui, |ui| {
                    if self.paragraphs.iter().all(Vec::is_empty) {
                        ui.weak("No readable body text.");
                    }
                    for (index, paragraph) in self.paragraphs.iter().enumerate() {
                        let row = ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if paragraph.is_empty() {
                                ui.label(" ");
                            }
                            for span in paragraph {
                                match &span.link {
                                    Some(Link::Web(url)) => {
                                        ui.hyperlink_to(&span.text, url.as_ref());
                                    }
                                    Some(Link::Bookmark(name))
                                        if self.bookmarks.contains_key(name) =>
                                    {
                                        let link = RichText::new(&span.text)
                                            .color(ui.visuals().hyperlink_color)
                                            .underline();
                                        if ui
                                            .add(egui::Label::new(link).sense(egui::Sense::click()))
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(format!("Jump to bookmark: {name}"))
                                            .clicked()
                                        {
                                            self.pending_jump = self.bookmarks.get(name).copied();
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                    _ => {
                                        ui.label(&span.text);
                                    }
                                }
                            }
                        });
                        if jump == Some(index) {
                            row.response.scroll_to_me(Some(egui::Align::TOP));
                        }
                    }
                })
            });
    }
}

fn read_part(
    archive: &mut ZipArchive<impl Read + Seek>,
    name: &str,
    limit: u64,
) -> LoadResult<Option<String>> {
    let part = match archive.by_name(name) {
        Ok(part) => part,
        Err(ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(format!("Cannot read DOCX part {name}: {error}")),
    };
    if part.size() > limit {
        return Err(PREVIEW_LIMIT.into());
    }
    let mut bytes = Vec::new();
    part.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read DOCX part {name}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(PREVIEW_LIMIT.into());
    }
    // XML parts may use UTF-8 or BOM-marked UTF-16.
    let text = if let Some((bom, rest)) = bytes.split_at_checked(2)
        && matches!(bom, [0xff, 0xfe] | [0xfe, 0xff])
    {
        if rest.len() % 2 != 0 {
            return Err(format!("Invalid UTF-16 in DOCX part {name}."));
        }
        let decode = if bom[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units: Vec<_> = rest.chunks_exact(2).map(|p| decode([p[0], p[1]])).collect();
        String::from_utf16(&units).map_err(|_| format!("Invalid UTF-16 in DOCX part {name}."))?
    } else {
        String::from_utf8(bytes).map_err(|_| format!("Invalid UTF-8 in DOCX part {name}."))?
    };
    Ok(Some(text))
}

fn required_part(
    archive: &mut ZipArchive<impl Read + Seek>,
    name: &str,
    limit: u64,
) -> LoadResult<String> {
    read_part(archive, name, limit)?.ok_or_else(|| format!("Missing DOCX part {name}."))
}

fn xml<'a>(source: &'a str, part: &str) -> LoadResult<Document<'a>> {
    Document::parse_with_options(
        source,
        ParsingOptions {
            nodes_limit: 150_000,
            allow_dtd: false,
            ..Default::default()
        },
    )
    .map_err(|error| format!("Invalid DOCX XML in {part}: {error}"))
}

fn relationships<'a, 'input>(
    doc: &'a Document<'input>,
) -> LoadResult<impl Iterator<Item = Node<'a, 'input>>> {
    let root = doc.root_element();
    if !root.has_tag_name((PACKAGE_REL_NS, "Relationships")) {
        return Err("Invalid DOCX relationship part.".into());
    }
    Ok(root
        .children()
        .filter(|node| node.has_tag_name((PACKAGE_REL_NS, "Relationship"))))
}

fn rel_type(node: Node<'_, '_>, expected: &str) -> bool {
    node.attribute("Type")
        .and_then(|kind| kind.rsplit_once('/'))
        .is_some_and(|(ns, name)| matches!(ns, REL_NS | STRICT_REL_NS) && name == expected)
}

fn local_part_name(target: &str) -> Option<&str> {
    let part = target.strip_prefix('/').unwrap_or(target);
    // This is a ZIP lookup, never a path opened on the host filesystem.
    (!part.contains(['\\', ':', '?', '#'])
        && !part.chars().any(|c| c.is_control() || c.is_whitespace())
        && part
            .split('/')
            .all(|segment| !matches!(segment, "" | "." | "..")))
    .then_some(part)
}

fn is_docx_part(root: Node<'_, '_>, path: &str) -> bool {
    root.has_tag_name((CONTENT_TYPE_NS, "Types"))
        && root.children().any(|node| {
            node.has_tag_name((CONTENT_TYPE_NS, "Override"))
                && node
                    .attribute("PartName")
                    .and_then(|name| name.strip_prefix('/'))
                    == Some(path)
                && node.attribute("ContentType") == Some(DOCX_CONTENT_TYPE)
        })
}

fn web_url(target: &str) -> Option<Arc<str>> {
    if target.len() > 4096
        || target.contains('\\')
        || target.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let (_, authority) = target.split_once("://")?;
    if authority.starts_with('/') {
        return None;
    }
    let url = Url::parse(target).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| Arc::from(url.as_str()))
}

// Read the stored result only. Never resolve files or evaluate instructions.
fn reference_link(instruction: &str) -> Option<Link> {
    let mut tokens = instruction.split_ascii_whitespace();
    let kind = tokens.next()?;
    let name = tokens.next()?;
    if !(kind.eq_ignore_ascii_case("REF") || kind.eq_ignore_ascii_case("PAGEREF"))
        || !name.chars().all(|c| c.is_alphanumeric() || c == '_')
        || !tokens.any(|token| token.eq_ignore_ascii_case(r"\h"))
    {
        return None;
    }
    Some(Link::Bookmark(name.to_owned()))
}

// Complex fields can split both the instruction and its result across runs.
// Only link a complete, non-nested field within a single paragraph.
#[derive(Default)]
struct Field {
    depth: usize,
    instruction: String,
    separated: bool,
    invalid: bool,
    text: String,
}

impl Field {
    fn run(&mut self, run: Node<'_, '_>, ns: &str, spans: &mut Vec<Span>) {
        for child in run
            .children()
            .filter(|n| n.tag_name().namespace() == Some(ns))
        {
            match child.tag_name().name() {
                "fldChar" => match child.attribute((ns, "fldCharType")) {
                    Some("begin") => {
                        self.invalid |= self.depth > 0;
                        self.depth += 1;
                    }
                    Some("separate") if self.depth > 0 => {
                        self.invalid |= self.separated || !self.text.is_empty();
                        self.separated = true;
                    }
                    Some("end") if self.depth > 0 => {
                        self.depth -= 1;
                        if self.depth == 0 {
                            let field = std::mem::take(self);
                            let link = if field.separated && !field.invalid {
                                reference_link(&field.instruction)
                            } else {
                                None
                            };
                            append_span(spans, field.text, link);
                        }
                    }
                    _ => self.invalid = self.depth > 0,
                },
                "instrText" if self.depth > 0 => {
                    self.invalid |= self.separated;
                    self.instruction.push_str(child.text().unwrap_or_default());
                }
                _ if self.depth > 0 => push_text(child, &mut self.text),
                _ => {
                    let mut text = String::new();
                    push_text(child, &mut text);
                    append_span(spans, text, None);
                }
            }
        }
    }
}

fn run_text(run: Node<'_, '_>, ns: &str) -> String {
    let mut text = String::new();
    for child in run.children() {
        if child.tag_name().namespace() == Some(ns) {
            push_text(child, &mut text);
        }
    }
    text
}

fn push_text(child: Node<'_, '_>, text: &mut String) {
    match child.tag_name().name() {
        "t" => {
            for node in child.children().filter(|node| node.is_text()) {
                text.push_str(node.text().unwrap_or_default());
            }
        }
        "tab" => text.push('\t'),
        "br" | "cr" => text.push('\n'),
        "noBreakHyphen" => text.push('\u{2011}'),
        _ => {}
    }
}

fn add_bookmark(
    node: Node<'_, '_>,
    ns: &str,
    paragraph: usize,
    bookmarks: &mut HashMap<String, usize>,
) {
    if node.has_tag_name((ns, "bookmarkStart"))
        && let Some(name) = node.attribute((ns, "name")).filter(|name| !name.is_empty())
    {
        bookmarks.entry(name.to_owned()).or_insert(paragraph);
    }
}

fn append_span(spans: &mut Vec<Span>, text: String, link: Option<Link>) {
    if !text.is_empty() {
        if let Some(last) = spans.last_mut()
            && last.link == link
        {
            last.text.push_str(&text);
        } else {
            spans.push(Span { text, link });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn package(target_mode: &str) -> Cursor<Vec<u8>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in [
            (
                "_rels/.rels",
                format!(
                    r#"<Relationships xmlns="{PACKAGE_REL_NS}">
                <Relationship Id="main" Type="{REL_NS}/officeDocument" Target="word/document.xml" TargetMode="{target_mode}"/>
            </Relationships>"#
                ),
            ),
            (
                "[Content_Types].xml",
                format!(
                    r#"<Types xmlns="{CONTENT_TYPE_NS}">
                <Override PartName="/word/document.xml" ContentType="{DOCX_CONTENT_TYPE}"/>
            </Types>"#
                ),
            ),
            (
                "word/_rels/document.xml.rels",
                format!(
                    r#"<Relationships xmlns="{PACKAGE_REL_NS}">
                <Relationship Id="web" Type="{REL_NS}/hyperlink" Target="https://example.test/a?x=1&amp;y=2" TargetMode="External"/>
                <Relationship Id="file" Type="{REL_NS}/hyperlink" Target="file:///tmp/other" TargetMode="External"/>
            </Relationships>"#
                ),
            ),
            (
                "word/document.xml",
                format!(
                    r#"<w:document xmlns:w="{WORD_NS}" xmlns:r="{REL_NS}"><w:body>
                <w:p><w:hyperlink w:anchor="destination"><w:r><w:t>Jump</w:t></w:r></w:hyperlink></w:p>
                <w:tbl><w:tr><w:tc><w:p><w:bookmarkStart w:name="destination" w:id="1"/><w:r><w:t>Table target</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
                <w:p><w:hyperlink r:id="web"><w:r><w:t>Website</w:t></w:r></w:hyperlink></w:p>
                <w:p><w:hyperlink r:id="file"><w:r><w:t>Local file</w:t></w:r></w:hyperlink></w:p>
            </w:body></w:document>"#
                ),
            ),
        ] {
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(contents.as_bytes()).unwrap();
        }
        archive.finish().unwrap()
    }

    #[test]
    fn resolves_bookmark_and_web_link_but_keeps_local_file_link_as_text() {
        let doc = Docx::read(package("Internal")).unwrap();
        assert_eq!(doc.paragraphs.len(), 4);
        assert_eq!(doc.bookmarks["destination"], 1);
        assert_eq!(
            doc.paragraphs[0][0].link,
            Some(Link::Bookmark("destination".into()))
        );
        assert_eq!(doc.paragraphs[1][0].text, "Table target");
        assert_eq!(
            doc.paragraphs[2][0].link,
            Some(Link::Web("https://example.test/a?x=1&y=2".into()))
        );
        assert_eq!(doc.paragraphs[3][0].text, "Local file");
        assert_eq!(doc.paragraphs[3][0].link, None);
    }

    #[test]
    fn follows_saved_cross_references_without_recalculating_fields() {
        let body = format!(
            r#"<w:document xmlns:w="{WORD_NS}"><w:body>
            <w:p><w:fldSimple w:instr=" PAGEREF _Ref123 \h ">
                <w:r><w:t>42</w:t></w:r>
            </w:fldSimple></w:p>
            <w:p><w:r><w:t>See </w:t></w:r>
                <w:r><w:fldChar w:fldCharType="begin"/></w:r>
                <w:r><w:instrText> RE</w:instrText></w:r>
                <w:r><w:instrText>F _Ref123 \r \h \* MERGEFORMAT </w:instrText></w:r>
                <w:r><w:fldChar w:fldCharType="separate"/></w:r>
                <w:r><w:t>Section </w:t></w:r><w:r><w:t>5</w:t></w:r>
                <w:r><w:fldChar w:fldCharType="end"/></w:r>
                <w:r><w:t>.</w:t></w:r>
            </w:p>
            <w:p><w:bookmarkStart w:name="_Ref123" w:id="7"/><w:r><w:t>Target</w:t></w:r></w:p>
            </w:body></w:document>"#
        );
        let doc = Docx::from_document(&xml(&body, "test").unwrap(), &HashMap::new()).unwrap();
        let link = Some(Link::Bookmark("_Ref123".into()));
        assert_eq!(doc.bookmarks["_Ref123"], 2);
        assert_eq!(doc.paragraphs[0][0].text, "42");
        assert_eq!(doc.paragraphs[0][0].link, link);
        let line = &doc.paragraphs[1];
        assert_eq!(line.len(), 3);
        assert_eq!(line[0].text, "See ");
        assert_eq!(line[1].text, "Section 5");
        assert_eq!(line[1].link, link);
        assert_eq!(line[2].text, ".");
        assert_eq!(line[2].link, None);
    }

    #[test]
    fn unsupported_or_incomplete_fields_are_inert_saved_text() {
        let body = format!(
            r#"<w:document xmlns:w="{STRICT_WORD_NS}"><w:body>
            <w:p><w:fldSimple w:instr="REF name"><w:r><w:t>Plain</w:t></w:r></w:fldSimple>
                <w:fldSimple w:instr="INCLUDETEXT file:///local \h"><w:r><w:t> cached</w:t></w:r></w:fldSimple>
            </w:p>
            <w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>
                <w:r><w:instrText>REF name \h</w:instrText></w:r>
                <w:r><w:fldChar w:fldCharType="separate"/></w:r>
                <w:r><w:t>Unclosed</w:t></w:r>
            </w:p>
            <w:p><w:bookmarkStart w:name="name" w:id="7"/><w:r><w:t>Next</w:t></w:r></w:p>
            <w:p><w:r><w:fldChar w:fldCharType="begin"/>
                <w:instrText>REF name \h</w:instrText><w:fldChar w:fldCharType="separate"/>
                <w:fldChar w:fldCharType="begin"/><w:instrText>PAGE</w:instrText>
                <w:fldChar w:fldCharType="separate"/><w:t>Nested</w:t>
                <w:fldChar w:fldCharType="end"/><w:fldChar w:fldCharType="end"/></w:r></w:p>
            <w:p><w:fldSimple w:instr="REF name \h">
                <w:r><w:fldChar w:fldCharType="begin"/><w:t>Malformed</w:t></w:r>
            </w:fldSimple></w:p>
            </w:body></w:document>"#
        );
        let doc = Docx::from_document(&xml(&body, "test").unwrap(), &HashMap::new()).unwrap();
        let expected = ["Plain cached", "Unclosed", "Next", "Nested", "Malformed"];
        assert_eq!(doc.paragraphs.len(), expected.len());
        for (line, text) in doc.paragraphs.iter().zip(expected) {
            assert_eq!(line.len(), 1);
            assert_eq!(line[0].text, text);
            assert_eq!(line[0].link, None);
        }
    }

    #[test]
    fn rejects_external_main_document_without_fetching_it() {
        let Err(error) = Docx::read(package("External")) else {
            panic!("accepted an external main document");
        };
        assert!(error.contains("must be inside the package"));
    }
}
