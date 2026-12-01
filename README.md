# Sukima

A quiet reader for novels and comics: the books on your disk, and the serials you
follow online.

*Sukima* is the space between things — between two books on a shelf, between
two panels, between the pages of a day. Light comes through it.

## Status

Early. The shelf — covers, search, sort, a continue-reading band — the importers, a
paginated reader with a chapter list, and a comic reader are in place. The Wenku8 source
comes next.

What works today:

- `nsh run` opens the shelf.
- **Import** reads TXT (UTF-8, UTF-16, GB18030), EPUB 2/3 and CBZ from the system's
  file dialog, in the background.
- The library is saved as JSON under the app's data directory, and a book that is
  imported again replaces its entry instead of duplicating it.
- The reader sets a chapter as pages: `←`/`→`, space or a trackpad flick turn pages,
  `⌘←`/`⌘→` turn chapters, and the page you stopped on is remembered through reopens
  and resizes.
- A chapter list beside the page, with the chapter in front in view and a press to jump.
- Covers come out of EPUBs and CBZs and are kept beside the library; a shelf of books
  set on boards, turned a little, lifting under the pointer, lit by a shader light.
- Search by title or author (`⌘F`), three orders, and a continue-reading band with the
  page you left off on.
- Comics: one page, a spread (left to right or right to left) or a vertical strip;
  pages decoded off the main thread with the next spread ready; zoom with `+`/`−` or a
  pinch, pan by dragging or with two fingers.
- Novels are set in a serif CJK face that ships with the app (a GB 2312 subset of Noto
  Serif SC; see `assets/fonts/README.md`).

Not there yet: the Wenku8 source, the two-character first-line indent (merged into NSH,
waiting for a release), vertical text and ruby.

## Requirements

- [NSH](https://nsh.dev) 0.7 (`nsh` on `PATH`)
- Rust 1.97 or newer

```sh
nsh run          # the app on this machine's desktop
nsh test         # the root component, headless
cargo test --workspace
```

`cargo run` also works on macOS, Windows and Linux; it builds the same root against
the platform crate directly.

## Layout

```text
.
├── src/                  the app (NSH root component, screens, widgets)
│   ├── lib.rs            `App`, mounted by nsh and by main.rs
│   ├── state.rs          the shelf and the open book, as signals
│   ├── theme.rs          the palette
│   ├── screens/          library, reader
│   └── widgets/          book card, buttons
├── crates/
│   ├── sukima-core/      the domain: Book, Library, progress
│   ├── sukima-formats/   TXT, EPUB and CBZ importers
│   ├── sukima-store/     the library on disk
│   └── sukima-wenku8/    Wenku8 URLs and page parsers
├── docs/                 architecture, roadmap, what Sukima asks of NSH
├── nsh.json              the NSH app: name, id, window, file types
└── theme.json            design tokens
```

The crates under `crates/` do not depend on NSH; the reader's UI is the only layer
that knows about windows and text layout. See [docs/architecture.md](docs/architecture.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

Sukima links [NSH](https://github.com/longbridge/nsh), which is Apache-2.0 and
compatible with the GPLv3.
