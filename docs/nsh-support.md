# What Kanso needs from NSH

Kanso is built on [Native Shell](https://github.com/longbridge/nsh) 0.8. This page records
what NSH already gives us, what it does not, and which gaps belong in NSH at all — because
NSH's contribution guide draws that line sharply, and most of what an app wants is not
NSH's business.

## How NSH decides

From NSH's `CONTRIBUTING.md`:

- NSH is a GUI framework: native views, layout, text, input, animation, the reactive runtime
  and the toolchain. It is not an application platform.
- An app extends NSH in Rust: its own crate can export components and modules and call any
  platform API. What one app or a few apps need belongs there, or in an **nshm** — a Rust
  crate with `#[native_module]` that `nsh add` installs.
- A feature belongs in NSH only when an nshm cannot provide it (it needs the core, layout,
  rendering or a platform backend) **and** many apps need it **and** it works the same on
  every platform, with a measured cost.
- A new feature needs a maintainer's agreement on an issue first. One PR does one thing;
  PR titles are `<area>: <imperative sentence>`; public changes go under `## Public API`.
- Bug fixes, performance and completing existing components need no prior issue.

That test is what we apply below.

## What NSH already covers

| Kanso needs | NSH 0.8 |
|---|---|
| A Rust-only app, no JS runtime | `nsh.json` `"rust"` + `"root"`; `#[component]`, `#[native_module]` |
| Opening files | `pick_paths(OpenDialog::files().filter(..))` — native panels on macOS, Windows, Linux |
| Opening files from the OS | `nsh.json` `"fileTypes"` → `Application::on("openFiles")` |
| Drag and drop | `on_file_drop`, with local paths (bytes on the web) |
| Reading a file off the UI thread | `blocking(..)` → `JoinHandle`, awaited in `spawn` |
| Fetching pages and images | `fetch(HttpRequest)` with headers; the response carries status, headers and bytes, under `capabilities.network` |
| CJK line breaking and shaping | delegated to the platform engines (CoreText, DirectWrite, Pango, Android) |
| Justification, line height, tracking | `textAlign: "justify"`, `lineHeight`, `letterSpacing` |
| Measuring text for pagination | `onTextLayout` / `Text::on_text_layout` → line boxes |
| Selection and copy | `selectable`, `selectionMenu`, `selectedText` |
| Custom fonts | `import font from "./x.ttf"`, `registerFont`; `asset!()` in Rust |
| Comic pages decoded in memory | `ImageSrc::rgba(width, height, pixels)` |
| The 2.5D shelf | `perspective`, `rotateX`/`rotateY`, `skew`, `transformOrigin`, `backfaceVisibility` |
| Page-turn effects | `Shader` (WGSL), `Canvas` |
| Light and dark | `appearance: "system"`, adaptive colors |
| Persistence | `data_dir()` plus the app's own SQLite file |
| Packaging | `nsh package` for macOS, Windows and Linux |

Kanso's first three milestones need no change to NSH beyond the indent below, which
shipped in 0.8.

## The gaps

### 1. First-line indent (`text-indent`) — shipped in 0.8

Filed as [longbridge/nsh#3692](https://github.com/longbridge/nsh/issues/3692), implemented in
[longbridge/nsh#3774](https://github.com/longbridge/nsh/pull/3774) and merged on 2026-12-01
(squash `d9a613e4`); the tailwind recorder that has to know every style field followed in
[longbridge/nsh-compat#75](https://github.com/longbridge/nsh-compat/pull/75).

Chinese and Japanese novels indent every paragraph by two characters. The app could not do it
honestly: prefixing spaces pollutes copied text and search offsets, and breaks justification;
the offset belongs to the paragraph, inside the text engine. NSH now has `textIndent` (Rust:
`TextStyle::text_indent`, `TextOptions::indent`), applied to the first line after the text's
start and after every `\n`, on every engine. A value that is not positive is no indent on
every backend, as documented in NSH's `docs/dev/text.md`.

The change shipped in NSH 0.8.0, and Kanso asks for 0.8.0: the reader sets
`text_indent(px(36.0))` on the chapter text, two characters at the page's 18 pt type, so
every paragraph starts in without a character entering the text. Prefixing `　　` stays
rejected: it would corrupt every saved position.

### 2. Ruby (furigana) — later

Japanese books annotate characters with a reading above them. Ruby is core text work: a span
attribute, placement above the base run, and per-backend support (CoreText has native ruby,
Android has `RubySpan`, the web has `<ruby>`; DirectWrite and Pango would need it built). It
is not needed for Chinese novels or comics and would be a large cross-backend feature.

When Kanso reaches a Japanese typography milestone, we open an issue with the same four-point
case; until then it stays out.

### 3. Vertical writing (`writing-mode: vertical-rl`) — later, and a new direction

Setting a novel top-to-bottom and right-to-left is the strongest visual signature of a
Japanese book, and the reference reader implemented it by hand. In NSH it would need vertical
line progression, vertical glyph forms, selection and hit-testing in two directions, on every
backend — a new section of the documentation, which NSH says to question hardest. It is not in
Kanso's first milestones, and an issue is not worth opening until the reading experience
justifies the cost.

## What stays out of NSH

Per the guide, these belong to Kanso's crates, not to NSH:

- EPUB, CBZ and TXT parsing; OPDS 1.2/2.0 and Kanso Source Protocol v1 catalog parsers.
- The library file, the import pipeline and reading progress.
- Cover generation.
- The shelf's composition of transforms, shadows and shaders.

## If we propose a change

Follow the guide: one issue that answers the four points (can an app do it, do many apps need
it, does it work everywhere, what does it cost), wait for a maintainer, then one PR with a
`docs/dev` update, tests at the owning layer, screenshots for UI changes and a `## Public API`
section. Run `cargo test --workspace`, `cargo +nightly fmt --all` and `cargo clippy`.
