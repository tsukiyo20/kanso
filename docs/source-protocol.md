# Online Source Protocols

Kanso is a neutral local and open-protocol reader. It does **not** ship site-specific
scrapers or host third-party content. Instead, `crates/kanso-sources` implements two
vendor-neutral protocols so users can connect public-domain catalogs, self-hosted
libraries, or external companion services of their choice.

## 1. OPDS 1.2 & OPDS 2.0 (Recommended)

Kanso natively parses:

- **OPDS 1.2** (Atom XML, `application/atom+xml`) including OpenSearch
  (`application/opensearchdescription+xml`) templates for in-app search.
- **OPDS 2.0** (`application/opds+json`) including templated `search` links,
  `navigation` collections, and `publications` with `.epub`, `.cbz`, or `.txt`
  acquisition links.

Works out of the box with:

- Public-domain libraries: **Standard Ebooks**, **Project Gutenberg**, **Internet Archive**
  (shipped as built-in presets).
- Self-hosted novel & comic servers: **Komga**, **Kavita**, **Calibre-Web**, **LANraragi**.

Books downloaded from OPDS feeds are stored under `${dataDir}/downloads/` and imported
as ordinary local library entries (`BookSource::Local`).

## 2. Kanso Source Protocol v1 (`kanso-source-v1`)

For chapter-streamed serials or custom external connectors, any HTTP server (local
`http://127.0.0.1:<port>` or remote, written in any language) can expose four read-only
JSON endpoints:

### `GET {base}/manifest.json`

Used by Kanso when adding a custom source URL to auto-detect the protocol.

```json
{
  "version": 1,
  "name": "My External Source",
  "description": "Optional short description"
}
```

### `GET {base}/browse` and `GET {base}/search?q={query}`

Returns a list of streamable books.

```json
{
  "title": "Search Results",
  "books": [
    {
      "id": "book-42",
      "title": "Sample Title",
      "author": "Author Name",
      "summary": "Optional summary",
      "cover_url": "/covers/42.jpg",
      "book_url": "/books/book-42"
    }
  ],
  "next_url": null
}
```

### `GET {base}/books/{id}`

Returns metadata and the ordered chapter list.

```json
{
  "id": "book-42",
  "title": "Sample Title",
  "author": "Author Name",
  "cover_url": "/covers/42.jpg",
  "catalog_url": "/books/book-42",
  "chapters": [
    { "title": "Chapter 1", "url": "/chapters/42/1" },
    { "title": "Chapter 2", "url": "/chapters/42/2" }
  ]
}
```

### `GET {base}/chapter?url={encoded_chapter_url}` (or direct relative chapter path)

Returns either plain-text paragraphs (`\n\n` separated) or an ordered list of image URLs
for illustration/comic chapters.

```json
{
  "text": "First paragraph.\n\nSecond paragraph.",
  "images": []
}
```

Kanso caches fetched catalogs, chapter text, and illustrations in SQLite and local disk
so every chapter read remains available offline.

## Content & Compliance Notice

Kanso is a general-purpose reading application and protocol client. The project does not
host, index, distribute, or endorse copyrighted third-party content. Users are solely
responsible for ensuring that any external catalog, server, or source they connect to
complies with applicable laws and terms of service.
