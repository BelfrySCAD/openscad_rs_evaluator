#!/bin/sh
# Builds build-wasm/wasm/openscad_evaluator.{js,wasm} and the CLI. Needs the Rust target wasm32-wasip1:
#   rustup target add wasm32-wasip1
set -e
cd "$(dirname "$0")/.."
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=symbols
# An 8 MB stack, as native programs have.
export CARGO_TARGET_WASM32_WASIP1_RUSTFLAGS="-C link-arg=-zstack-size=8388608"
cargo build --release -p openscad_rs_evaluator_wasm -p openscad_rs_evaluator_cli --target wasm32-wasip1
mkdir -p build-wasm/wasm
cp target/wasm32-wasip1/release/openscad_rs_evaluator_wasm.wasm build-wasm/wasm/openscad_evaluator.wasm
cp wasm/api.js build-wasm/wasm/openscad_evaluator.js
