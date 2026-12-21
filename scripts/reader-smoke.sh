#!/usr/bin/env bash
# The TSX harness only mounts the native Rust component in NSH's test driver.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .nsh
KANSO_DATA_DIR="$(mktemp -d)"
export KANSO_DATA_DIR
export KANSO_SKIP_ONBOARDING=1
work="$(mktemp -d .nsh/reader-test.XXXXXX)"
trap 'rm -rf "$work" "$KANSO_DATA_DIR"' EXIT
cat > "$work/entry.tsx" <<'TS'
import { App } from "kanso/native";
import { mount } from "nsh";
mount(() => <App/>);
TS
nsh test "$work/entry.tsx" <<'TS'
await app.waitFor("Add five offline sample stories");
await app.press("Add five offline sample stories");
await app.waitFor("A Map of Quiet Places");
await app.wait(400);
await app.press("Start Reading");
await app.waitFor("Chapter 1 The Orchard");
await app.press("Aa");
await app.press("Vertical · right to left");
await app.waitUntil(() => app.texts().some(s=>s.startsWith("E\nv\ne")));
await app.press("Vertical · right to left");
await app.keyboard.press("Escape");
await app.waitUntil(() => app.texts().some(s=>s.startsWith("Every winter")));
await app.press("Next Page");
await app.waitFor("Chapter 2 Spring");
await app.wait(150);
await app.press("Next Page");
await app.waitFor("Finished");
await app.press("Reflect");
await app.waitFor("Cast");
await app.press("Cast");
await app.press("Save Note");
await app.wait(200);
await app.press("Contents");
await app.press("Story");
await app.waitFor("Cast");
TS
