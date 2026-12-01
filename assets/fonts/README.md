# The book face

`SukimaSerifSC-Regular.woff2` is the face Sukima sets novels in: a Song-style
serif for Chinese prose, with Latin and punctuation to match.

## Where it came from

- **Source**: [Noto Serif SC Regular][noto], from `notofonts/noto-cjk`,
  `Serif/SubsetOTF/SC/NotoSerifSC-Regular.otf` (11,625,800 bytes), fetched on
  2026-12-02.
- **License**: the SIL Open Font License 1.1, in [`OFL.txt`](./OFL.txt).
  Copyright © 2017–2024 Adobe. Noto fonts specify no reserved font name, so
  the subset may be renamed.
- **Name of the subset**: `Sukima Serif SC` (PostScript `SukimaSerifSC-Regular`),
  so a full Noto Serif SC installed on the system is never mistaken for it.

## What the subset holds

The 6,763 hanzi of GB 2312 — the common characters of simplified Chinese — and
ASCII, Latin-1, general punctuation, CJK symbols and punctuation, and halfwidth
and fullwidth forms: 7,518 glyphs, 1.5 MB as WOFF2, against 11.6 MB of source.

A character the subset lacks is drawn by the system serif, the next family in
the reader's font list (`Sukima Serif SC, serif`). Rare names and dialects can
fall back that way; common prose does not.

## Rebuilding it

`scripts/subset-font.py` makes the file from the source, deterministically:
its character set and its renaming are in the script.

```sh
python3 -m venv /tmp/fontenv
/tmp/fontenv/bin/pip install fonttools brotli
/tmp/fontenv/bin/python scripts/subset-font.py NotoSerifSC-Regular.otf
```

[noto]: https://github.com/notofonts/noto-cjk/tree/main/Serif
