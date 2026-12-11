#!/usr/bin/env bash
# Writes apple/Generated (the Swift file, the FFI header and its module map) from what
# crates/notes-ios exports. Run it after every change to that crate's interface and commit
# the result: the app checks at its start that the two fit each other.
set -euo pipefail

cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
cargo build --locked --package notes-ios --lib
cargo run --locked --package notes-ios --features bindgen --bin uniffi-bindgen -- \
    generate --library "$target/debug/libnotes_ios.a" --language swift --out-dir apple/Generated
