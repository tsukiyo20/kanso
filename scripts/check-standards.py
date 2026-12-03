#!/usr/bin/env python3
"""Enforce Sukima's mechanical engineering standards.

The rules are normative in docs/engineering-standards.md. This script checks
the ones that can be read from source; compiler privacy and tests check the
rest.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src"
COLOR_ALLOWED = {
    SRC / "theme.rs",
    SRC / "ui" / "tokens.rs",
    SRC / "widgets" / "cover.rs",
    SRC / "ui" / "preview.rs",
}
COLOR_LITERAL = re.compile(r"\b(?:rgb|rgba)\(0x|Color::[A-Za-z]")

errors: list[str] = []


def fail(path: Path, line: int | None, message: str) -> None:
    where = path.relative_to(ROOT)
    errors.append(f"{where}:{line}: {message}" if line else f"{where}: {message}")


def sources() -> list[Path]:
    return sorted(SRC.rglob("*.rs"))


def check_store() -> None:
    path = SRC / "state.rs"
    text = path.read_text()
    match = re.search(r"pub struct AppState \{(.*?)\n\}", text, re.S)
    if not match:
        fail(path, None, "AppState is missing")
        return
    first = text[: match.start()].count("\n") + 1
    for number, line in enumerate(match.group(1).splitlines(), start=1):
        if re.match(r"\s*pub\s+", line):
            fail(path, first + number, "AppState fields must stay private")
    for number, line in enumerate(text.splitlines(), start=1):
        if re.match(r"\s*pub fn .*->.*(?:Signal|Memo)<", line):
            fail(path, number, "AppState reads must return values, not reactive handles")


def check_layers() -> None:
    for path in sorted((SRC / "screens").rglob("*.rs")) + [SRC / "lib.rs"]:
        text = path.read_text()
        for number, line in enumerate(text.splitlines(), start=1):
            if "nsh_base::" in line:
                fail(path, number, "screens compose src/ui, not nsh/base")
    for path in sorted((SRC / "ui").rglob("*.rs")):
        text = path.read_text()
        for number, line in enumerate(text.splitlines(), start=1):
            if "crate::screens" in line or "crate::state" in line:
                fail(path, number, "the UI layer must not depend on a screen or the store")
    for path in sorted((SRC / "widgets").rglob("*.rs")):
        text = path.read_text()
        for number, line in enumerate(text.splitlines(), start=1):
            if "nsh_base::button" in line or "nsh_base::menu" in line or "nsh_base::dialog" in line:
                fail(path, number, "shared controls belong in src/ui")


def check_colors() -> None:
    for path in sources():
        if path in COLOR_ALLOWED:
            continue
        text = path.read_text()
        for number, line in enumerate(text.splitlines(), start=1):
            if COLOR_LITERAL.search(line):
                fail(path, number, "raw color outside the documented allowlist")


def check_window_minimum() -> None:
    manifest = json.loads((ROOT / "nsh.json").read_text())
    minimum = manifest.get("window", {}).get("minSize", {})
    if minimum.get("width") != 760 or minimum.get("height") != 560:
        fail(ROOT / "nsh.json", None, "the declared window minimum must stay 760 × 560")
    if manifest.get("window", {}).get("titleBar", {}).get("style") != "hidden":
        fail(ROOT / "nsh.json", None, "the app owns the title bar; keep the system one hidden")


def main() -> int:
    check_store()
    check_layers()
    check_colors()
    check_window_minimum()
    if errors:
        print("standards: failed", file=sys.stderr)
        for error in errors:
            print(f"  {error}", file=sys.stderr)
        return 1
    print("standards: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
