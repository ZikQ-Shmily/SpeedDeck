#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/3] Packing Chrome/Edge direct extension & syncing static nodes..."
python3 scripts/pack_extension.py

echo "==> [2/3] Building shared Vue 3 frontend (Cloudflare Pages + Desktop UI)..."
npm --prefix frontend ci
npm --prefix frontend run build

echo "==> [3/3] Building Rust CLI (speeddeck)..."
cargo build --release --bin speeddeck

echo "==> Build complete!"
ls -lh target/release/speeddeck frontend/dist/extension/speeddeck-extension.zip
