use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
};

use eframe::egui;
use glam::Vec3;
use image::ImageDecoder as _;

pub type LoadResult<T> = Result<T, String>;
pub type Mesh = Vec<[Vec3; 3]>;
const PICTURE_SIDE: u32 = 2400;

pub fn source_stamp(path: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::File::open(path).ok()?.metadata().ok()?;
    // ctime also detects replacement and in-place changes with restored mtime.
    Some(format!(
        "{} {} {} {} {}\n",
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.ctime(),
        meta.ctime_nsec()
    ))
}

pub fn read_bounded(path: &Path, limit: u64) -> LoadResult<Vec<u8>> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "This file exceeds the viewer's {} MiB limit.",
            limit / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

pub struct Job<T> {
    result: mpsc::Receiver<LoadResult<T>>,
    // Dropping a tab sends EOF to a helper that watches its stdin.
    _lifetime: Option<io::PipeWriter>,
}

impl<T: Send + 'static> Job<T> {
    pub fn spawn(
        ctx: &egui::Context,
        work: impl FnOnce() -> LoadResult<T> + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        Self {
            result: receiver,
            _lifetime: None,
        }
    }

    pub fn file(
        ctx: &egui::Context,
        watch: bool,
        work: impl FnOnce(Stdio) -> LoadResult<T> + Send + 'static,
    ) -> Self {
        if !watch {
            return Self::spawn(ctx, move || work(Stdio::null()));
        }
        let (reader, writer) = match io::pipe() {
            Ok(pipe) => pipe,
            Err(error) => return Self::spawn(ctx, move || Err(error.to_string())),
        };
        let mut job = Self::spawn(ctx, move || work(reader.into()));
        job._lifetime = Some(writer);
        job
    }

    #[cfg(test)]
    pub fn wait(&self) -> LoadResult<T> {
        self.result
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("file loader timed out or disconnected")
    }

    pub fn poll(&self) -> Option<LoadResult<T>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The loader stopped.".into())),
        }
    }
}

pub fn run(program: &str, options: &[&str], path: &Path) -> LoadResult<Vec<u8>> {
    run_with_stdin(program, options, path, Stdio::null())
}

pub fn run_with_stdin(
    program: &str,
    options: &[&str],
    path: &Path,
    stdin: Stdio,
) -> LoadResult<Vec<u8>> {
    let output = Command::new(program)
        .stdin(stdin)
        .env("LC_ALL", "C")
        .args(options)
        .arg(path)
        .output()
        .map_err(|error| format!("Could not run {program}: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail: String = detail.trim().chars().take(500).collect();
        Err(if detail.is_empty() {
            format!("{program} could not open this file.")
        } else {
            format!("{program}: {detail}")
        })
    }
}

pub fn pdf_page_count(path: &Path) -> LoadResult<usize> {
    let bytes = run("pdfinfo", &[], path)?;
    String::from_utf8_lossy(&bytes)
        .lines()
        .find_map(|line| line.strip_prefix("Pages:"))
        .and_then(|count| count.trim().parse::<usize>().ok())
        .filter(|&count| count > 0)
        .ok_or_else(|| "No readable pages were found in this PDF.".into())
}

fn render_pdf(path: &Path, page: usize, png: bool) -> LoadResult<Vec<u8>> {
    let page = page.to_string();
    let mut args = vec![
        "-f",
        &page,
        "-l",
        &page,
        "-scale-to",
        "1800",
        "-singlefile",
        "-cropbox",
    ];
    if png {
        args.push("-png");
    }
    run("pdftoppm", &args, path)
}

pub fn pdf_png(path: &Path, page: usize) -> LoadResult<Vec<u8>> {
    render_pdf(path, page, true)
}

pub fn pdf_page(path: &Path, page: usize) -> LoadResult<egui::ColorImage> {
    // PPM is Poppler's default: no reason to compress a display raster only
    // to immediately decompress it. The separate PNG export stays lossless.
    let bytes = render_pdf(path, page, false)?;
    let rgb = image::load_from_memory_with_format(&bytes, image::ImageFormat::Pnm)
        .map_err(|error| format!("Could not read the rendered PDF page: {error}"))?
        .into_rgb8();
    Ok(egui::ColorImage::from_rgb(
        [rgb.width() as usize, rgb.height() as usize],
        rgb.as_raw(),
    ))
}

pub fn embedded_image(
    bytes: &[u8],
    format: image::ImageFormat,
    side: u32,
) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::with_format(io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}

pub fn image(path: &Path) -> LoadResult<(egui::ColorImage, String)> {
    let mut reader = image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|error| format!("Could not open image: {error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader
        .into_decoder()
        .map_err(|error| format!("Could not open image decoder: {error}"))?;
    if decoder.total_bytes() > 192 * 1024 * 1024 {
        return Err("Decoded image would exceed the viewer's 192 MiB limit.".into());
    }
    let image = image::DynamicImage::from_decoder(decoder)
        .map_err(|error| format!("Could not decode image: {error}"))?;
    let (width, height) = (image.width(), image.height());
    let mut description = format!("{width} × {height} · still image");
    let image = if width.max(height) > PICTURE_SIDE {
        description.push_str(" · scaled for viewing");
        image.thumbnail(PICTURE_SIDE, PICTURE_SIDE)
    } else {
        image
    }
    .into_rgba8();
    Ok((
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        description,
    ))
}

pub fn svg(path: &Path) -> LoadResult<(egui::ColorImage, String)> {
    let image = render_svg(&read_bounded(path, 24 * 1024 * 1024)?)?;
    Ok((image, "SVG · local preview".into()))
}

pub struct DxfPreview {
    pub model: Option<(egui::ColorImage, Option<crate::dxf_measure::Geometry>)>,
    pub sheets: Vec<String>,
    pub stamp: String,
}

const DXF_CHANGED: &str = "The DXF changed. Reopen it before viewing another layout.";

pub fn dxf(path: &Path) -> LoadResult<DxfPreview> {
    let stamp = source_stamp(path).ok_or("Could not read the DXF.")?;
    // Older helpers and measurement failures must not block opening model space.
    let bytes = run("formatlas-dxf-svg", &["--preview"], path)
        .or_else(|_| run("formatlas-dxf-svg", &["--measure"], path))
        .or_else(|_| dxf_svg(path))?;
    let mut parts = bytes.splitn(3, |&b| b == 0);
    let svg = parts.next().unwrap();
    let metadata = parts.next().filter(|data| !data.is_empty());
    let sheets = match parts.next() {
        Some(names) => {
            serde_json::from_slice::<Vec<String>>(names).map_err(|_| "Invalid DXF sheet list.")?
        }
        None => Vec::new(),
    };
    let model = if svg.is_empty() && !sheets.is_empty() {
        None
    } else {
        match render_svg_with_dxf(svg, metadata) {
            Ok(preview) => Some(preview),
            Err(_) if metadata.is_some() => Some((render_svg(&dxf_svg(path)?)?, None)),
            Err(error) => return Err(error),
        }
    };
    if source_stamp(path).as_ref() != Some(&stamp) {
        return Err(DXF_CHANGED.into());
    }
    Ok(DxfPreview {
        model,
        sheets,
        stamp,
    })
}

pub fn dxf_sheet(path: &Path, name: &str, stamp: &str) -> LoadResult<egui::ColorImage> {
    if source_stamp(path).as_deref() != Some(stamp) {
        return Err(DXF_CHANGED.into());
    }
    let svg = run("formatlas-dxf-svg", &["--sheet", name], path)?;
    if source_stamp(path).as_deref() != Some(stamp) {
        return Err(DXF_CHANGED.into());
    }
    render_svg(&svg)
}

pub fn dxf_svg(path: &Path) -> LoadResult<Vec<u8>> {
    run("formatlas-dxf-svg", &[], path)
}

fn render_svg(bytes: &[u8]) -> LoadResult<egui::ColorImage> {
    Ok(render_svg_with_dxf(bytes, None)?.0)
}

fn render_svg_with_dxf(
    bytes: &[u8],
    metadata: Option<&[u8]>,
) -> LoadResult<(egui::ColorImage, Option<crate::dxf_measure::Geometry>)> {
    use resvg::{tiny_skia, usvg};
    let source = std::str::from_utf8(bytes).map_err(|_| "Only UTF-8 SVG is supported.")?;
    let mut options = usvg::Options::default();
    // A viewing session must not fetch document references from the network
    // or the filesystem. Only graphics present in the file are resolved.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    options.fontdb_mut().load_system_fonts();
    let tree = usvg::Tree::from_str(source, &options)
        .map_err(|error| format!("Could not render SVG: {error}"))?;
    let size = tree.size();
    let scale = PICTURE_SIDE as f32 / size.width().max(size.height());
    let width = (size.width() * scale)
        .round()
        .clamp(1.0, PICTURE_SIDE as f32) as u32;
    let height = (size.height() * scale)
        .round()
        .clamp(1.0, PICTURE_SIDE as f32) as u32;
    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or("Could not allocate the preview.")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let geometry = metadata.and_then(|rows| {
        crate::dxf_measure::Geometry::from_svg(&tree, rows, scale, [width, height])
    });
    Ok((
        egui::ColorImage::from_rgba_premultiplied([width as usize, height as usize], pixmap.data()),
        geometry,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_raster_formats_with_correct_dimensions() {
        let directory = tempfile::tempdir().unwrap();
        let samples = [
            ("png", image::ImageFormat::Png),
            ("jpg", image::ImageFormat::Jpeg),
            ("webp", image::ImageFormat::WebP),
            ("gif", image::ImageFormat::Gif),
            ("bmp", image::ImageFormat::Bmp),
            ("tiff", image::ImageFormat::Tiff),
            ("ico", image::ImageFormat::Ico),
        ];
        let sample = image::RgbImage::from_pixel(32, 24, image::Rgb([50, 100, 150]));
        for (extension, format) in samples {
            let path = directory.path().join(format!("sample.{extension}"));
            if format == image::ImageFormat::Ico {
                image::DynamicImage::ImageRgb8(sample.clone())
                    .into_rgba8()
                    .save_with_format(&path, format)
                    .unwrap();
            } else {
                sample.save_with_format(&path, format).unwrap();
            }
            let (decoded, description) = image(&path).unwrap();
            assert_eq!(decoded.size, [32, 24], "{format:?}");
            let pixel = decoded.pixels[0];
            assert!(
                pixel.r().abs_diff(50) < 6 && pixel.b().abs_diff(150) < 6,
                "{format:?}"
            );
            assert!(description.contains("32 × 24"));
        }
    }

    #[test]
    fn svg_draws_shapes_but_does_not_load_external_images() {
        let directory = tempfile::tempdir().unwrap();
        let external = directory.path().join("external.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
            .save(&external)
            .unwrap();
        let source = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30">
              <rect width="30" height="30" fill="#00ff00"/>
              <image href="{}" x="30" width="30" height="30"/>
            </svg>"##,
            external.display()
        );
        let image = render_svg(source.as_bytes()).unwrap();
        assert_eq!(image.size, [2400, 1200]);
        assert_eq!(image.pixels[10], egui::Color32::GREEN);
        assert_eq!(image.pixels[1800], egui::Color32::TRANSPARENT);
    }

    #[test]
    #[ignore = "requires the ezdxf helper on PATH"]
    fn renders_real_model_space_dxf() {
        let path = std::fs::canonicalize("tests/fixtures/drawing.dxf").unwrap();
        let source = std::fs::read(&path).unwrap();
        let (image, geometry) = dxf(&path).unwrap().model.unwrap();
        assert!(geometry.is_some());
        let export = dxf_svg(&path).unwrap();
        assert!(!export.contains(&0));
        assert!(!String::from_utf8_lossy(&export).contains("dxf-measure-"));
        assert_eq!(image, render_svg(&export).unwrap());
        let (unchanged, unavailable) = render_svg_with_dxf(&export, Some(b"1\n1 L 24")).unwrap();
        assert_eq!(image, unchanged);
        assert!(unavailable.is_none());
        assert!(
            image
                .pixels
                .iter()
                .filter(|pixel| **pixel == egui::Color32::WHITE)
                .count()
                > 150
        );
        assert!(
            image
                .pixels
                .iter()
                .filter(|pixel| **pixel == egui::Color32::BLACK)
                .count()
                > 150
        );
        assert_eq!(std::fs::read(&path).unwrap(), source);
    }

    #[test]
    #[ignore = "requires the ezdxf helper on PATH"]
    fn hidden_faces_and_frozen_blocks_do_not_change_dxf_preview_or_export() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("layers.dxf");
        // A block member on its own visible layer, not inherited layer 0.
        let base = include_str!("../tests/fixtures/dxf-measure.dxf")
            .replace("A1\n8\n0\n", "A1\n8\nDETAIL\n");
        let render = |entities: &str| {
            let source = base.replace("0\nENDSEC\n0\nEOF", &format!("{entities}0\nENDSEC\n0\nEOF"));
            std::fs::write(&path, &source).unwrap();
            let export = dxf_svg(&path).unwrap();
            let preview = run("formatlas-dxf-svg", &["--measure"], &path).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
            (export, preview)
        };
        let reference = render("");
        let insert = "0\nINSERT\n8\nfRoZeN\n2\nTEST_BLOCK\n10\n300\n20\n110\n";
        let face = "0\n3DFACE\n8\nOFF\n10\n100\n20\n10\n11\n101\n21\n10\n12\n101\n22\n11\n13\n100\n23\n11\n";
        assert_eq!(reference, render(&format!("{insert}{face}")));
        assert_ne!(reference, render(&insert.replace("fRoZeN", "0")));
        assert_ne!(reference, render(&face.replace("OFF", "0")));
    }

    #[test]
    #[ignore = "requires Poppler utilities on PATH"]
    fn opens_real_pdf_and_renders_each_page() {
        let path = std::fs::canonicalize("tests/fixtures/two-pages.pdf").unwrap();
        assert_eq!(pdf_page_count(&path).unwrap(), 2);
        let first = pdf_page(&path, 1).unwrap();
        let second = pdf_page(&path, 2).unwrap();
        assert_eq!(first.size, second.size);
        assert_eq!(first.size.iter().max(), Some(&1800));
        assert_ne!(first.pixels, second.pixels);
        let export = pdf_png(&path, 2).unwrap();
        let rgb = image::load_from_memory_with_format(&export, image::ImageFormat::Png)
            .unwrap()
            .into_rgb8();
        assert_eq!(
            rgb.dimensions(),
            (second.size[0] as u32, second.size[1] as u32)
        );
        assert!(
            rgb.pixels()
                .zip(&second.pixels)
                .all(
                    |(expected, actual)| expected.0 == [actual.r(), actual.g(), actual.b()]
                        && actual.a() == 255
                )
        );
        // A decoded image alone is not enough: both pages must contain content.
        for page in [first, second] {
            assert!(
                page.pixels
                    .iter()
                    .any(|pixel| *pixel != egui::Color32::WHITE)
            );
        }
    }
}
