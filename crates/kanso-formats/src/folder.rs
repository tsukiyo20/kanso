//! Local image-folder comics: one directory per chapter, pages sorted naturally.

use std::collections::BTreeMap;
use std::path::Path;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};

use crate::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook, natural};

/// Imports a directory of comic images. Subdirectories with images become
/// separate chapters; loose images in the root become a single chapter.
pub(crate) fn import(root: &Path, now: i64) -> Result<ImportedBook> {
    let title = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Untitled".to_owned());

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    collect_images(root, root, &mut groups)?;

    if groups.is_empty() {
        return Err(Error::Corrupt(format!(
            "{} contains no comic images",
            root.display()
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
        let bytes = std::fs::read(root.join(&first.entry)).ok()?;
        Some(CoverImage {
            media_type: crate::image_media_type(&first.entry).to_owned(),
            bytes,
        })
    });

    let book = Book::new(
        "",
        title,
        BookFormat::Folder,
        BookSource::Local {
            path: root.to_path_buf(),
        },
        now,
    );

    Ok(ImportedBook {
        book,
        chapters,
        cover,
    })
}

fn collect_images(
    root: &Path,
    dir: &Path,
    groups: &mut BTreeMap<String, Vec<String>>,
) -> Result<()> {
    let entries = std::fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_images(root, &path, groups)?;
        } else if file_type.is_file() && crate::is_image_entry(&name) {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let parent = rel
                .parent()
                .map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            groups.entry(parent).or_default().push(rel_str);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn write_png(path: &Path, w: u32, h: u32) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([20, 40, 80, 255]));
        let mut bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn imports_subdirectories_as_naturally_sorted_chapters() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("My Comic");
        write_png(&root.join("ch2/10.png"), 4, 5);
        write_png(&root.join("ch2/2.png"), 3, 4);
        write_png(&root.join("ch1/1.png"), 2, 3);

        let imported = crate::import(&root).unwrap();
        assert_eq!(imported.book.format, BookFormat::Folder);
        assert_eq!(imported.book.title, "My Comic");
        assert_eq!(imported.chapters.len(), 2);
        assert_eq!(imported.chapters[0].title, "ch1");
        assert_eq!(imported.chapters[1].title, "ch2");
        assert!(imported.cover.is_some());

        let ChapterBody::Images(pages) = &imported.chapters[1].body else {
            panic!("expected comic pages");
        };
        assert_eq!(pages[0].entry, "ch2/2.png");
        assert_eq!(pages[1].entry, "ch2/10.png");

        let decoded = crate::page_image(&root, &pages[0].entry).unwrap();
        assert_eq!((decoded.width, decoded.height), (3, 4));
        let sizes =
            crate::page_sizes(&root, &[pages[0].entry.clone(), pages[1].entry.clone()]).unwrap();
        assert_eq!(sizes, vec![(3, 4), (4, 5)]);
    }
}
