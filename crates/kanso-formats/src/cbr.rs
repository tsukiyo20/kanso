//! Compliant CBR (RAR4/RAR5) support via external desktop CLI tools
//! (`bsdtar`, `7z`, `7zz`, or `unrar`) invoked as isolated subprocesses so
//! Kanso remains 100% safe Rust and GPL-3.0-or-later compliant without linking
//! proprietary RAR C++ code.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};

use crate::{Chapter, ChapterBody, CoverImage, ImagePage, ImportedBook, natural};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RarTool {
    SevenZip(&'static str),
    Bsdtar,
    Unrar,
}

fn detect_tool() -> Option<RarTool> {
    for bin in ["7zz", "7z"] {
        if Command::new(bin).arg("--help").output().is_ok() {
            return Some(RarTool::SevenZip(bin));
        }
    }
    if Command::new("bsdtar").arg("--version").output().is_ok() {
        return Some(RarTool::Bsdtar);
    }
    if Command::new("unrar").output().is_ok() {
        return Some(RarTool::Unrar);
    }
    None
}

fn list_entries(path: &Path) -> Result<Vec<String>> {
    let tool = detect_tool().ok_or_else(|| {
        Error::Unsupported(
            "CBR (RAR) requires `7z`, `bsdtar`, or `unrar` on PATH; please install one or convert the archive to CBZ/CB7".to_owned(),
        )
    })?;
    match tool {
        RarTool::Bsdtar => {
            let output = Command::new("bsdtar").arg("-tf").arg(path).output()?;
            if !output.status.success() {
                return Err(Error::Corrupt(format!(
                    "{}: bsdtar could not read RAR archive",
                    path.display()
                )));
            }
            Ok(String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(ToOwned::to_owned)
                .collect())
        }
        RarTool::SevenZip(bin) => {
            let output = Command::new(bin)
                .args(["l", "-slt", "-ba"])
                .arg(path)
                .output()?;
            if !output.status.success() {
                return Err(Error::Corrupt(format!(
                    "{}: {bin} could not read RAR archive",
                    path.display()
                )));
            }
            let mut entries = Vec::new();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if let Some(rest) = line.strip_prefix("Path = ") {
                    let trimmed = rest.trim();
                    if !trimmed.is_empty() {
                        entries.push(trimmed.to_owned());
                    }
                }
            }
            Ok(entries)
        }
        RarTool::Unrar => {
            let output = Command::new("unrar").args(["lb"]).arg(path).output()?;
            if !output.status.success() {
                return Err(Error::Corrupt(format!(
                    "{}: unrar could not read RAR archive",
                    path.display()
                )));
            }
            Ok(String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(ToOwned::to_owned)
                .collect())
        }
    }
}

/// Reads the bytes of one `entry` from a RAR archive using the available CLI tool.
pub(crate) fn page_bytes(path: &Path, entry: &str) -> Result<Vec<u8>> {
    let tool = detect_tool().ok_or_else(|| {
        Error::Unsupported("CBR (RAR) requires `7z`, `bsdtar`, or `unrar` on PATH".to_owned())
    })?;
    let output = match tool {
        RarTool::Bsdtar => Command::new("bsdtar")
            .arg("-xOf")
            .arg(path)
            .arg(entry)
            .output()?,
        RarTool::SevenZip(bin) => Command::new(bin)
            .args(["x", "-so", "-bd"])
            .arg(path)
            .arg(entry)
            .output()?,
        RarTool::Unrar => Command::new("unrar")
            .args(["p", "-inul"])
            .arg(path)
            .arg(entry)
            .output()?,
    };
    if !output.status.success() || output.stdout.is_empty() {
        return Err(Error::Corrupt(format!(
            "{}: could not extract {entry}",
            path.display()
        )));
    }
    Ok(output.stdout)
}

/// Reads image dimensions of requested CBR entries.
pub(crate) fn page_sizes(path: &Path, entries: &[String]) -> Result<Vec<(u32, u32)>> {
    let mut sizes = Vec::with_capacity(entries.len());
    for entry in entries {
        let bytes = page_bytes(path, entry)?;
        sizes.push(crate::image_dimensions(&bytes)?);
    }
    Ok(sizes)
}

/// Imports a native RAR4/RAR5 `.cbr` archive.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let raw_entries = list_entries(path)?;
    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Untitled".to_owned());

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in raw_entries {
        let normalized = entry.replace('\\', "/");
        if normalized.ends_with('/') || !crate::is_image_entry(&normalized) {
            continue;
        }
        let dir = normalized
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .to_owned();
        groups.entry(dir).or_default().push(entry);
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
        let bytes = page_bytes(path, &first.entry).ok()?;
        Some(CoverImage {
            media_type: crate::image_media_type(&first.entry).to_owned(),
            bytes,
        })
    });

    let book = Book::new(
        "",
        title,
        BookFormat::Cbr,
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
