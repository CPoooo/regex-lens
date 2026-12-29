#!/bin/sh
# Compiles the engine to web/lens.wasm. Serve web/ with any static file server.
set -eu
cd "$(dirname "$0")/.."
cargo build --quiet --profile web --target wasm32-unknown-unknown -p regex-lens-wasm
cp target/wasm32-unknown-unknown/web/regex_lens_wasm.wasm web/lens.wasm
wc -c web/lens.wasm
