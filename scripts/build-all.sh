#!/usr/bin/env bash
# Full static build: Rust -> WASM, then the Vite app. Output: web/dist/
set -euo pipefail
cd "$(dirname "$0")/.."
./scripts/build-wasm.sh
cd web
npm ci
npm run build
