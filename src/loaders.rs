use std::{path::Path, process::Command, sync::mpsc};

use eframe::egui;
use glam::Vec3;

pub type LoadResult<T> = Result<T, String>;
pub type Mesh = Vec<[Vec3; 3]>;
const TRIANGLE_LIMIT: usize = 60_000;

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

pub fn pdf_page(path: &Path, page: usize) -> LoadResult<egui::ColorImage> {
    let page = page.to_string();
    let bytes = run(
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
    )?;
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

fn parse_mesh(bytes: &[u8]) -> LoadResult<Mesh> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Invalid mesh output.")?;
    let mut lines = text.lines().skip_while(|line| *line != "formatlas-mesh-v1");
    lines.next().ok_or("The STEP reader returned no mesh.")?;
    let count = lines
        .next()
        .and_then(|line| line.parse::<usize>().ok())
        .filter(|count| (1..=TRIANGLE_LIMIT).contains(count))
        .ok_or("Invalid mesh size.")?;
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
        assert!(parse_mesh(b"formatlas-mesh-v1\n60001\n").is_err());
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
