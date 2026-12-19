//! CBZ: a ZIP of page images, one directory per chapter.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};
use zip::ZipArchive;

use crate::natural::natural_cmp;
use crate::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook};

/// Reads `path` as a comic book archive.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;

    let mut entries: Vec<String> = archive
        .file_names()
        .filter_map(Result::ok)
        .map(|name| name.to_string())
        .filter(|name| crate::is_image_entry(name))
        .collect();
    entries.sort_by(|a, b| natural_cmp(a, b));
    if entries.is_empty() {
        return Err(Error::Corrupt(
            "the archive holds no page images".to_owned(),
        ));
    }

    let title = path.file_stem().map_or_else(
        || "Untitled".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );

    // Entries directly in the archive are one chapter; entries in
    // directories are one chapter per directory, in name order.
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for entry in entries {
        let directory = entry
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory);
        match groups.last_mut() {
            Some((name, pages)) if name == directory => pages.push(entry),
            _ => groups.push((directory.to_owned(), vec![entry])),
        }
    }
    groups.sort_by(|a, b| natural_cmp(&a.0, &b.0));

    let mut chapters = Vec::new();
    for (directory, pages) in groups {
        let images = pages
            .into_iter()
            .enumerate()
            .map(|(index, entry)| ImagePage { entry, index })
            .collect();
        let chapter_title = if directory.is_empty() {
            title.clone()
        } else {
            directory
                .rsplit_once('/')
                .map_or(directory.as_str(), |(_, last)| last)
                .to_owned()
        };
        chapters.push(Chapter {
            title: chapter_title,
            body: ChapterBody::Images(images),
            illustrations: Vec::new(),
            styles: Vec::new(),
            footnotes: Vec::new(),
        });
    }

    let cover = first_page(&mut archive, &chapters).and_then(|(entry, media_type)| {
        read_entry(&mut archive, &entry)
            .ok()
            .flatten()
            .map(|bytes| CoverImage {
                bytes,
                media_type: media_type.to_owned(),
            })
    });

    Ok(ImportedBook {
        book: Book::new(
            "",
            title,
            BookFormat::Cbz,
            BookSource::Local {
                path: path.to_path_buf(),
            },
            now,
        ),
        chapters,
        cover,
    })
}

/// The first page of the first chapter, and its media type.
fn first_page(
    archive: &mut ZipArchive<File>,
    chapters: &[Chapter],
) -> Option<(String, &'static str)> {
    let page = chapters.first().and_then(|chapter| match &chapter.body {
        ChapterBody::Images(pages) => pages.first(),
        ChapterBody::Text(_) => None,
    })?;
    let media_type = crate::image_media_type(&page.entry);
    let _ = archive;
    Some((page.entry.clone(), media_type))
}

/// Reads `name` from `archive`, answering `None` when it is not there.
fn read_entry(archive: &mut ZipArchive<File>, name: &str) -> Result<Option<Vec<u8>>> {
    let Ok(mut entry) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| Error::Corrupt(format!("{name}: {error}")))?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn archive(entries: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let mut file = tempfile::Builder::new().suffix(".cbz").tempfile().unwrap();
        {
            let mut writer = zip::ZipWriter::new(file.as_file_mut());
            for (name, bytes) in entries {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap();
        }
        file
    }

    #[test]
    fn pages_of_one_directory_form_a_chapter() {
        let file = archive(&[
            ("page10.jpg", b"ten"),
            ("page2.jpg", b"two"),
            ("notes.txt", b"not a page"),
        ]);
        let imported = import(file.path(), 1).unwrap();
        assert_eq!(imported.chapters.len(), 1);
        match &imported.chapters[0].body {
            ChapterBody::Images(pages) => {
                let names: Vec<&str> = pages.iter().map(|page| page.entry.as_str()).collect();
                assert_eq!(names, ["page2.jpg", "page10.jpg"]);
            }
            other => panic!("expected images, got {other:?}"),
        }
        assert_eq!(imported.cover.unwrap().media_type, "image/jpeg");
    }

    #[test]
    fn directories_become_chapters_in_name_order() {
        let file = archive(&[
            ("vol10/01.jpg", b"a"),
            ("vol2/01.jpg", b"b"),
            ("vol2/02.jpg", b"c"),
        ]);
        let imported = import(file.path(), 1).unwrap();
        let titles: Vec<&str> = imported
            .chapters
            .iter()
            .map(|chapter| chapter.title.as_str())
            .collect();
        assert_eq!(titles, ["vol2", "vol10"]);
        match &imported.chapters[0].body {
            ChapterBody::Images(pages) => assert_eq!(pages.len(), 2),
            other => panic!("expected images, got {other:?}"),
        }
    }

    #[test]
    fn a_comic_with_no_pages_is_refused() {
        let file = archive(&[("readme.txt", b"nothing here")]);
        assert!(matches!(import(file.path(), 1), Err(Error::Corrupt(_))));
    }
}
