//! EPUB: a ZIP of XHTML chapters and an OPF package that orders them.

use std::collections::HashMap;
use std::path::Path;

use kanso_core::{Book, BookFormat, BookSource, Error, Result};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use crate::{Chapter, ChapterBody, CoverImage, ImportedBook, rich, util};

/// The package document `META-INF/container.xml` points at.
const CONTAINER: &str = "META-INF/container.xml";

/// One file the package declares.
#[derive(Debug, Clone)]
struct Item {
    href: String,
    media_type: String,
}

/// The parts of the OPF Kanso reads.
#[derive(Debug, Default)]
struct Package {
    title: Option<String>,
    authors: Vec<String>,
    language: Option<String>,
    items: HashMap<String, Item>,
    /// Manifest ids in reading order.
    spine: Vec<String>,
    /// The manifest id of the cover, from EPUB 3's `cover-image` or EPUB 2's
    /// `<meta name="cover">`.
    cover: Option<String>,
}

/// Reads `path` as an EPUB.
pub(crate) fn import(path: &Path, now: i64) -> Result<ImportedBook> {
    let file = std::fs::File::open(path)?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| Error::Corrupt(format!("{}: {error}", path.display())))?;

    let container = read_entry(&mut archive, CONTAINER)?
        .ok_or_else(|| Error::Corrupt("the EPUB has no META-INF/container.xml".to_owned()))?;
    let opf_path = rootfile(&String::from_utf8_lossy(&container))
        .ok_or_else(|| Error::Corrupt("container.xml names no package".to_owned()))?;
    let opf = read_entry(&mut archive, &opf_path)?
        .ok_or_else(|| Error::Corrupt(format!("the EPUB has no {opf_path}")))?;
    let package = parse_package(&String::from_utf8_lossy(&opf))?;

    let base = opf_path
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory);
    let title = package
        .title
        .clone()
        .filter(|title| !title.trim().is_empty())
        .or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "Untitled".to_owned());

    let mut chapters = Vec::new();
    let mut external_defs: HashMap<String, HashMap<String, String>> = HashMap::new();
    for id in &package.spine {
        let Some(item) = package.items.get(id) else {
            continue;
        };
        let entry = resolve(base, &item.href);
        let Some(bytes) = read_entry(&mut archive, &entry)? else {
            log::warn!("epub: the spine names {entry}, which is not in the archive");
            continue;
        };
        let html = String::from_utf8_lossy(&bytes);
        let chapter_dir = entry
            .rsplit_once('/')
            .map_or("", |(directory, _)| directory);
        let parsed = rich::parse_xhtml(&html);
        let (body, styles, footnotes) = rich::resolve_footnotes(parsed, |file, frag| {
            let target = resolve(chapter_dir, file);
            let map = external_defs.entry(target.clone()).or_insert_with(|| {
                read_entry(&mut archive, &target)
                    .ok()
                    .flatten()
                    .map(|raw| rich::extract_id_definitions(&String::from_utf8_lossy(&raw)))
                    .unwrap_or_default()
            });
            map.get(frag).cloned()
        });
        let illustrations: Vec<String> = extract_image_srcs(&html)
            .into_iter()
            .map(|src| resolve(chapter_dir, &src))
            .filter(|resolved| crate::is_image_entry(resolved) && archive.by_name(resolved).is_ok())
            .collect();
        if body.trim().is_empty() && illustrations.is_empty() {
            continue;
        }
        let heading = util::first_element_text(&html, "h1")
            .or_else(|| util::first_element_text(&html, "h2"))
            .or_else(|| util::first_element_text(&html, "h3"))
            .or_else(|| {
                util::first_element_text(&html, "title").filter(|candidate| *candidate != title)
            });
        chapters.push(Chapter {
            title: heading.unwrap_or_else(|| format!("第 {} 章", chapters.len() + 1)),
            body: ChapterBody::Text(body),
            illustrations,
            styles,
            footnotes,
        });
    }
    if chapters.is_empty() {
        return Err(Error::Corrupt(
            "the EPUB's spine holds no readable text".to_owned(),
        ));
    }

    let mut book = Book::new(
        "",
        title,
        BookFormat::Epub,
        BookSource::Local {
            path: path.to_path_buf(),
        },
        now,
    );
    if !package.authors.is_empty() {
        book = book.with_author(package.authors.join(" / "));
    }
    if let Some(language) = package.language.clone() {
        book = book.with_language(language);
    }

    let cover = package.cover.as_ref().and_then(|id| {
        let item = package.items.get(id)?;
        let entry = resolve(base, &item.href);
        let bytes = read_entry(&mut archive, &entry).ok().flatten()?;
        Some(CoverImage {
            media_type: if item.media_type.is_empty() {
                crate::image_media_type(&item.href).to_owned()
            } else {
                item.media_type.clone()
            },
            bytes,
        })
    });

    Ok(ImportedBook {
        book,
        chapters,
        cover,
    })
}

/// Extracts image `src` / `href` / `xlink:href` references from `<img ...>`
/// and `<image ...>` elements in an EPUB XHTML chapter.
fn extract_image_srcs(html: &str) -> Vec<String> {
    let mut reader = Reader::from_str(html);
    reader.config_mut().check_end_names = false;
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                let local = element.local_name();
                let name = local.as_ref();
                let src = if name.eq_ignore_ascii_case("img") {
                    attribute(&element, "src")
                } else if name.eq_ignore_ascii_case("image") {
                    attribute(&element, "href").or_else(|| attribute(&element, "xlink:href"))
                } else {
                    None
                };
                if let Some(src) = src {
                    let trimmed = src.trim();
                    if !trimmed.is_empty()
                        && !trimmed.starts_with("data:")
                        && !trimmed.starts_with("http://")
                        && !trimmed.starts_with("https://")
                    {
                        let clean = trimmed.split('#').next().unwrap_or(trimmed);
                        let clean = clean.split('?').next().unwrap_or(clean);
                        let decoded = util::percent_decode(clean);
                        if !out.contains(&decoded) {
                            out.push(decoded);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// The package document's path, from `container.xml`.
fn rootfile(xml: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                if element.local_name().as_ref() == "rootfile"
                    && let Some(path) = attribute(&element, "full-path")
                {
                    return Some(path);
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Reads the OPF into the parts Kanso needs.
fn parse_package(xml: &str) -> Result<Package> {
    let mut package = Package::default();
    let mut reader = Reader::from_str(xml);
    let mut capturing: Option<Field> = None;
    let mut text = String::new();

    loop {
        let event = reader
            .read_event()
            .map_err(|error| Error::Corrupt(format!("the OPF is not XML: {error}")))?;
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name();
                match name.as_ref() {
                    "title" | "creator" | "language" => {
                        capturing = Field::of(name.as_ref());
                        text.clear();
                    }
                    "item" => {
                        let id = attribute(&element, "id");
                        let href = attribute(&element, "href");
                        if let (Some(id), Some(href)) = (id, href) {
                            let media_type = attribute(&element, "media-type").unwrap_or_default();
                            let properties = attribute(&element, "properties").unwrap_or_default();
                            if properties
                                .split_whitespace()
                                .any(|value| value == "cover-image")
                            {
                                package.cover = Some(id.clone());
                            }
                            package.items.insert(id, Item { href, media_type });
                        }
                    }
                    "itemref" => {
                        if let Some(idref) = attribute(&element, "idref") {
                            package.spine.push(idref);
                        }
                    }
                    "meta" => {
                        let name = attribute(&element, "name").unwrap_or_default();
                        if name.eq_ignore_ascii_case("cover")
                            && let Some(content) = attribute(&element, "content")
                        {
                            package.cover = Some(content);
                        }
                    }
                    _ => {}
                }
            }
            Event::Text(bytes) => {
                if capturing.is_some() {
                    text.push_str(bytes.as_ref());
                }
            }
            Event::End(_) => {
                if let Some(field) = capturing.take() {
                    let value = util::unescape_entities(text.trim()).trim().to_owned();
                    if !value.is_empty() {
                        match field {
                            Field::Title => {
                                if package.title.is_none() {
                                    package.title = Some(value);
                                }
                            }
                            Field::Creator => package.authors.push(value),
                            Field::Language => {
                                if package.language.is_none() {
                                    package.language = Some(value);
                                }
                            }
                        }
                    }
                    text.clear();
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(package)
}

/// A text element of the OPF Kanso reads.
#[derive(Debug, Clone, Copy)]
enum Field {
    Title,
    Creator,
    Language,
}

impl Field {
    fn of(name: &str) -> Option<Self> {
        match name {
            "title" => Some(Self::Title),
            "creator" => Some(Self::Creator),
            "language" => Some(Self::Language),
            _ => None,
        }
    }
}

/// The value of `name`'s attribute on `element`.
fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .map(|attribute| attribute.value.to_string())
}

/// Reads `name` from `archive`, answering `None` when the archive has no
/// such entry.
fn read_entry(archive: &mut ZipArchive<std::fs::File>, name: &str) -> Result<Option<Vec<u8>>> {
    use std::io::Read as _;

    if archive.by_name(name).is_err() {
        // Archives written on case-insensitive systems may spell the entry
        // differently from the package document.
        let actual = archive
            .file_names()
            .filter_map(Result::ok)
            .find(|candidate| candidate.eq_ignore_ascii_case(name))
            .map(|candidate| candidate.to_string());
        match actual {
            Some(actual) if actual != name => return read_entry(archive, &actual),
            _ => return Ok(None),
        }
    }
    let Ok(mut entry) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| Error::Corrupt(format!("{name}: {error}")))?;
    Ok(Some(bytes))
}

/// `href` relative to the package's directory.
fn resolve(base: &str, href: &str) -> String {
    let href = util::percent_decode(href);
    let href = href.split('#').next().unwrap_or(&href);
    let joined = if href.starts_with('/') || base.is_empty() {
        href.trim_start_matches('/').to_owned()
    } else {
        format!("{base}/{href}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hrefs_resolve_against_the_package() {
        assert_eq!(resolve("OEBPS", "text/ch1.xhtml"), "OEBPS/text/ch1.xhtml");
        assert_eq!(resolve("OEBPS", "../images/c.jpg"), "images/c.jpg");
        assert_eq!(resolve("", "ch1.xhtml"), "ch1.xhtml");
        assert_eq!(resolve("OEBPS", "ch1.xhtml#part2"), "OEBPS/ch1.xhtml");
        assert_eq!(resolve("OEBPS", "a%20b.xhtml"), "OEBPS/a b.xhtml");
    }

    #[test]
    fn package_parses() {
        let xml = r#"<?xml version="1.0"?>
            <package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/">
              <metadata>
                <dc:title>Test Book</dc:title>
                <dc:creator>Someone</dc:creator>
                <dc:language>ja</dc:language>
                <meta name="cover" content="cover"/>
              </metadata>
              <manifest>
                <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
                <item id="cover" href="cover.jpg" media-type="image/jpeg"/>
              </manifest>
              <spine><itemref idref="ch1"/></spine>
            </package>"#;
        let package = parse_package(xml).unwrap();
        assert_eq!(package.title.as_deref(), Some("Test Book"));
        assert_eq!(package.authors, ["Someone"]);
        assert_eq!(package.language.as_deref(), Some("ja"));
        assert_eq!(package.spine, ["ch1"]);
        assert_eq!(package.cover.as_deref(), Some("cover"));
        assert_eq!(package.items["ch1"].href, "ch1.xhtml");
    }

    #[test]
    fn container_points_at_the_package() {
        let xml = r#"<?xml version="1.0"?>
            <container xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
              <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
            </container>"#;
        assert_eq!(rootfile(xml).as_deref(), Some("OEBPS/content.opf"));
        assert_eq!(rootfile("<container/>"), None);
    }
}
