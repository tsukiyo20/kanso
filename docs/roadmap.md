# Roadmap

Milestones are ordered by what a reader needs next, not by what is most impressive.

## M0 — Skeleton (done)

- A Rust workspace and an NSH app mounted from `nsh.json`; GPL-3.0.
- TXT, EPUB and CBZ import on a background thread; a JSON library; the reader's shell.

## M1 — Reading a novel

Done:

- **Pagination**: the engine's lines are grouped into pages the window's height can hold,
  and the page survives a resize by keeping the reader's text offset.
- Progress restored to the page, not just the chapter.
- Keyboard: `←`/`→` pages, `⌘←`/`⌘→` chapters, space for the next page.
- A chapter list, with the current chapter in view.
- A wheel or trackpad flick turns the page, one page per gesture.
- A serif CJK book face, subset to GB 2312, shipped with its license.

Next:

- The two-character first-line indent, once the NSH release that carries `textIndent`
  is out (merged upstream; 0.7.2 predates it).

## M2 — The shelf (done)

- Covers extracted from EPUB and CBZ and cached; typographic covers otherwise.
- The 2.5D shelf: books in rows on boards, a slight turn, a book lifting toward the
  pointer, with NSH transforms and a shader light that follows the pointer.
- Search and sort; a continue-reading row, with the reader's progress in it.

## M3 — Comics (done)

- CBZ pages decoded off the main thread, cached, the next spread prefetched.
- Single page, spread and vertical-strip modes; zoom and pan.
- Right-to-left reading direction.

## M4 — Wenku8

- Fetch the book page and catalog with NSH's network stack; read chapters with the parsers
  already in `sukima-wenku8`.
- An offline cache and update checks.
- A `network` capability naming the site's hosts.

## M5 — Typography

- Ruby and vertical writing. Both need NSH text support; see `docs/nsh-support.md`.
