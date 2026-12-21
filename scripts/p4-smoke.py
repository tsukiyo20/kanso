#!/usr/bin/env python3
"""Headless UI end-to-end smoke suite for P4 features:
- P4.1 EPUB rich text & footnote popover
- P4.2 Custom collections & batch selection mode
- P4.4 Guided comic panel view
- P4.6 Offline dictionary stats, vocabulary tab & Anki TSV export
- P4.8 Novel-comic cross-media #scene comparison popover
"""
import json
import os
import sqlite3
import struct
import subprocess
import tempfile
import zipfile
import zlib
from pathlib import Path


def png_chunk(name: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))


def two_panel_png(w: int = 160, h: int = 200) -> bytes:
    """Generates a grayscale PNG with two dark panels split by a white horizontal gutter."""
    header = struct.pack(">IIBBBBB", w, h, 8, 0, 0, 0, 0)
    white_row = bytes([0]) + bytes([255]) * w
    panel_row = bytes([0]) + bytes([255]) * 12 + bytes([30]) * (w - 24) + bytes([255]) * 12
    rows = white_row * 14 + panel_row * 72 + white_row * 28 + panel_row * 72 + white_row * 14
    return b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header) + png_chunk(b"IDAT", zlib.compress(rows)) + png_chunk(b"IEND", b"")


def write_sample_epub(path: Path) -> None:
    container_xml = """<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"""
    content_opf = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:uuid:kanso-p4-smoke</dc:identifier>
    <dc:title>Bridge Novel</dc:title>
    <dc:creator>Kanso Author</dc:creator>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
  </spine>
</package>"""
    ch1_xhtml = """<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <head><title>Chapter 1</title></head>
  <body>
    <h1>Chapter 1</h1>
    <p>They met beneath the <strong>silver bridge</strong><a epub:type="noteref" href="#fn1">[1]</a> as the train passed.</p>
    <aside id="fn1" epub:type="footnote"><p>Footnote explanation from the bridge.</p></aside>
  </body>
</html>"""
    with zipfile.ZipFile(path, "w") as zf:
        zf.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        zf.writestr("META-INF/container.xml", container_xml)
        zf.writestr("OEBPS/content.opf", content_opf)
        zf.writestr("OEBPS/ch1.xhtml", ch1_xhtml)


def write_sample_cbz(path: Path) -> None:
    page = two_panel_png()
    with zipfile.ZipFile(path, "w") as zf:
        zf.writestr("001.png", page)
        zf.writestr("002.png", page)


os.chdir(Path(__file__).resolve().parents[1])
Path(".nsh").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=".nsh") as temp:
    root = Path(temp)
    entry = root / "entry.tsx"
    entry.write_text('import { App } from "kanso/native"; import { mount } from "nsh"; mount(()=> <App/>);')

    def run(steps: str) -> None:
        env = dict(os.environ, KANSO_DATA_DIR=str(root.resolve()))
        nsh_bin = os.environ.get("NSH_BIN", "/Users/ecluna/.local/bin/nsh")
        subprocess.run([nsh_bin, "test", str(entry)], check=True, text=True, env=env, input=steps)

    # First boot creates schema v12 (skip onboarding for initial seed).
    env_seed = dict(os.environ, KANSO_DATA_DIR=str(root.resolve()), KANSO_SKIP_ONBOARDING="1")
    nsh_bin = os.environ.get("NSH_BIN", "/Users/ecluna/.local/bin/nsh")
    subprocess.run([nsh_bin, "test", str(entry)], check=True, text=True, env=env_seed,
                   input='await app.waitFor("Add five offline sample stories");')

    epub_path = (root / "Bridge Novel.epub").resolve()
    cbz_path = (root / "Bridge Comic.cbz").resolve()
    write_sample_epub(epub_path)
    write_sample_cbz(cbz_path)

    dict_dir = root / "dictionaries"
    dict_dir.mkdir(exist_ok=True)
    (dict_dir / "sample.tsv").write_text("桜\tさくら\tcherry blossom\n", encoding="utf-8")

    novel_id = f"local:{epub_path}"
    comic_id = f"local:{cbz_path}"
    with sqlite3.connect(root / "kanso.db") as db:
        db.execute("INSERT OR REPLACE INTO settings(key, value) VALUES ('language', 'en')")
        db.execute(
            "INSERT INTO books(id,title,author,format,source,chapter_count,added_at,series,series_index) VALUES (?,?,?,?,?,1,2,?,1)",
            (novel_id, "Bridge Novel", "Kanso Author", json.dumps("epub"), json.dumps({"kind": "local", "path": str(epub_path)}), "Bridge Series"),
        )
        db.execute(
            "INSERT INTO books(id,title,author,format,source,chapter_count,added_at,series,series_index) VALUES (?,?,?,?,?,1,1,?,2)",
            (comic_id, "Bridge Comic", "Kanso Author", json.dumps("cbz"), json.dumps({"kind": "local", "path": str(cbz_path)}), "Bridge Series"),
        )
        db.execute("INSERT INTO collections(id,name,created_at) VALUES ('col-fav','Favorites',10)")
        db.execute("INSERT INTO book_collections(collection_id,book_id) VALUES ('col-fav',?)", (novel_id,))
        db.execute(
            "INSERT INTO annotations(book_id,chapter,offset,end_offset,quote,note,color,created_at,updated_at) VALUES (?,0,0,12,'silver bridge','#scene bridge','yellow',10,10)",
            (novel_id,),
        )
        db.execute(
            "INSERT INTO annotations(book_id,chapter,offset,end_offset,quote,note,color,created_at,updated_at) VALUES (?,0,0,0,'Page 1','#scene bridge','blue',11,11)",
            (comic_id,),
        )
        db.execute(
            "INSERT INTO vocab(book_id,book_title,word,reading,meaning,context,created_at) VALUES (?,?,?,?,?,?,100)",
            (novel_id, "Bridge Novel", "桜", "さくら", "cherry blossom", "桜が咲く。",),
        )
    db.close()

    run("""
await app.setViewport(1280, 820);

// Full-screen first-launch onboarding wizard: Step 1 -> Step 2 (select Beta) -> Skip
await app.waitFor("Welcome to Kanso");
await app.press("Continue");
await app.waitFor("Updates & Library Folder");
await app.press("Beta");
await app.press("Skip");

await app.waitFor("Bridge Novel");
await app.waitFor("Favorites");

// P4.2 Batch selection mode
await app.press("Select");
await app.waitFor("Select All");
await app.press("Done >> nth=0");

// P4.6 Offline dictionary stats, Version 0.2.0, and Dual-Channel Updater in Settings
await app.press("Settings");
await app.waitFor("1 dictionaries · 1 entries loaded");
await app.waitFor("Version 0.2.1-beta.1");
await app.waitFor("Update Channel");
await app.press("Stable");
await app.waitFor("Check for Updates…");
await app.keyboard.press("Escape");

// P4.6 Vocabulary tab & Anki TSV export in Journal
await app.press("My excerpts");
await app.press("Vocabulary");
await app.waitFor("桜");
await app.press("Export Anki TSV");
await app.press("Cancel");

// P4.1 Footnote popover & P4.8 Cross-media Scene Comparison
await app.press("Start Reading");
await app.waitFor("Compare");
await app.press("Compare");
await app.waitFor("#scene bridge");
await app.press("Compare");

// Jump back to library and test P4.4 Guided Panel View on comic
await app.press("Library");
await app.waitFor("Bridge Comic");
await app.press("Bridge Comic");
await app.press("Start Reading");
await app.waitFor("Panels");
await app.press("Panels");
await app.keyboard.press("ArrowRight");
await app.wait(300);
""")

    anki_export = root / "exports" / "kanso-vocab-anki.tsv"
    assert anki_export.exists(), "Anki TSV export file was not created"
    tsv = anki_export.read_text(encoding="utf-8")
    assert "桜\tさくら\tcherry blossom" in tsv, f"unexpected Anki TSV: {tsv}"
    print("p4-smoke: ok")
