use std::{fs::File, io::Write};

use ashpd::desktop::print::{Orientation, PageSetup};
use image::{RgbImage, codecs::jpeg::JpegEncoder};

use crate::loaders::LoadResult;

pub fn open(view: &RgbImage, setup: &PageSetup) -> LoadResult<File> {
    let pdf = encode(view, setup)?;
    // Open a separate read-only descriptor before the temporary path is removed.
    let mut temporary = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    temporary
        .write_all(&pdf)
        .map_err(|error| error.to_string())?;
    File::open(temporary.path()).map_err(|error| error.to_string())
}

fn encode(view: &RgbImage, setup: &PageSetup) -> LoadResult<Vec<u8>> {
    let (width, height) = view.dimensions();
    if width == 0 || height == 0 {
        return Err("The CAD print view is empty.".into());
    }
    let points = |mm: f64| mm * 72.0 / 25.4;
    let dimension = |mm: Option<f64>, fallback| match mm {
        Some(mm) if mm.is_finite() && (10.0..=5000.0).contains(&mm) => points(mm),
        _ => fallback,
    };
    let mut page_w = dimension(setup.width, 612.0);
    let mut page_h = dimension(setup.height, 792.0);
    if matches!(
        setup.orientation,
        Some(Orientation::Landscape | Orientation::ReverseLandscape)
    ) {
        std::mem::swap(&mut page_w, &mut page_h);
    }
    let margin = |mm: Option<f64>, dim: f64| {
        mm.filter(|mm| mm.is_finite() && *mm >= 0.0)
            .map(points)
            .unwrap_or(36.0)
            .min(dim * 0.4)
    };
    let left = margin(setup.margin_left, page_w);
    let bottom = margin(setup.margin_bottom, page_h);
    let inner_w = page_w - left - margin(setup.margin_right, page_w);
    let inner_h = page_h - bottom - margin(setup.margin_top, page_h);
    let scale = (inner_w / f64::from(width)).min(inner_h / f64::from(height));
    let w = f64::from(width) * scale;
    let h = f64::from(height) * scale;
    let x = left + (inner_w - w) / 2.0;
    let y = bottom + (inner_h - h) / 2.0;

    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 93)
        .encode_image(view)
        .map_err(|error| format!("Could not encode the CAD image: {error}"))?;

    // A one-page PDF with one JPEG image XObject. All lengths and cross-
    // reference offsets are byte counts, including the binary image stream.
    let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let content = format!("q\n{w:.3} 0 0 {h:.3} {x:.3} {y:.3} cm\n/View Do\nQ\n");
    let mut offsets = Vec::new();
    for (i, (dict, stream)) in [
        ("<< /Type /Catalog /Pages 2 0 R >>".into(), None),
        ("<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(), None),
        (format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w:.3} {page_h:.3}] /Resources << /XObject << /View 4 0 R >> >> /Contents 5 0 R >>"), None),
        (format!("<< /Type /XObject /Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Width {width} /Height {height} /Length {} >>", jpeg.len()), Some(jpeg.as_slice())),
        (format!("<< /Length {} >>", content.len()), Some(content.as_bytes())),
    ]
    .into_iter()
    .enumerate()
    {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{dict}", i + 1).unwrap();
        if let Some(stream) = stream {
            pdf.extend_from_slice(b"stream\n");
            pdf.extend_from_slice(stream);
            pdf.extend_from_slice(b"\nendstream\n");
        }
        pdf.extend_from_slice(b"endobj\n");
    }
    let xref = pdf.len();
    writeln!(pdf, "xref\n0 6\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    Ok(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Poppler"]
    fn cad_print_page_renders_in_landscape_with_white_margins() {
        let source = RgbImage::from_pixel(100, 50, image::Rgb([25, 100, 210]));
        let setup = PageSetup::default()
            .width(210.0)
            .height(297.0)
            .orientation(Orientation::Landscape);
        let temporary = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(temporary.path(), encode(&source, &setup).unwrap()).unwrap();
        assert_eq!(crate::loaders::pdf_page_count(temporary.path()).unwrap(), 1);
        let rendered = crate::loaders::pdf_page(temporary.path(), 1).unwrap();
        assert!(rendered.width() > rendered.height());
        assert_eq!(rendered.pixels[0], eframe::egui::Color32::WHITE);
        let center =
            rendered.pixels[rendered.width() * (rendered.height() / 2) + rendered.width() / 2];
        assert!(center.b() > 200 && center.r() < 40, "{center:?}");
    }
}
