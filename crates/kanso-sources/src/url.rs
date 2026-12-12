//! Minimal RFC 3986 relative URL resolution and percent-encoding.

/// Resolves `href` against `base` (handling absolute, scheme-relative,
/// root-relative and path-relative URLs).
pub fn resolve(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.is_empty() {
        return base.to_owned();
    }
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_owned();
    }
    let Some(scheme_end) = base.find("://") else {
        return href.to_owned();
    };
    let scheme = &base[..scheme_end];
    if href.starts_with("//") {
        return format!("{scheme}:{href}");
    }
    let after_scheme = &base[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let origin = &base[..scheme_end + 3 + authority_end];
    if href.starts_with('/') {
        return format!("{origin}{href}");
    }
    let path_part = &after_scheme[authority_end..];
    let path_only = path_part.split(['?', '#']).next().unwrap_or("/");
    let dir = match path_only.rfind('/') {
        Some(pos) => &path_only[..=pos],
        None => "/",
    };
    let combined = format!("{dir}{href}");
    format!("{origin}{}", normalize_path(&combined))
}

fn normalize_path(path: &str) -> String {
    let (path_only, suffix) = match path.find(['?', '#']) {
        Some(idx) => (&path[..idx], &path[idx..]),
        None => (path, ""),
    };
    let mut segments: Vec<&str> = Vec::new();
    let trailing_slash = path_only.ends_with('/');
    for seg in path_only.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let mut out = String::from("/");
    out.push_str(&segments.join("/"));
    if trailing_slash && !out.ends_with('/') {
        out.push('/');
    }
    out.push_str(suffix);
    out
}

/// Percent-encodes UTF-8 query text per RFC 3986 unreserved characters.
pub fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(hex_digit(byte >> 4));
            out.push(hex_digit(byte & 0x0f));
        }
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + nibble - 10) as char,
        _ => '0',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_root_links() {
        assert_eq!(
            resolve(
                "https://standardebooks.org/feeds/opds/all",
                "/ebooks/test.epub"
            ),
            "https://standardebooks.org/ebooks/test.epub"
        );
        assert_eq!(
            resolve("https://example.org/opds/root.xml", "fiction/all.xml"),
            "https://example.org/opds/fiction/all.xml"
        );
        assert_eq!(
            resolve("https://example.org/a/b/feed.xml", "../c/item.epub"),
            "https://example.org/a/c/item.epub"
        );
        assert_eq!(
            resolve(
                "http://127.0.0.1:25600/opds/v1.2/catalog",
                "http://cdn.example.com/1.cbz"
            ),
            "http://cdn.example.com/1.cbz"
        );
    }
}
