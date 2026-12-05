#!/usr/bin/env bash
# Compile the Rust engine to WebAssembly and generate JS glue into web/src/wasm/.
# Requires: rustup target wasm32-unknown-unknown, wasm-bindgen-cli 0.2.130.
set -euo pipefail
cd "$(dirname "$0")/../engine"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
cargo build --release --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir ../web/src/wasm --out-name hetman \
  target/wasm32-unknown-unknown/release/hetman_engine.wasm
ls -l ../web/src/wasm
