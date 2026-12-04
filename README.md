# Sukima

A quiet reader for novels and comics: the books on your disk, and the serials you
follow online.

*Sukima* is the space between things — between two books on a shelf, between
two panels, between the pages of a day. Light comes through it.

## Status

Early. The library — a cover catalogue and a physical shelf, search, sort, and a detail
sheet — the importers, a paginated reader with a chapter list, a comic reader, and the
first pass of the Wenku8 source are in place. The component and token rules are in
[the design system](docs/design-system.md); the store boundary, geometry rules and
quality gates are in [engineering standards](docs/engineering-standards.md).

What works today:

- `nsh run` opens the library, with the catalogue in front.
- **Import** reads TXT (UTF-8, UTF-16, GB18030), EPUB 2/3 and CBZ from the system's
  file dialog, in the background.
- The library is a SQLite database under the app's data directory, and a book that
  is imported again replaces its entry instead of duplicating it.
- The reader sets a chapter as pages: `←`/`→`, space or a trackpad flick turn pages,
  `⌘←`/`⌘→` turn chapters, and the page you stopped on is remembered through reopens
  and resizes.
- A chapter list beside the page, with the chapter in front in view and a press to jump.
- Covers come out of EPUBs and CBZs and are kept beside the library; a book without art
  gets a typographic binding. The library has two views: a **catalogue** (one large
  cover, the reading note and a flat cover index) and a **physical archive shelf** (a
  packed infinite bank of paper volumes: every volume keeps its printed cover plate,
  its spine is printed from the same cover under milk, and the centred volume pulls
  out at full colour while the queue recedes under paper; the bank wraps without a
  blank edge). **Covers** is the default; the
  segmented switch in the collection bar, `V`, or `⌘1`/`⌘2` changes the view without
  losing the selected book, search, sort or filter. The shelf moves with a horizontal
  drag or wheel; arrows and a press on any volume centre it too. Pressing the centre
  volume opens its details, with its cover flying from the shelf to the sheet. A wide
  window puts the note beside the bank, as the reference archive does.
- A quiet left rail filters the library by all, reading, finished, local or Wenku8
  books; search by title or author (`⌘F`, then Return), and a small sort menu of
  three orders.
- Below 900 points the window folds to an icon rail; the catalogue becomes a 3-column
  cover grid, the shelf keeps its packed bank, and the page scrolls rather than
  clipping. **⌘I** opens the selected book's details, with a scrim, a focus trap and a
  keyboard-only close.
- The system title bar is hidden: the rail and page reach the window edge, the app
  reserves the native controls' room, and the top strip drags the window. `⌘⇧D` opens
  the developer UI gallery for reviewing the shared controls.
- **English, 简体中文 and 繁體中文**, following the system or chosen in Settings; every
  label and error the reader sees is translated. The app remembers the choice.
- **Light, dark or system appearance**, chosen in the same sheet and applied at once;
  every surface adapts.
- Comics: one page, a spread (left to right or right to left) or a vertical strip;
  pages decoded off the main thread with the next spread ready; zoom with `+`/`−` or a
  pinch, pan by dragging or with two fingers.
- Novels are set in a serif CJK face that ships with the app (a GB 2312 subset of Noto
  Serif SC; see `assets/fonts/README.md`), with every paragraph indented two characters.
- **Wenku8**: add a book by its page address or number. The book page and catalog are
  fetched over NSH's network stack, the cover is cached on the shelf, and the catalog and
  every chapter read are kept in SQLite. **Download all** fills the missing chapters for
  offline reading; **Check** refreshes a cached catalog, keeping chapter text for URLs the
  site still lists. Illustration chapters are downloaded image by image into
  `illustrations/` and shown as a vertical gallery. Parsing lives in `sukima-wenku8`; the
  app's `src/source.rs` is the transport.

Not there yet: Wenku8 login and the official TXT package, vertical text and ruby.

## Requirements

- [NSH](https://nsh.dev) 0.8 (`nsh` on `PATH`)
- Rust 1.97 or newer

```sh
nsh run             # the app on this machine's desktop
nsh test            # the root component, headless
cargo test --workspace
./scripts/check.sh  # format, standards, clippy, tests and nsh checks
```

`cargo run` also works on macOS, Windows and Linux; it builds the same root against
the platform crate directly.

## Layout

```text
.
├── src/                  the app (NSH root component, screens, widgets)
│   ├── lib.rs            `App`, mounted by nsh and by main.rs
│   ├── state.rs          the store: private signals, reads and actions
│   ├── preferences.rs    language and appearance, remembered in SQLite
│   ├── source.rs         Wenku8 over NSH's network stack
│   ├── theme.rs          the adaptive palette
│   ├── screens/          library, reader, settings
│   ├── ui/               styled controls, tokens, icons, title bar, preview
│   └── widgets/          the shelf and cover illustrations
├── crates/
│   ├── sukima-core/      the domain: Book, Library, progress
│   ├── sukima-formats/   TXT, EPUB and CBZ importers
│   ├── sukima-store/     the SQLite library and source cache
│   └── sukima-wenku8/    Wenku8 URLs, page decoding and parsers
├── locales/app.yml       every string, in English, 简体中文 and 繁體中文
├── docs/                 architecture, roadmap, what Sukima asks of NSH
├── nsh.json              the NSH app: name, id, window, file types
└── theme.json            design tokens
```

The crates under `crates/` do not depend on NSH; the reader's UI is the only layer
that knows about windows and text layout. See [docs/architecture.md](docs/architecture.md),
[docs/design-system.md](docs/design-system.md) and
[docs/engineering-standards.md](docs/engineering-standards.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

Sukima links [NSH](https://github.com/longbridge/nsh), which is Apache-2.0 and
compatible with the GPLv3.
