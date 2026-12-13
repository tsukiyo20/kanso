#!/usr/bin/env bash
# Exercise a narrow AppKit window with native input and an isolated database.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .nsh
work="$(mktemp -d .nsh/macos-test.XXXXXX)"
trap 'rm -rf "$work"' EXIT
export KANSO_DATA_DIR="$PWD/$work"
cat > "$work/entry.tsx" <<'TS'
import { ReaderSurface } from "kanso/native";
import { mount } from "nsh";
mount(() => <ReaderSurface/>);
TS
nsh test --target macos "$work/entry.tsx" <<'TS'
const pick = (...labels) => labels.find(label => app.texts().includes(label));
await app.waitUntil(()=>app.texts().some(s=>s.includes("5 本")||s.includes("five offline")));
await app.press(pick("Add five offline sample stories","加入 5 本原创短篇，体验实体书架","加入 5 本原創短篇，體驗實體書架"));
await app.waitFor("A Map of Quiet Places");
await app.wait(1200);
await app.press(pick("Start Reading","开始阅读","開始閱讀"));
await app.waitFor("Chapter 1 The Orchard");
await app.wait(600);
await app.press("Aa");
await app.waitUntil(()=>!!pick("Default font","默认字体","預設字型"));
TS
