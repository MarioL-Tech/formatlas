//! Static Creo thumbnails only. No external references or feature replay.
mod compress;
mod index;

use std::{io::Read, path::Path};

use crate::{
    loaders::{self, LoadResult},
    picture::Picture,
};
use eframe::egui;

pub fn numbered(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit()))
        && path
            .file_stem()
            .and_then(|s| Path::new(s).extension())
            .is_some_and(|s| s.eq_ignore_ascii_case("prt"))
}

// Unnumbered .prt is shared with NX. Sniff only on the loader thread.
pub fn is_part(path: &Path) -> bool {
    let mut prefix = [0; 12];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut prefix))
        .is_ok()
        && &prefix == b"#UGC:2 PART "
}

pub fn open(path: &Path) -> LoadResult<Vec<egui::ColorImage>> {
    let stamp = loaders::source_stamp(path).ok_or("Could not read the Creo part.")?;
    let data = loaders::read_bounded(path, 32 * 1024 * 1024)?;
    if loaders::source_stamp(path).as_ref() != Some(&stamp) {
        return Err("The part changed. Reopen it to see the new version.".into());
    }
    let images = index::images(&data)
        .ok_or("No verified Creo part pictures. Export STEP for 3D viewing.")?;
    images
        .into_iter()
        .map(|(jpeg, side)| {
            loaders::embedded_image(&jpeg, image::ImageFormat::Jpeg, side)
                .filter(|img| img.size == [side as usize; 2])
                .ok_or_else(|| "Invalid saved Creo picture.".into())
        })
        .collect()
}

pub struct Gallery {
    pictures: Vec<Picture>,
    selected: usize,
}

impl Gallery {
    pub fn new(ctx: &egui::Context, images: Vec<egui::ColorImage>) -> Self {
        let pictures = images
            .into_iter()
            .map(|image| {
                let label = format!(
                    "{} × {} · Saved image · Not 3D",
                    image.width(),
                    image.height()
                );
                Picture::new(ctx, image, label, false)
            })
            .collect();
        Self {
            pictures,
            selected: 0,
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.strong("Creo");
        let total = self.pictures.len();
        if total > 1 {
            if ui
                .button("‹")
                .on_hover_text("Previous saved image")
                .clicked()
            {
                self.selected = (self.selected + total - 1) % total;
            }
            if ui.button("›").on_hover_text("Next saved image").clicked() {
                self.selected = (self.selected + 1) % total;
            }
            ui.label(format!("{} / {total}", self.selected + 1));
            ui.separator();
        }
        self.pictures[self.selected].toolbar(ui);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, path: &Path) {
        self.pictures[self.selected].show(ui, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_numbered_prt_versions_bypass_nx_detection() {
        for name in ["part.PRT.1", "a.b.PrT.123"] {
            assert!(matches!(
                crate::kind(Path::new(name)),
                Some(crate::Kind::Creo)
            ));
        }
        for name in [
            "part.prt",
            "file.1",
            "file.prt.",
            "file.prt.2a",
            "file.prt.2.3",
        ] {
            assert!(!numbered(Path::new(name)));
        }
        assert!(matches!(
            crate::kind(Path::new("x.PRT")),
            Some(crate::Kind::Converted(crate::step::Preview::Nx))
        ));
    }
}
