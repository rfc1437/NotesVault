#!/bin/bash
# Build the Linux release: dist/NotesVault-<version>-linux-<arch>.tar.gz
#
#   packaging/release-linux.sh
#
# The archive holds a single top-level folder NotesVault-<version>-linux-<arch>/ with:
#
#   notes-vault          the program (the window)
#   notes-vault-tui      the same app in the terminal
#   notes-vault-script   runs the scripts of a vault for both; they start it from the folder
#                        they are in
#   notes-vault-web      drives the browser Ladybird or Obscura for the agent's web tools,
#                        started the same way (the browser is the user's to install)
#   NotesVault.desktop   the entry of the app launcher
#   notes-vault.png      the icon
#   install.sh           puts all of it below ~/.local (packaging/linux/install.sh)
#   LICENSE, README.md
#
# On the other machine: unpack it and run ./install.sh in the folder, or start ./notes-vault
# right there. The programs need the glibc of the machine they were built on or a newer one.
#
# Optional environment:
#   TARGET=<triple>  build for another target, e.g. x86_64-unknown-linux-gnu.
#                    Default: the host toolchain.
#   KEEP_SYMBOLS=1   leave the debug symbols in the executables (stripped by default).
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="NotesVault"
BINS=(notes-vault notes-vault-tui notes-vault-script notes-vault-web)
# The libraries each program asks for itself (`NEEDED`, by name without its version; the
# dynamic loader as ld-linux): what links one more is a decision, made here and not by a
# dependency. The window and the terminal link no more for the agent's web tools than they
# did before them (LINUXWEBVIEWPLAN §6): that is all the helper's, which needs the C
# library alone. (`libz`: what libgit2 needs, where it is built into the program, as cargo
# does it with LIBGIT2_NO_PKG_CONFIG=1 or without an installed libgit2 it can take.)
declare -A LINKS=(
    [notes-vault]="ld-linux libasound libc libcrypto libgcc_s libgit2 libm libssl libz"
    [notes-vault-tui]="ld-linux libc libcrypto libgcc_s libgit2 libm libssl libz"
    [notes-vault-script]="ld-linux libc libgcc_s libm"
    [notes-vault-web]="ld-linux libc libgcc_s libm"
)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ -n "$VERSION" ]] || { echo "version not found in Cargo.toml" >&2; exit 1; }
DIST="dist"

TRIPLE="${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
[[ "$TRIPLE" == *-linux-* ]] || { echo "$TRIPLE is not a Linux target" >&2; exit 1; }
ARCH="${TRIPLE%%-*}"   # as `uname -m` names it: x86_64, aarch64
NAME="$APP_NAME-$VERSION-linux-$ARCH"

# The archive is made in a folder inside dist/ that mktemp makes new for this run (the same file
# system, so publishing is a rename) and takes the published name only when it has been made and
# read back: a run that fails leaves the archive of an earlier run as it was. Only that folder
# is ever removed here.
NEW=""
trap '[[ -z "$NEW" ]] || rm -rf "$NEW"' EXIT
mkdir -p "$DIST"
NEW="$(mktemp -d "$DIST/.release.XXXXXX")"
STAGE="$NEW/$NAME"
mkdir "$STAGE"

echo "==> Building $APP_NAME $VERSION for $TRIPLE"
# the same settings as install-linux.sh, so a build made for one is used as it is by the other
if [[ "${KEEP_SYMBOLS:-0}" == "1" ]]; then
    export CARGO_PROFILE_RELEASE_STRIP=none
else
    export CARGO_PROFILE_RELEASE_STRIP=symbols
fi
BUILD=(cargo build --release --message-format=json-render-diagnostics)
for b in "${BINS[@]}"; do BUILD+=(--bin "$b"); done
[[ -z "${TARGET:-}" ]] || BUILD+=(--target "$TARGET")
"${BUILD[@]}" >"$NEW/cargo.json"

echo "==> Assembling $NAME"
# Cargo says where the executables are: CARGO_TARGET_DIR and Cargo's configuration move them, so
# the paths are taken from its report (JSON, a message a line) and never guessed.
python3 - "$NEW/cargo.json" "$STAGE" "${BINS[@]}" <<'PY'
import json, shutil, sys
report, stage, bins = sys.argv[1], sys.argv[2], sys.argv[3:]
exes = {}
with open(report) as f:
    for line in f:
        if not line.startswith("{"):
            continue
        m = json.loads(line)
        target = m.get("target") or {}
        if m.get("reason") == "compiler-artifact" and "bin" in target.get("kind", []) and m.get("executable"):
            exes[target.get("name")] = m["executable"]
for b in bins:
    if b not in exes:
        sys.exit(f"cargo reported no {b} executable")
    shutil.copy(exes[b], f"{stage}/{b}")
PY
rm "$NEW/cargo.json"
chmod 755 "${BINS[@]/#/$STAGE/}"

echo "==> Checking the libraries each program links"
command -v readelf >/dev/null || { echo "readelf (binutils) is needed to check the libraries" >&2; exit 1; }
for b in "${BINS[@]}"; do
    # (an assignment of its own, so that a failed inspection ends the script: none passes
    # the check by listing nothing)
    dynamic=$(readelf -d "$STAGE/$b")
    needed=$(sed -n 's/.*(NEEDED).*\[\([^].]*\).*\]/\1/p' <<<"$dynamic" | sed 's/^ld-linux.*/ld-linux/')
    [[ -n "$needed" ]] || { echo "readelf listed no library of $b" >&2; exit 1; }
    for lib in $needed; do
        [[ " ${LINKS[$b]} " == *" $lib "* ]] || { echo "$b links $lib, which is not among its libraries (LINKS in $0)" >&2; exit 1; }
    done
done
install -m 755 packaging/linux/install.sh "$STAGE/install.sh"
install -m 644 packaging/linux/NotesVault.desktop "$STAGE/NotesVault.desktop"
install -m 644 packaging/AppIcon-512.png "$STAGE/notes-vault.png"
install -m 644 LICENSE README.md "$STAGE/"

echo "==> Packing $NAME.tar.gz"
# (the files belong to root in the archive, not to whoever built it)
tar -C "$NEW" --owner=0 --group=0 --numeric-owner -czf "$NEW/$NAME.tar.gz" "$NAME"
tar -tzvf "$NEW/$NAME.tar.gz"
mv -f "$NEW/$NAME.tar.gz" "$DIST/$NAME.tar.gz"

echo "==> Done: $DIST/$NAME.tar.gz ($(du -h "$DIST/$NAME.tar.gz" | cut -f1))"
