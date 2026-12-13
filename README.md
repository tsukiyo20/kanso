<div align="center">
  <img src="assets/icons/app/macos.png" width="128" height="128" alt="Kanso icon" />
  <h1>Kanso · 簡素</h1>
  <p>A quiet, pure-Rust reader for novels and comics — built with <a href="https://github.com/longbridge/nsh">NSH</a>.</p>
  <p>
    <a href="https://github.com/tsukiyo20/kanso/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License" /></a>
    <img src="https://img.shields.io/badge/rust-1.97%2B-orange.svg" alt="Rust 1.97+" />
    <img src="https://img.shields.io/badge/NSH-0.8-black.svg" alt="NSH 0.8" />
    <img src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20iOS%20%7C%20Android-lightgrey.svg" alt="Platforms" />
  </p>
  <p>
    <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
  </p>
</div>

---

**Kanso** (*簡素*) is simplicity pared back to what matters: paper, ink, and the book in front of you. Written in 100% safe Rust (`unsafe_code = "forbid"`) with zero JavaScript runtime, Kanso brings Apple-inspired native craft to local ebooks, comics, and open-protocol online catalogs.

**Back up your library before upgrading.** Opening a library upgrades SQLite to schema version 10. Earlier versions may refuse to reopen it. Existing positions are preserved, with books lacking explicit completion marks treated as in progress.

The [reading guide in Chinese](docs/reading-guide.zh-CN.md) covers sample stories, series, story notes, comic tools, offline script conversion and validation. See the [OpenCC notices](docs/licenses/opencc/THIRD_PARTY_NOTICES.md) for dictionary and library credits.

## Features

- **Unified Apple HIG & Liquid Glass Aesthetic**
  - Adaptive **Light**, **Dark**, and **System** appearances with pure Apple `systemBlue` accents, native translucent surfaces, and a quiet warm paper sheet (`#FAF9F5`) reserved for long-form reading.
  - Switch seamlessly between the **Cover Catalogue** (hero preview, reading note, responsive multi-row grid) and the **Physical Archive Shelf** (finite isometric book bank with step controls, scrubber, and cover-flight detail sheet).
  - Full-bleed hidden title bar on desktop, responsive icon-rail folding below `900pt`, and HIG-compliant app icons configured for macOS, Windows, Linux, iOS, Android (Adaptive & Material You monochrome), and Web.
- **Local Library & Formats**
  - Imports **TXT** (UTF-8, UTF-16, GB18030), **EPUB 2/3**, and **CBZ** comic archives in the background via the native file picker.
  - Persistent **SQLite** library, reading progress, and extracted cover cache — re-importing updates entries cleanly without duplicates.
  - Instant search (`⌘F`), library filters (All, Reading, Finished, Local, Online), sorting, and book management actions (Mark Finished, Reset Progress, Remove).
- **Paginated Novel Reader & Off-Thread Comic Reader**
  - **Novels**: Crisp pagination that preserves your reading offset across window resizes and reopens, bundled CJK serif face (`Noto Serif SC` GB 2312 subset), Apple Books–style `Aa` typography popover (font size, line spacing, paper tint), left-aligned chapter TOC, and distraction-free focus mode.
  - **Comics**: Off-main-thread CBZ decoding with next-spread prefetching, single-page / LTR & RTL double-page spread / vertical-strip modes, pinch/button zoom, and pan.
- **Neutral Online Sources (Discover)**
  - Native **OPDS 1.2 (Atom XML)** & **OPDS 2.0 (JSON)** browser with OpenSearch / RFC 6570 in-app search and one-click `.epub`/`.cbz`/`.txt` download into the local library.
  - Ships with verified public-domain presets (**Project Gutenberg**, **Ebooks libres et gratuits**, **The Anarchist Library**) and connects to self-hosted or authenticated OPDS servers (**Komga**, **Kavita**, **Calibre-Web**, **Standard Ebooks Patrons**).
  - Supports **Kanso Source Protocol v1** (`kanso-source-v1`) for user-configured external services, local **Basic Auth / Bearer Token / Custom Header** credentials, and `HTTP 401/403` `login_url` handoff to the system browser for manual sign-in & human verification.
- **Multilingual UI**
  - **English**, **简体中文**, and **繁體中文** — follows the system language or switches live in Settings without altering book text.

## Keyboard Shortcuts

| Scope | Shortcut | Action |
| :--- | :--- | :--- |
| **Library** | `⌘F` | Focus library search |
| **Library** | `V` / `⌘1` / `⌘2` | Switch between Cover Catalogue and Physical Shelf |
| **Library** | `←` / `→` | Select previous / next book |
| **Library** | `Return` / `⌘I` | Open book / Open Book Details sheet |
| **Library** | `⌘⇧D` | Open developer UI component gallery |
| **Reader** | `←` / `→` / `Space` | Turn page |
| **Reader** | `⌘←` / `⌘→` | Previous / next chapter |
| **Comic** | `+` / `−` | Zoom in / out |

## Getting Started

### Prerequisites

- **Rust** `1.97` or newer (see [rust-toolchain.toml](rust-toolchain.toml))
- **[NSH](https://github.com/longbridge/nsh)** `0.8` (`nsh` on `PATH`)

### Run & Develop

```bash
# Launch Kanso on the current desktop platform
nsh run

# Run via Cargo directly (macOS / Windows / Linux)
cargo run

# Run the full quality gate (formatting, engineering standards, Clippy, workspace tests, nsh check)
./scripts/check.sh

# Run workspace unit tests only
cargo test --workspace
```

### Package for Distribution

```bash
nsh package --target macos     # Signed/ad-hoc macOS .app with Apple HIG AppIcon.icns
nsh package --target windows   # Windows .exe + bundle
nsh package --target linux     # Linux AppImage / Flatpak / deb / rpm
nsh package --target ios       # iOS .ipa / .app
nsh package --target android   # Android APK / AAB with Adaptive Icon layers
```

If you replace the master icon at `assets/icon.png` (`1024×1024`), regenerate all platform-specific icon derivatives on macOS with:

```bash
swift scripts/generate-icons.swift
```

## Architecture & Workspace Layout

```text
.
├── src/                      NSH application shell, state store, screens & widgets
│   ├── lib.rs                Root `App` component
│   ├── state.rs              Private signal store, tracked reads & domain actions
│   ├── preferences.rs        Persisted language, appearance, view & reader typography
│   ├── source.rs             Network transport for OPDS & Kanso Source v1
│   ├── theme.rs              Adaptive palette & embedded brand assets
│   ├── screens/              library, reader, comic, settings, sources, gallery
│   ├── ui/                   Apple HIG shared controls, surfaces, tokens & icons
│   └── widgets/              Physical shelf, cover bindings & hero flight
├── crates/                   UI-agnostic Rust domain crates (zero NSH dependency)
│   ├── kanso-core/           Core domain models: Book, Library, Progress, Sort
│   ├── kanso-formats/        TXT, EPUB 2/3, and CBZ importers & image decoding
│   ├── kanso-sources/        OPDS 1.2/2.0, OpenSearch, auth & Kanso Source v1 parsers
│   └── kanso-store/          SQLite persistence, cover cache & offline chapter cache
├── assets/                   Bundled serif font subset, SVG icons & per-platform app icons
├── locales/app.yml           Translations (en, zh-CN, zh-Hant)
├── docs/                     Architecture, design system, engineering standards & protocols
├── scripts/                  Quality checks & platform icon generator
├── nsh.json                  NSH manifest (capabilities, window, per-platform icons)
└── theme.json                Adaptive Apple HIG color tokens
```

Further documentation:

- [Architecture Overview](docs/architecture.md)
- [Online Source Protocols (OPDS & Kanso v1)](docs/source-protocol.md)
- [Design System](docs/design-system.md)
- [Engineering Standards](docs/engineering-standards.md)
- [Roadmap](docs/roadmap.md)

## Compliance Notice

Kanso is a neutral local file and open-protocol (OPDS / Kanso Source v1) reading application. It does **not** ship site-specific scrapers, nor does it host, index, distribute, or endorse copyrighted third-party content. Users are solely responsible for ensuring that any external catalog, server, or source they configure complies with applicable laws and terms of service.

## License

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE) for details.

Kanso links [NSH](https://github.com/longbridge/nsh) (Apache-2.0, compatible with GPLv3) and bundles a GB 2312 subset of Noto Serif SC (see `assets/fonts/README.md`).
