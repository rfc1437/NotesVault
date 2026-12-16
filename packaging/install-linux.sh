#!/bin/bash
# Install or update Notes Vault on this machine from the release build:
#
#   packaging/install-linux.sh
#
# `cargo build --release`, then the programs, the entry of the app launcher and the icon are
# copied below ~/.local by packaging/linux/install.sh, the same script the release archive
# carries. No archive is made. The build is the one release-linux.sh makes (same settings), so
# after packaging this compiles nothing.
#
# Optional environment:
#   PREFIX          install below this folder in place of ~/.local.
#   KEEP_SYMBOLS=1  leave the debug symbols in the executables (stripped by default).
set -euo pipefail
cd "$(dirname "$0")/.."

BINS=(notes-vault notes-vault-tui notes-vault-script notes-vault-web)
if [[ "${KEEP_SYMBOLS:-0}" == "1" ]]; then
    export CARGO_PROFILE_RELEASE_STRIP=none
else
    export CARGO_PROFILE_RELEASE_STRIP=symbols
fi
BUILD=(cargo build --release)
for b in "${BINS[@]}"; do BUILD+=(--bin "$b"); done
"${BUILD[@]}"

# where Cargo puts what it builds (CARGO_TARGET_DIR and its configuration move it)
OUT="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')/release"

# install.sh takes everything from the folder it is in
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
for b in "${BINS[@]}"; do cp "$OUT/$b" "$STAGE/"; done
cp packaging/linux/install.sh packaging/linux/NotesVault.desktop "$STAGE/"
cp packaging/AppIcon-512.png "$STAGE/notes-vault.png"
"$STAGE/install.sh"
