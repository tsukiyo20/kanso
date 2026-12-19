//! PDF documents rendered page-by-page with pure-Rust `hayro`.

use std::path::Path;
use std::sync::Arc;

use hayro::{InterpreterSettings, Pdf, RenderSettings};
use kanso_core::{Book, BookFormat, BookSource, Error, Result};

use crate::{Chapter, ChapterBody, CoverImage, DecodedPage, ImagePage, ImportedBook};

/// Maximum rendered edge in pixels when rasterizing a PDF page for reading.
const MAX_PAGE_EDGE: f32 = 2400.0;
/// Default Retina-crisp scale factor relative to PDF points (72 DPI -> 144 DPI).
const PAGE_SCALE: f32 = 2.0;

/// Imports a PDF as a page-based book; page 1 is rasterized as the cover.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let data = std::fs::read(path)?;
    let pdf = Pdf::new(Arc::new(data))
        .map_err(|_| Error::Corrupt(format!("{}: could not parse PDF", path.display())))?;
    let page_count = pdf.pages().len();
    if page_count == 0 {
        return Err(Error::Corrupt(format!(
            "{}: the PDF has no pages",
            path.display()
        )));
    }

    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Untitled".to_owned());

    let pages: Vec<ImagePage> = (0..page_count)
        .map(|index| ImagePage {
            entry: format!("pdf:{index}"),
            index,
        })
        .collect();

    let cover = pdf.pages().first().map(|first| {
        let (w, h) = first.render_dimensions();
        let scale = (720.0 / w.max(h).max(1.0)).clamp(0.5, 1.5);
        let pixmap = hayro::render(
            first,
            &InterpreterSettings::default(),
            &RenderSettings {
                x_scale: scale,
                y_scale: scale,
                ..Default::default()
            },
        );
        CoverImage {
            bytes: pixmap.take_png(),
            media_type: "image/png".to_owned(),
        }
    });

    let book = Book::new(
        "",
        title.clone(),
        BookFormat::Pdf,
        BookSource::Local {
            path: path.to_path_buf(),
        },
        now,
    );

    Ok(ImportedBook {
        book,
        chapters: vec![Chapter {
            title,
            body: ChapterBody::Images(pages),
            illustrations: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        }],
        cover,
    })
}

/// Renders one PDF page (`entry` = `"pdf:<index>"`) to RGBA pixels.
pub(crate) fn render_page(path: &Path, entry: &str) -> Result<DecodedPage> {
    let index = parse_entry(entry)?;
    let data = std::fs::read(path)?;
    let pdf = Pdf::new(Arc::new(data))
        .map_err(|_| Error::Corrupt(format!("{}: could not parse PDF", path.display())))?;
    let page = pdf
        .pages()
        .get(index)
        .ok_or_else(|| Error::Corrupt(format!("{} has no page {index}", path.display())))?;
    let (w, h) = page.render_dimensions();
    let max_dim = w.max(h).max(1.0);
    let scale = PAGE_SCALE.min(MAX_PAGE_EDGE / max_dim).max(0.5);
    let pixmap = hayro::render(
        page,
        &InterpreterSettings::default(),
        &RenderSettings {
            x_scale: scale,
            y_scale: scale,
            ..Default::default()
        },
    );
    Ok(DecodedPage {
        width: u32::from(pixmap.width()),
        height: u32::from(pixmap.height()),
        pixels: pixmap.take_u8(),
    })
}

/// Reads the pixel dimensions of the requested PDF pages without rasterizing.
pub(crate) fn page_sizes(path: &Path, entries: &[String]) -> Result<Vec<(u32, u32)>> {
    let data = std::fs::read(path)?;
    let pdf = Pdf::new(Arc::new(data))
        .map_err(|_| Error::Corrupt(format!("{}: could not parse PDF", path.display())))?;
    let pages = pdf.pages();
    let mut sizes = Vec::with_capacity(entries.len());
    for entry in entries {
        let index = parse_entry(entry)?;
        let page = pages
            .get(index)
            .ok_or_else(|| Error::Corrupt(format!("{} has no page {index}", path.display())))?;
        let (w, h) = page.render_dimensions();
        let max_dim = w.max(h).max(1.0);
        let scale = PAGE_SCALE.min(MAX_PAGE_EDGE / max_dim).max(0.5);
        sizes.push((
            (w * scale).round().max(1.0) as u32,
            (h * scale).round().max(1.0) as u32,
        ));
    }
    Ok(sizes)
}

fn parse_entry(entry: &str) -> Result<usize> {
    entry
        .strip_prefix("pdf:")
        .and_then(|n| n.parse::<usize>().ok())
        .ok_or_else(|| Error::Corrupt(format!("invalid PDF page entry: {entry}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal valid 1-page PDF (200 × 300 pt blank page).
    fn minimal_pdf() -> Vec<u8> {
        let mut out = Vec::new();
        let mut offsets = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");

        let objects: [&[u8]; 4] = [
            b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 4 0 R >>\nendobj\n",
            b"4 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n",
        ];
        for obj in objects {
            offsets.push(out.len());
            out.extend_from_slice(obj);
        }
        let xref_pos = out.len();
        out.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
                .as_bytes(),
        );
        out
    }

    #[test]
    fn imports_and_renders_minimal_pdf() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sample.pdf");
        std::fs::write(&path, minimal_pdf()).unwrap();

        let imported = crate::import(&path).unwrap();
        assert_eq!(imported.book.format, BookFormat::Pdf);
        assert_eq!(imported.chapters.len(), 1);
        assert!(imported.cover.is_some());

        let decoded = crate::page_image(&path, "pdf:0").unwrap();
        assert_eq!((decoded.width, decoded.height), (400, 600));
        assert_eq!(decoded.pixels.len(), 400 * 600 * 4);

        let sizes = crate::page_sizes(&path, &["pdf:0".to_owned()]).unwrap();
        assert_eq!(sizes, vec![(400, 600)]);
    }
}
