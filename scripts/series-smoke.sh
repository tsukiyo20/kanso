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
await app.press("Next Book");
await app.wait(450);
await app.press("Start Reading");
await app.waitFor("第一章 没有地址的信");
await app.press("Aa");
await app.press("繁體");
await app.waitUntil(()=>app.texts().some(t=>t.includes("郵局的掛鐘")));
await app.press("As written");
await app.waitUntil(()=>app.texts().some(t=>t.includes("邮局的挂钟")));
await app.keyboard.press("Escape");
await app.press("Next Page");
await app.waitFor("第二章 钥匙");
await app.wait(200);
await app.press("Next Page");
await app.waitFor("Next volume");
await app.press("Reflect");
await app.type("text:Write your thoughts…","Lin -> Mei: a key");
await app.press("Ties");
await app.press("Save Note");
await app.wait(300);
await app.press("Next Page");
await app.waitFor("Next volume");
await app.press("Next volume");
await app.waitFor("第一章 守塔人");
await app.press("Contents");
await app.press("Story");
await app.waitFor("Mei");
await app.press("Mei");
await app.waitFor("Show all");
await app.waitFor("Lin -> Mei: a key");
