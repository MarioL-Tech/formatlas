use std::{io::Read, path::Path, process::Command, sync::mpsc};

use eframe::egui;
use glam::Vec3;
use image::ImageDecoder as _;

pub type LoadResult<T> = Result<T, String>;
pub type Mesh = Vec<[Vec3; 3]>;
const STEP_TRIANGLE_LIMIT: usize = 300_000;
const PICTURE_SIDE: u32 = 2400;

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

pub struct Job<T>(mpsc::Receiver<LoadResult<T>>);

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
        Self(receiver)
    }

    pub fn poll(&self) -> Option<LoadResult<T>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("The loader stopped.".into())),
        }
    }
}

fn run(program: &str, options: &[&str], path: &Path) -> LoadResult<Vec<u8>> {
    let output = Command::new(program)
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

pub fn pdf_png(path: &Path, page: usize) -> LoadResult<Vec<u8>> {
    let page = page.to_string();
    run(
        "pdftoppm",
        &[
            "-f",
            &page,
            "-l",
            &page,
            "-scale-to",
            "1800",
            "-png",
            "-singlefile",
        ],
        path,
    )
}

pub fn pdf_page(path: &Path, page: usize) -> LoadResult<egui::ColorImage> {
    let bytes = pdf_png(path, page)?;
    let rgba = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|error| format!("Could not read the rendered PDF page: {error}"))?
        .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

pub fn step_mesh(path: &Path) -> LoadResult<Mesh> {
    parse_mesh(&run("formatlas-step-mesh", &[], path)?)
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

pub fn dxf(path: &Path) -> LoadResult<(egui::ColorImage, String)> {
    let svg = dxf_svg(path)?;
    Ok((render_svg(&svg)?, "DXF · model space".into()))
}

pub fn dxf_svg(path: &Path) -> LoadResult<Vec<u8>> {
    run("formatlas-dxf-svg", &[], path)
}

fn render_svg(bytes: &[u8]) -> LoadResult<egui::ColorImage> {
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
    Ok(egui::ColorImage::from_rgba_premultiplied(
        [width as usize, height as usize],
        pixmap.data(),
    ))
}

fn parse_mesh(bytes: &[u8]) -> LoadResult<Mesh> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid mesh output.")?;
    let mut lines = text.lines().skip_while(|line| *line != "formatlas-mesh-v1");
    lines.next().ok_or("The STEP reader returned no mesh.")?;
    let count = lines
        .next()
        .and_then(|line| line.parse::<usize>().ok())
        .filter(|&count| count > 0)
        .ok_or("Invalid mesh size.")?;
    if count > STEP_TRIANGLE_LIMIT {
        return Err(format!(
            "This STEP model exceeds the viewer's {STEP_TRIANGLE_LIMIT}-triangle limit."
        ));
    }
    let mut mesh = Vec::with_capacity(count);
    for line in lines {
        let mut values = line.split_whitespace();
        let mut coordinate = || {
            values
                .next()
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|value| value.is_finite())
                .ok_or("Invalid mesh coordinate.")
        };
        let mut triangle = [Vec3::ZERO; 3];
        for point in &mut triangle {
            *point = Vec3::new(coordinate()?, coordinate()?, coordinate()?);
        }
        if values.next().is_some() || mesh.len() == count {
            return Err("Unexpected mesh data.".into());
        }
        mesh.push(triangle);
    }
    if mesh.len() != count {
        return Err("Incomplete mesh data.".into());
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_parser_checks_triangle_count_and_coordinates() {
        let mesh = parse_mesh(b"formatlas-mesh-v1\n1\n0 0 0 1 0 0 0 1 0\n").unwrap();
        assert_eq!(mesh, vec![[Vec3::ZERO, Vec3::X, Vec3::Y]]);
        assert!(parse_mesh(b"formatlas-mesh-v1\n2\n0 0 0 1 0 0 0 1 0\n").is_err());
        assert!(parse_mesh(b"formatlas-mesh-v1\n1\n0 0 NaN 1 0 0 0 1 0\n").is_err());
    }

    #[test]
    fn step_mesh_parser_accepts_the_limit_and_rejects_larger_meshes() {
        let mut mesh = format!("formatlas-mesh-v1\n{STEP_TRIANGLE_LIMIT}\n").into_bytes();
        mesh.extend_from_slice(&b"0 0 0 1 0 0 0 1 0\n".repeat(STEP_TRIANGLE_LIMIT));
        assert_eq!(parse_mesh(&mesh).unwrap().len(), STEP_TRIANGLE_LIMIT);

        let oversized = format!("formatlas-mesh-v1\n{}\n", STEP_TRIANGLE_LIMIT + 1);
        assert_eq!(
            parse_mesh(oversized.as_bytes()).unwrap_err(),
            format!("This STEP model exceeds the viewer's {STEP_TRIANGLE_LIMIT}-triangle limit.")
        );
    }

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
        let (image, label) = dxf(&path).unwrap();
        assert_eq!(label, "DXF · model space");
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
    #[ignore = "requires Poppler utilities on PATH"]
    fn opens_real_pdf_and_renders_each_page() {
        let path = std::fs::canonicalize("tests/fixtures/two-pages.pdf").unwrap();
        assert_eq!(pdf_page_count(&path).unwrap(), 2);
        let first = pdf_page(&path, 1).unwrap();
        let second = pdf_page(&path, 2).unwrap();
        assert_eq!(first.size, second.size);
        assert_eq!(first.size.iter().max(), Some(&1800));
        assert_ne!(first.pixels, second.pixels);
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
