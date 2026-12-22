//! A saved product inventory and optional thumbnail, never a resolved 3D assembly.
use std::{path::Path, process::Stdio};

use eframe::egui;
use serde::Deserialize;

use crate::{
    loaders::{self, LoadResult},
    picture::Picture,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    instance: String,
    product: String,
    file: String,
    offset: [f64; 3],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Structure {
    root: String,
    rows: [Occurrence; 3],
}

pub struct Saved {
    structure: Structure,
    image: Option<egui::ColorImage>,
}

pub struct Product {
    structure: Structure,
    picture: Option<Picture>,
    selected: Option<usize>,
    query: String,
}

fn label(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && (s.as_bytes()[0].is_ascii_alphanumeric() || s.starts_with('_'))
        && !s.contains("..")
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_ .()+-".contains(&c))
        && !s.ends_with([' ', '.'])
}

fn decode(bytes: &[u8]) -> Option<Saved> {
    let reply = bytes.strip_prefix(b"formatlas-catproduct-v1\n")?;
    let delimiter = reply.iter().position(|&b| b == b'\n')?;
    let jpeg = &reply[delimiter + 1..];
    if delimiter > 4096 || jpeg.len() > 65536 {
        return None;
    }
    let structure: Structure = serde_json::from_slice(&reply[..delimiter]).ok()?;
    if !label(&structure.root) {
        return None;
    }
    for (i, row) in structure.rows.iter().enumerate() {
        if !label(&row.instance)
            || !label(&row.product)
            || !label(&row.file)
            || !row.file.to_ascii_lowercase().ends_with(".catpart")
            || !row.offset.iter().all(|v| v.abs() <= 1e6)
            || structure.rows[..i]
                .iter()
                .any(|other| other.instance == row.instance)
        {
            return None;
        }
    }
    // Missing or damaged artwork does not invalidate the verified occurrence list.
    let image = loaders::embedded_image(jpeg, image::ImageFormat::Jpeg, 130)
        .filter(|image| image.size == [130, 110]);
    Some(Saved { structure, image })
}

pub fn open(path: &Path, stdin: Stdio) -> LoadResult<Saved> {
    let stamp = loaders::source_stamp(path).ok_or("Could not read the CATProduct file.")?;
    let bytes = loaders::run_with_stdin("formatlas-cad-preview", &["--watch"], path, stdin)?;
    if loaders::source_stamp(path).as_ref() != Some(&stamp) {
        return Err("The assembly changed. Reopen it to see the new version.".into());
    }
    decode(&bytes)
        .ok_or_else(|| "Invalid CATProduct inventory. Rebuild the CAD preview helper.".into())
}

impl Saved {
    pub fn view(self, ctx: &egui::Context) -> Product {
        Product {
            structure: self.structure,
            picture: self
                .image
                .map(|image| Picture::new(ctx, image, "Saved image · Not 3D".into(), false)),
            selected: None,
            query: String::new(),
        }
    }
}

impl Product {
    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.strong("CATIA · Saved structure");
        if let Some(picture) = &mut self.picture {
            picture.toolbar(ui);
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        if self.picture.is_none() {
            self.components(ui);
            return;
        }
        egui::SidePanel::right(ui.id().with("catproduct"))
            .default_width(310.0)
            .width_range(180.0..=(ui.available_width() * 0.6).clamp(180.0, 600.0))
            .show_inside(ui, |ui| self.components(ui));
        if let Some(picture) = &mut self.picture {
            picture.show(ui, path);
        }
    }

    fn components(&mut self, ui: &mut egui::Ui) {
        let rows = &self.structure.rows;
        ui.strong(&self.structure.root);
        ui.label(format!("{} occurrences", rows.len()));
        ui.weak("Saved references only. Linked files were not opened.");
        ui.separator();
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Filter components")
                    .char_limit(128)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.selected = None;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            let query = self.query.trim().to_ascii_lowercase();
            let mut found = false;
            for (i, row) in rows.iter().enumerate() {
                if !row.matches(&query) {
                    continue;
                }
                found = true;
                if ui
                    .selectable_label(self.selected == Some(i), &row.instance)
                    .clicked()
                {
                    self.selected = (self.selected != Some(i)).then_some(i);
                }
            }
            if !found {
                ui.weak("No matching components");
            }
            if let Some(i) = self.selected {
                let row = &rows[i];
                ui.separator();
                ui.strong(&row.instance);
                ui.label(format!("Product: {}", row.product));
                ui.label(format!("Reference: {}", row.file));
                ui.weak("Saved position · mm");
                let [x, y, z] = row.offset;
                ui.monospace(format!("X {x:.3}   Y {y:.3}   Z {z:.3}"));
            }
        });
    }
}

impl Occurrence {
    fn matches(&self, query: &str) -> bool {
        [&self.instance, &self.product, &self.file]
            .iter()
            .any(|s| s.to_ascii_lowercase().contains(query))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &str = concat!(
        "formatlas-catproduct-v1\n",
        r#"{"root":"Example","rows":["#,
        r#"{"instance":"A.1","product":"Rail","file":"rail.CATPart","offset":[0,0,0]},"#,
        r#"{"instance":"B.1","product":"Clip","file":"spring.CATPart","offset":[2,0,0]},"#,
        r#"{"instance":"B.2","product":"Clip","file":"spring.CATPart","offset":[5,0,0]}]}"#,
        "\n"
    );

    #[test]
    fn repeated_parts_keep_separate_positions_and_search_names() {
        let saved = decode(format!("{REPLY}not a jpeg").as_bytes()).unwrap();
        assert!(saved.image.is_none());
        let rows = saved.structure.rows;
        assert_eq!(rows.iter().filter(|r| r.matches("spring")).count(), 2);
        assert_eq!(rows.iter().filter(|r| r.matches("clip")).count(), 2);
        assert!(!rows[1].matches("b.2"));
        assert!(rows[2].matches("b.2"));
        assert_eq!(rows[2].offset, [5., 0., 0.]);
    }

    #[test]
    fn refuse_bad_replies_and_paths() {
        for (old, new) in [
            ("v1", "v2"),
            ("B.1", "B.2"),
            ("Clip", ".Clip"),
            ("Clip", "Clip."),
            ("rail.", "../rail."),
            ("Clip", "C:\\\\Clip"),
            ("[2,0,0]", "[2,0]"),
            ("[2,0,0]", "[1e8,0,0]"),
            ("CATPart", "CATProduct"),
        ] {
            assert!(decode(REPLY.replace(old, new).as_bytes()).is_none());
        }
        assert!(decode(format!("{REPLY}{}", "x".repeat(65537)).as_bytes()).is_none());
        assert!(matches!(
            crate::kind(Path::new("x.CaTpRoDuCt")),
            Some(crate::Kind::CatProduct)
        ));
    }
}
