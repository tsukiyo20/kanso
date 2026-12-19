//! CB7 (7z) comic book archives, decoded in pure Rust via `sevenz-rust2`.

use std::collections::BTreeMap;
use std::path::Path;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};
use sevenz_rust2::{ArchiveReader, Password};

use crate::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook, natural};

/// Imports a `.cb7` / `.7z` archive of comic images.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let mut reader = ArchiveReader::open(path, Password::empty())
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;

    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Untitled".to_owned());

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in &reader.archive().files {
        if entry.is_directory() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        if !crate::is_image_entry(&name) {
            continue;
        }
        let dir = name
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .to_owned();
        groups.entry(dir).or_default().push(entry.name().to_owned());
    }

    if groups.is_empty() {
        return Err(Error::Corrupt(format!(
            "{} contains no comic images",
            path.display()
        )));
    }

    let mut dirs: Vec<(String, Vec<String>)> = groups.into_iter().collect();
    dirs.sort_by(|a, b| natural::natural_cmp(&a.0, &b.0));

    let mut chapters = Vec::with_capacity(dirs.len());
    for (dir, mut entries) in dirs {
        entries.sort_by(|a, b| natural::natural_cmp(a, b));
        let pages: Vec<ImagePage> = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| ImagePage { entry, index })
            .collect();
        let chapter_title = if dir.is_empty() {
            title.clone()
        } else {
            dir.rsplit_once('/')
                .map_or(dir.as_str(), |(_, last)| last)
                .to_owned()
        };
        chapters.push(Chapter {
            title: chapter_title,
            body: ChapterBody::Images(pages),
            illustrations: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        });
    }

    let cover = chapters.first().and_then(|chapter| {
        let ChapterBody::Images(pages) = &chapter.body else {
            return None;
        };
        let first = pages.first()?;
        let bytes = reader.read_file(&first.entry).ok()?;
        Some(CoverImage {
            media_type: crate::image_media_type(&first.entry).to_owned(),
            bytes,
        })
    });

    let book = Book::new(
        "",
        title,
        BookFormat::Cb7,
        BookSource::Local {
            path: path.to_path_buf(),
        },
        now,
    );

    Ok(ImportedBook {
        book,
        chapters,
        cover,
    })
}

/// Reads the encoded image bytes of `entry` from a 7z archive.
pub(crate) fn page_bytes(path: &Path, entry: &str) -> Result<Vec<u8>> {
    let mut reader = ArchiveReader::open(path, Password::empty())
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;
    reader
        .read_file(entry)
        .map_err(|error| Error::Corrupt(format!("{} ({entry}): {error}", path.display())))
}

/// Reads the image dimensions of every requested `entry` in a 7z archive.
pub(crate) fn page_sizes(path: &Path, entries: &[String]) -> Result<Vec<(u32, u32)>> {
    let mut reader = ArchiveReader::open(path, Password::empty())
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;
    let mut sizes = Vec::with_capacity(entries.len());
    for entry in entries {
        let bytes = reader
            .read_file(entry)
            .map_err(|error| Error::Corrupt(format!("{} ({entry}): {error}", path.display())))?;
        sizes.push(crate::image_dimensions(&bytes)?);
    }
    Ok(sizes)
}
