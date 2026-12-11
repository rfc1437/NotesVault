#!/usr/bin/env bash
# The pre-build script of the app (project.yml): the Rust static library for each of $ARCHS,
# joined into $DERIVED_FILE_DIR/rust/libnotes_ios.a.
set -euo pipefail

# (Xcode started from the Dock has no shell's PATH)
export PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/bin"
export CARGO_TARGET_DIR="$DERIVED_FILE_DIR/cargo"
# The C code (libgit2, OpenSSL) and Rust are built for the system the app is built for:
# Xcode's setting, and the project's (project.yml) where this runs without Xcode.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"
if [[ "$CONFIGURATION" == "Debug" ]]; then
    profile=debug
else
    profile=release
fi

libraries=()
for arch in $ARCHS; do
    if [[ "$arch" == "arm64" && "${LLVM_TARGET_TRIPLE_SUFFIX:-}" == "-simulator" ]]; then
        target=aarch64-apple-ios-sim
    elif [[ "$arch" == "arm64" ]]; then
        target=aarch64-apple-ios
    elif [[ "$arch" == "x86_64" ]]; then
        target=x86_64-apple-ios
    else
        echo "Unsupported ${PLATFORM_NAME:-Apple} architecture: $arch" >&2
        exit 1
    fi

    cargo_args=(--locked --target "$target" --package notes-ios --lib)
    if [[ "$profile" == "release" ]]; then
        cargo_args+=(--release)
    fi
    cargo build "${cargo_args[@]}"
    libraries+=("$CARGO_TARGET_DIR/$target/$profile/libnotes_ios.a")
done

mkdir -p "$DERIVED_FILE_DIR/rust"
lipo -create -output "$DERIVED_FILE_DIR/rust/libnotes_ios.a" "${libraries[@]}"
