#!/usr/bin/env python3
"""Verify a synthetic portrait / landscape / portrait CBZ in an isolated library."""
import json
import os
import sqlite3
import struct
import subprocess
import tempfile
import zipfile
import zlib
from pathlib import Path


def block(name, data):
    return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))


def fixture(w, h):
    header = struct.pack(">IIBBBBB", w, h, 8, 0, 0, 0, 0)
    edge = bytes([0]) + bytes([255]) * w
    row = bytes([0]) + bytes([255]) * 12 + bytes([95]) * (w - 24) + bytes([255]) * 12
    data = zlib.compress(edge * 12 + row * (h - 24) + edge * 12)
    return b"\x89PNG\r\n\x1a\n" + block(b"IHDR", header) + block(b"IDAT", data) + block(b"IEND", b"")


os.chdir(Path(__file__).resolve().parents[1])
Path(".nsh").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=".nsh") as temp:
    root = Path(temp)
    entry = root / "entry.tsx"
    entry.write_text('import { App } from "kanso/native"; import { mount } from "nsh"; mount(()=> <App/>);')

    def run(steps):
        subprocess.run(["nsh", "test", str(entry)], check=True, text=True,
                       env=dict(os.environ, KANSO_DATA_DIR=str(root.resolve()), KANSO_SKIP_ONBOARDING="1"), input=steps)

    run('await app.waitFor("Add five offline sample stories");')
    book = (root / "Five pages.cbz").resolve()
    with zipfile.ZipFile(book, "w") as archive:
        for index in range(5):
            archive.writestr(f"{index}.png", fixture(180, 120) if index == 2 else fixture(120, 180))
    original = book.read_bytes()
    with sqlite3.connect(root / "kanso.db") as db:
        db.execute("INSERT INTO books(id,title,format,source,chapter_count,added_at) VALUES (?,?,?,?,1,1)",
                   ("local:" + str(book), book.stem, json.dumps("cbz"),
                    json.dumps(dict(kind="local", path=str(book)))))
    db.close()
    run("""
await app.waitFor("Five pages");
await app.press("Start Reading");
await app.waitFor("1 / 5");
await app.press("Spread");
await app.waitFor("1–2 / 5");
await app.press("Solo cover");
await app.waitFor("1 / 5");
await app.press("Solo cover");
await app.waitFor("1–2 / 5");
await app.press("Trim");
await app.press("Ink boost");
await app.waitFor("1–2 / 5");
await app.keyboard.press("ArrowRight");
await app.waitFor("3 / 5");
await app.keyboard.press("ArrowRight");
await app.waitFor("4–5 / 5");
await app.keyboard.press("ArrowLeft");
await app.waitFor("3 / 5");
await app.press("Strip");
await app.wait(400);
await app.press("Trim");
await app.press("Single");
await app.waitFor("3 / 5");
""")
    assert book.read_bytes() == original
