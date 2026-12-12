use std::{io::Cursor, path::Path, sync::Arc, time::Duration};

use eframe::egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use image::{AnimationDecoder, ImageDecoder, codecs::gif::GifDecoder, metadata::LoopCount};

const INPUT_LIMIT: u64 = 32 * 1024 * 1024;
const FRAME_BUDGET: usize = 48 * 1024 * 1024;
const FRAME_LIMIT: usize = 512;

pub struct Animation {
    frames: Vec<(Arc<ColorImage>, f64)>,
    index: usize,
    playing: bool,
    due: Option<f64>,
    cycles: Option<u32>,
    completed: u32,
}

impl Animation {
    pub fn open(path: &Path) -> Option<Self> {
        Self::decode(
            crate::loaders::read_bounded(path, INPUT_LIMIT).ok()?,
            FRAME_BUDGET,
        )
    }

    fn decode(bytes: Vec<u8>, budget: usize) -> Option<Self> {
        let mut gif = GifDecoder::new(Cursor::new(bytes)).ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2400);
        limits.max_image_height = Some(2400);
        limits.max_alloc = Some(48 * 1024 * 1024);
        gif.set_limits(limits).ok()?;
        let cycles = match gif.loop_count() {
            LoopCount::Infinite => None,
            LoopCount::Finite(n) => Some(n.get().saturating_add(1)),
        };
        let frame_bytes = usize::try_from(gif.total_bytes()).ok()?;
        let max_frames = budget.checked_div(frame_bytes)?.min(FRAME_LIMIT);
        let mut frames = Vec::new();
        for frame in gif.into_frames() {
            if frames.len() == max_frames {
                return None;
            }
            let frame = frame.ok()?;
            let (numer, denom) = frame.delay().numer_denom_ms();
            let delay = (f64::from(numer) / f64::from(denom) / 1000.0).max(0.02);
            let buffer = frame.into_buffer();
            let size = [buffer.width() as usize, buffer.height() as usize];
            frames.push((
                Arc::new(ColorImage::from_rgba_unmultiplied(size, buffer.as_raw())),
                delay,
            ));
        }
        (frames.len() > 1).then_some(Self {
            frames,
            index: 0,
            playing: true,
            due: None,
            cycles,
            completed: 0,
        })
    }

    pub fn first(&self) -> Arc<ColorImage> {
        Arc::clone(&self.frames[0].0)
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.due = None;
    }

    fn seek_start(&mut self, texture: &mut TextureHandle) {
        if self.index != 0 {
            self.index = 0;
            texture.set(self.first(), TextureOptions::LINEAR);
        }
        self.completed = 0;
        self.due = None;
    }

    pub fn toolbar(&mut self, ui: &mut Ui, drawing: bool, texture: &mut TextureHandle) {
        if drawing {
            self.pause();
            self.seek_start(texture);
        }
        let label = if self.playing {
            "Pause GIF"
        } else {
            "Play GIF"
        };
        if ui
            .add_enabled(!drawing, eframe::egui::Button::new(label))
            .clicked()
        {
            if self.playing {
                self.pause();
            } else {
                if self.cycles == Some(self.completed) {
                    self.seek_start(texture);
                }
                self.playing = true;
            }
        }
    }

    fn advance(&mut self, now: f64) -> bool {
        if !self.playing {
            return false;
        }
        let due = *self.due.get_or_insert(now + self.frames[self.index].1);
        if now < due {
            return false;
        }
        if self.index + 1 == self.frames.len() {
            self.completed = self.completed.saturating_add(1);
            if self.cycles == Some(self.completed) {
                self.pause();
                return false;
            }
        }
        self.index = (self.index + 1) % self.frames.len();
        self.due = Some(now + self.frames[self.index].1);
        true
    }

    pub fn show(&mut self, ui: &Ui, texture: &mut TextureHandle) {
        let now = ui.input(|input| input.time);
        if self.advance(now) {
            texture.set(
                Arc::clone(&self.frames[self.index].0),
                TextureOptions::LINEAR,
            );
        }
        if let Some(due) = self.due {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64((due - now).max(0.0)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    #[test]
    fn gif_displays_distinct_frames_and_pauses_without_resetting() {
        let bytes = include_bytes!("../tests/fixtures/playback.gif");
        let mut gif = Animation::decode(bytes.to_vec(), FRAME_BUDGET).unwrap();
        assert_eq!(gif.first().pixels[0], Color32::RED);
        assert!(!gif.advance(0.0));
        assert!(gif.advance(gif.frames[0].1));
        assert_eq!(gif.frames[gif.index].0.pixels[0], Color32::BLUE);
        gif.pause();
        assert!(!gif.advance(30.0));
        assert_eq!(gif.index, 1);
        assert!(Animation::decode(bytes.to_vec(), 16).is_none());
    }
}
