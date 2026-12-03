#!/usr/bin/env bash
# The local definition of done. See docs/engineering-standards.md.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
python3 scripts/check-standards.py
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
if command -v nsh >/dev/null 2>&1; then
  nsh check
  nsh test
else
  echo "check: nsh not on PATH; the native UI checks were skipped" >&2
fi
