use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use eframe::egui::{self, Color32};
use gst::prelude::*;
use gst_video::prelude::*;

use crate::{
    loaders::LoadResult,
    media_controls::{self, Command, Transport},
};

struct Frame {
    image: egui::ColorImage,
    aspect: f32,
}

type FrameSlot = Arc<Mutex<Option<Frame>>>;

pub struct Media {
    playback: gst::Element,
    bus: gst::Bus,
    next_frame: FrameSlot,
    video: Option<(egui::TextureHandle, f32)>,
    playing: bool,
    ended: bool,
    volume: f64,
    scrubbing: Option<f64>,
    error: Option<String>,
}

impl Media {
    pub fn open(path: &Path, ctx: &egui::Context) -> LoadResult<Self> {
        Self::with_audio_sink(path, ctx, None)
    }

    fn with_audio_sink(
        path: &Path,
        ctx: &egui::Context,
        audio_sink: Option<&gst::Element>,
    ) -> LoadResult<Self> {
        gst::init().map_err(|error| error.to_string())?;
        let uri = gst::glib::filename_to_uri(path, None).map_err(|error| error.to_string())?;
        let frames = Arc::new(Mutex::new(None));
        let video_sink = video_sink(ctx, &frames)?;
        let volume = 0.65;
        let playback = gst::ElementFactory::make("playbin")
            .property("uri", uri.as_str())
            .property("video-sink", &video_sink)
            // Only play the file's video and audio. No visualization plugin
            // or subtitle overlay is needed for the initial transport.
            .property_from_str("flags", "video+audio+soft-volume")
            .property("volume", volume)
            .build()
            .map_err(|error| format!("Could not start GStreamer: {error}"))?;
        if let Some(sink) = audio_sink {
            playback.set_property("audio-sink", sink);
        }
        let bus = playback
            .bus()
            .ok_or("GStreamer did not create a playback bus.")?;
        let wake = ctx.clone();
        bus.set_sync_handler(move |_, message| {
            if matches!(
                message.view(),
                gst::MessageView::Error(_)
                    | gst::MessageView::Eos(_)
                    | gst::MessageView::AsyncDone(_)
            ) {
                wake.request_repaint();
            }
            gst::BusSyncReply::Pass
        });

        let mut media = Self {
            playback,
            bus,
            next_frame: frames,
            video: None,
            playing: false,
            ended: false,
            volume,
            scrubbing: None,
            error: None,
        };
        // Make the first frame and duration available without playing sound.
        media.set_state(gst::State::Paused);
        Ok(media)
    }

    fn set_state(&mut self, state: gst::State) {
        match self.playback.set_state(state) {
            Ok(_) => self.playing = state == gst::State::Playing,
            Err(error) => {
                self.playing = false;
                self.error = Some(format!("Could not change playback state: {error}"));
                let _ = self.playback.set_state(gst::State::Null);
            }
        }
    }

    pub fn pause(&mut self) {
        if self.playing {
            self.set_state(gst::State::Paused);
        }
        self.scrubbing = None;
    }

    fn seek(&mut self, seconds: f64) {
        let position = gst::ClockTime::from_seconds_f64(seconds.max(0.0));
        if self
            .playback
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, position)
            .is_ok()
        {
            self.ended = false;
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Some(message) = self.bus.pop() {
            match message.view() {
                gst::MessageView::Error(error) => {
                    self.error = Some(format!("Playback failed: {}", error.error()));
                    self.set_state(gst::State::Null);
                }
                gst::MessageView::Eos(_) if self.error.is_none() => {
                    self.pause();
                    self.ended = true;
                }
                _ => {}
            }
        }
        let frame = self.next_frame.lock().ok().and_then(|mut slot| slot.take());
        if let Some(frame) = frame {
            match &mut self.video {
                Some((texture, aspect)) => {
                    texture.set(frame.image, egui::TextureOptions::LINEAR);
                    *aspect = frame.aspect;
                }
                None => {
                    self.video = Some((
                        ctx.load_texture("Video frame", frame.image, egui::TextureOptions::LINEAR),
                        frame.aspect,
                    ))
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll(ui.ctx());
        egui::TopBottomPanel::bottom(ui.id().with("media-controls"))
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().window_fill)
                    .stroke(ui.visuals().window_stroke)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 5)),
            )
            .show_inside(ui, |ui| self.transport(ui));
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
        let (viewport, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        if !viewport.is_positive() {
            return;
        }
        let painter = ui.painter_at(viewport);
        if let Some((texture, aspect)) = &self.video {
            painter.rect_filled(viewport, 4.0, Color32::BLACK);
            let width = viewport.width().min(viewport.height() * *aspect);
            let display =
                egui::Rect::from_center_size(viewport.center(), egui::vec2(width, width / *aspect));
            painter.image(
                texture.id(),
                display,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.text(
                viewport.center(),
                egui::Align2::CENTER_CENTER,
                if self.playing {
                    "Playing audio"
                } else {
                    "Media playback"
                },
                egui::FontId::proportional(17.0),
                ui.visuals().text_color(),
            );
        }
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        let ready = self.error.is_none();
        let duration = self
            .playback
            .query_duration::<gst::ClockTime>()
            .map_or(0.0, |time| time.seconds_f64());
        let current = if self.ended {
            duration
        } else {
            self.playback
                .query_position::<gst::ClockTime>()
                .map_or(0.0, |time| time.seconds_f64())
        };
        let mut position = self.scrubbing.unwrap_or(current);
        let seekable = ready && duration > 0.0;
        let timeline = ui
            .add_enabled_ui(seekable, |ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 12.0).max(0.0);
                let end = if duration > 0.0 { duration } else { 1.0 };
                ui.add(
                    egui::Slider::new(&mut position, 0.0..=end)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .interact(egui::Sense::click())
                .on_hover_text("Seek in this file")
            })
            .inner;
        if timeline.dragged() {
            self.scrubbing = Some(position);
        } else if timeline.drag_stopped() || timeline.changed() {
            self.scrubbing = None;
            self.seek(position.min(duration));
        } else if timeline.clicked_by(egui::PointerButton::Primary)
            && let Some(cursor) = timeline.interact_pointer_pos()
        {
            let fraction =
                ((cursor.x - timeline.rect.left()) / timeline.rect.width()).clamp(0.0, 1.0);
            self.seek(f64::from(fraction) * duration);
        }
        let clock = format!("{} / {}", time_label(position), time_label(duration));
        let volume_before = self.volume;
        match media_controls::show(
            ui,
            Transport {
                time: &clock,
                playing: self.playing,
                ended: self.ended,
                ready,
                seekable,
            },
            &mut self.volume,
        ) {
            Some(Command::Back) => self.seek(skip_position(current, duration, -10.0)),
            Some(Command::Forward) => self.seek(skip_position(current, duration, 10.0)),
            Some(Command::Toggle) if self.playing => self.pause(),
            Some(Command::Toggle) => {
                if self.ended {
                    self.seek(0.0);
                }
                self.set_state(gst::State::Playing);
            }
            None => {}
        }
        if self.volume != volume_before {
            self.playback.set_property("volume", self.volume);
        }
        if self.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn skip_position(current: f64, duration: f64, offset: f64) -> f64 {
    (current + offset).clamp(0.0, duration.max(0.0))
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.playback.set_state(gst::State::Null);
    }
}

fn time_label(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn video_sink(ctx: &egui::Context, frames: &FrameSlot) -> LoadResult<gst::Bin> {
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "RGBA")
        .field("width", gst::IntRange::new(1, 1920))
        .field("height", gst::IntRange::new(1, 1080))
        .build();
    let sink = gst_app::AppSink::builder()
        .caps(&caps)
        .sync(true)
        .drop(true)
        .max_buffers(1)
        .enable_last_sample(false)
        .build();
    let queue_sample = {
        let ctx = ctx.clone();
        let frames = Arc::clone(frames);
        move |sample: gst::Sample| {
            let frame = read_frame(&sample).ok_or(gst::FlowError::Error)?;
            *frames.lock().map_err(|_| gst::FlowError::Error)? = Some(frame);
            ctx.request_repaint();
            Ok(gst::FlowSuccess::Ok)
        }
    };
    let preroll = queue_sample.clone();
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_preroll(move |sink| preroll(sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?))
            .new_sample(move |sink| {
                queue_sample(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?)
            })
            .build(),
    );
    let convert = gst::ElementFactory::make("videoconvert")
        .build()
        .map_err(|error| error.to_string())?;
    let scale = gst::ElementFactory::make("videoscale")
        .build()
        .map_err(|error| error.to_string())?;
    let bin = gst::Bin::new();
    bin.add_many([&convert, &scale, sink.upcast_ref::<gst::Element>()])
        .map_err(|error| error.to_string())?;
    gst::Element::link_many([&convert, &scale, sink.upcast_ref::<gst::Element>()])
        .map_err(|error| error.to_string())?;
    let input = convert
        .static_pad("sink")
        .ok_or("Missing video input pad.")?;
    let pad = gst::GhostPad::with_target(&input).map_err(|error| error.to_string())?;
    bin.add_pad(&pad).map_err(|error| error.to_string())?;
    Ok(bin)
}

fn read_frame(sample: &gst::Sample) -> Option<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
    let width = frame.width() as usize;
    let height = frame.height() as usize;
    let stride = usize::try_from(*frame.plane_stride().first()?).ok()?;
    let row_bytes = width.checked_mul(4)?;
    if width == 0 || height == 0 || stride < row_bytes || width > 1920 || height > 1080 {
        return None;
    }
    let plane = frame.plane_data(0).ok()?;
    let mut pixels = Vec::with_capacity(width * height);
    for row in 0..height {
        for rgba in plane
            .get(row * stride..row * stride + row_bytes)?
            .chunks_exact(4)
        {
            pixels.push(Color32::from_rgba_unmultiplied(
                rgba[0], rgba[1], rgba[2], rgba[3],
            ));
        }
    }
    let aspect =
        (width as f32 * info.par().numer() as f32) / (height as f32 * info.par().denom() as f32);
    Some(Frame {
        image: egui::ColorImage::new([width, height], pixels),
        aspect: if aspect.is_finite() && aspect > 0.0 {
            aspect
        } else {
            width as f32 / height as f32
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, thread, time::Instant};

    fn fixture(name: &str) -> PathBuf {
        std::fs::canonicalize(Path::new("tests/fixtures").join(name)).unwrap()
    }

    fn open_muted(path: &Path) -> Media {
        gst::init().unwrap();
        let output = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .unwrap();
        let media = Media::with_audio_sink(path, &egui::Context::default(), Some(&output)).unwrap();
        assert_state(&media, gst::State::Paused);
        media
    }

    fn assert_state(media: &Media, expected: gst::State) {
        let (result, state, pending) = media.playback.state(gst::ClockTime::from_seconds(5));
        if result.is_err() || state != expected {
            let messages: Vec<_> = std::iter::from_fn(|| media.bus.pop())
                .filter_map(|msg| match msg.view() {
                    gst::MessageView::Error(error) => Some(error.error().to_string()),
                    _ => None,
                })
                .collect();
            panic!("Expected {expected:?}; got {result:?}, {state:?}, {pending:?} ({messages:?})");
        }
    }

    fn position(media: &Media) -> f64 {
        media
            .playback
            .query_position::<gst::ClockTime>()
            .unwrap()
            .seconds_f64()
    }

    #[test]
    fn elapsed_time_labels_cover_hours() {
        assert_eq!(time_label(65.9), "1:05");
        assert_eq!(time_label(3661.0), "1:01:01");
    }

    #[test]
    fn ten_second_skip_stays_inside_the_file() {
        assert_eq!(skip_position(4.0, 40.0, -10.0), 0.0);
        assert_eq!(skip_position(16.0, 40.0, -10.0), 6.0);
        assert_eq!(skip_position(16.0, 40.0, 10.0), 26.0);
        assert_eq!(skip_position(36.0, 40.0, 10.0), 40.0);
    }

    #[test]
    #[ignore = "requires GStreamer playback plugins; enabled by the Nix check"]
    fn decodes_video_and_preserves_playback_position_when_paused() {
        let mut media = open_muted(&fixture("playback.webm"));
        let frame = media
            .next_frame
            .lock()
            .unwrap()
            .take()
            .expect("preroll frame");
        assert_eq!(frame.image.size, [120, 90]);
        assert!(
            frame
                .image
                .pixels
                .iter()
                .any(|pixel| *pixel != frame.image.pixels[0])
        );
        assert!(!media.playing);

        media.set_state(gst::State::Playing);
        assert_state(&media, gst::State::Playing);
        let start = Instant::now();
        while position(&media) < 0.15 && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(position(&media) >= 0.15);
        media.pause();
        assert_state(&media, gst::State::Paused);
        let paused_at = position(&media);
        thread::sleep(Duration::from_millis(150));
        assert!((position(&media) - paused_at).abs() < 0.04);

        media.seek(2.0);
        assert_state(&media, gst::State::Paused);
        assert!((position(&media) - 2.0).abs() < 0.12);
    }

    #[test]
    #[ignore = "requires GStreamer playback plugins; enabled by the Nix check"]
    fn decodes_wav_and_h264_aac_mp4() {
        let wav = open_muted(&fixture("playback.wav"));
        assert_eq!(wav.playback.property::<i32>("n-audio"), 1);
        assert_eq!(wav.playback.property::<i32>("n-video"), 0);
        let duration = wav
            .playback
            .query_duration::<gst::ClockTime>()
            .unwrap()
            .seconds_f64();
        assert!((duration - 1.2).abs() < 0.05);

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("clip with # spaces.mp4");
        std::fs::copy(fixture("playback.mp4"), &path).unwrap();
        let mp4 = open_muted(&path);
        assert_eq!(mp4.playback.property::<i32>("n-audio"), 1);
        assert_eq!(mp4.playback.property::<i32>("n-video"), 1);
        assert_eq!(
            mp4.next_frame.lock().unwrap().as_ref().unwrap().image.size,
            [128, 96]
        );
    }
}
