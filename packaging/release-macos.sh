#!/bin/bash
# Build the macOS release: dist/NotesVault.app and dist/NotesVault-<version>.dmg
#
#   packaging/release-macos.sh
#
# The app bundle holds the terminal program as well, next to the app's own executable:
# NotesVault.app/Contents/MacOS/notes-vault-tui (where Apple's bundle layout puts helper tools;
# signed with the app). Link it onto the PATH to use it in a terminal or over SSH.
# The program that runs the scripts of a vault, notes-vault-script, stands there as well: the
# app and the terminal program start it from the folder they are in.
#
# Optional environment:
#   SIGN_IDENTITY  codesign identity, e.g. "Developer ID Application: Name (TEAMID)".
#                  Default "-" = ad-hoc signature (runs on this Mac; Gatekeeper warns elsewhere).
#   NOTARY_PROFILE keychain profile for `xcrun notarytool` (see `notarytool store-credentials`);
#                  when set, the DMG is notarized and stapled.
#   UNIVERSAL=1    build arm64 + x86_64 and merge them (needs rustup with both targets).
#   INSTALL_DIR    put the signed app into this folder (in place of an older one there) and
#                  stop: no disk image, no notarization, nothing in dist/. This is what
#                  packaging/install-macos.sh runs.
# They may stand in a file `.env` in the project's folder as well (NAME=value, a line each;
# not in the repository). What is given on the command line comes first.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -f .env ]]; then
    given=$(export -p)
    set -a
    # shellcheck disable=SC1091
    source .env
    set +a
    eval "$given"
fi

APP_NAME="NotesVault"
APP_TITLE="Notes Vault"
BUNDLE_ID="de.rfc1437.notesvault"
BIN="notes-vault"
TUI_BIN="notes-vault-tui"
SCRIPT_BIN="notes-vault-script"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUILD=$(git rev-list --count HEAD 2>/dev/null || echo 1)
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
DIST="dist"
# Assemble and sign outside the project: synced folders (iCloud Drive "Documents") keep adding
# Finder attributes to bundles there, and codesign rejects those.
WORK="$(mktemp -d)"
APP="$WORK/$APP_NAME.app"
DMG="$DIST/$APP_NAME-$VERSION.dmg"
APP_OUT="$DIST/$APP_NAME.app"
# The image and the app are made in a folder inside dist/ that mktemp makes new for this run (the
# same file system, so publishing is a rename) and take the published names only when everything
# has passed: a run that fails leaves what an earlier run published as it was, and nothing of
# its own. Only that folder is ever removed here, never something that was already there.
NEW=""
KEEP_STAGE=0
trap 'rm -rf "$WORK"; [[ -z "$NEW" || "$KEEP_STAGE" == 1 ]] || rm -rf "$NEW"' EXIT

# Build the app, the terminal program and the script runner and set EXE, TUI_EXE and SCRIPT_EXE to the executables Cargo says
# it made. Where they are depends on CARGO_TARGET_DIR and Cargo's configuration, and a file from
# an earlier build may still lie in target/release, so the paths are taken from Cargo's own
# report and never guessed.
cargo_exe() {
    cargo build --release --message-format=json-render-diagnostics --bin "$BIN" --bin "$TUI_BIN" --bin "$SCRIPT_BIN" "$@" >"$WORK/cargo.json" || exit 1
    EXE=$(exe_of "$BIN") || exit 1
    TUI_EXE=$(exe_of "$TUI_BIN") || exit 1
    SCRIPT_EXE=$(exe_of "$SCRIPT_BIN") || exit 1
}

# The executable named $1 in Cargo's report of the last build.
exe_of() {
    # Cargo's report is JSON, a message a line; python3 (it comes with the build tools) decodes
    # it, so any folder name is read as it is.
    local exe
    exe=$(python3 -c '
import json, sys
exe = ""
for line in sys.stdin:
    if not line.startswith("{"):
        continue
    m = json.loads(line)
    target = m.get("target") or {}
    if m.get("reason") == "compiler-artifact" and target.get("name") == sys.argv[1] and "bin" in target.get("kind", []) and m.get("executable"):
        exe = m["executable"]
sys.stdout.write(exe)' "$1" <"$WORK/cargo.json") || return 1
    if [[ ! -f "$exe" ]]; then
        echo "cargo did not report a usable $1 executable (got '$exe')" >&2
        return 1
    fi
    printf '%s' "$exe"
}

echo "==> Building $APP_NAME $VERSION ($BUILD)"
if [[ "${UNIVERSAL:-0}" == "1" ]]; then
    cargo_exe --target aarch64-apple-darwin
    ARM_EXE="$EXE"
    ARM_TUI="$TUI_EXE"
    ARM_SCRIPT="$SCRIPT_EXE"
    cargo_exe --target x86_64-apple-darwin
    lipo -create -output "$WORK/$BIN" "$ARM_EXE" "$EXE"
    lipo -create -output "$WORK/$TUI_BIN" "$ARM_TUI" "$TUI_EXE"
    lipo -create -output "$WORK/$SCRIPT_BIN" "$ARM_SCRIPT" "$SCRIPT_EXE"
    EXE="$WORK/$BIN"
    TUI_EXE="$WORK/$TUI_BIN"
    SCRIPT_EXE="$WORK/$SCRIPT_BIN"
else
    cargo_exe
fi

echo "==> Assembling $APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$EXE" "$APP/Contents/MacOS/$BIN"
cp "$TUI_EXE" "$APP/Contents/MacOS/$TUI_BIN"
cp "$SCRIPT_EXE" "$APP/Contents/MacOS/$SCRIPT_BIN"

# icon: the Icon Composer document AppIcon.icon (Liquid Glass on macOS 26) compiled by actool into
# Assets.car plus a fallback AppIcon.icns; without Xcode, AppIcon.png -> AppIcon.icns via iconutil.
# Both are made by packaging/make_icon.py.
if xcrun --find actool >/dev/null 2>&1 && [[ -d packaging/AppIcon.icon ]]; then
    xcrun actool packaging/AppIcon.icon --compile "$APP/Contents/Resources" \
        --output-format human-readable-text --errors --output-partial-info-plist "$WORK/icon.plist" \
        --app-icon AppIcon --include-all-app-icons --enable-on-demand-resources NO \
        --development-region en --target-device mac --minimum-deployment-target 11.0 --platform macosx >/dev/null
else
    ICONSET="$WORK/AppIcon.iconset"
    rm -rf "$ICONSET"
    mkdir -p "$ICONSET"
    for s in 16 32 128 256 512; do
        sips -z $s $s packaging/AppIcon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
        sips -z $((s * 2)) $((s * 2)) packaging/AppIcon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
    rm -rf "$ICONSET"
fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>$BIN</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleName</key><string>$APP_NAME</string>
    <key>CFBundleDisplayName</key><string>$APP_TITLE</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIconName</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$BUILD</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key><string>$BUNDLE_ID</string>
            <key>CFBundleURLSchemes</key><array><string>notesvault</string></array>
        </dict>
    </array>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# The app must start on a Mac that has nothing installed: only libraries of the system may be
# linked (a libgit2 or OpenSSL of Homebrew once was).
for code in "$BIN" "$TUI_BIN" "$SCRIPT_BIN"; do
    if foreign=$(otool -L "$APP/Contents/MacOS/$code" | tail -n +2 | grep -v -e '^[[:space:]]*/usr/lib/' -e '^[[:space:]]*/System/'); then
        echo "$code links libraries that are not part of macOS; nothing was published:" >&2
        echo "$foreign" >&2
        exit 1
    fi
done

echo "==> Signing ($SIGN_IDENTITY)"
# codesign refuses extended attributes (Finder info, provenance) on bundle files
xattr -cr "$APP"
# the terminal program and the script runner are nested code of the bundle: each signed on its
# own first, then the bundle
for code in "$APP/Contents/MacOS/$TUI_BIN" "$APP/Contents/MacOS/$SCRIPT_BIN" "$APP"; do
    if [[ "$SIGN_IDENTITY" == "-" ]]; then
        codesign --force --sign - "$code"
    else
        codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$code"
    fi
done
codesign --verify --strict "$APP/Contents/MacOS/$TUI_BIN"
codesign --verify --strict "$APP/Contents/MacOS/$SCRIPT_BIN"
codesign --verify --strict "$APP"

if [[ -n "${INSTALL_DIR:-}" ]]; then
    echo "==> Installing into $INSTALL_DIR"
    mkdir -p "$INSTALL_DIR"
    # the new app is whole in the folder before the old one goes (ditto keeps the signature)
    rm -rf "$INSTALL_DIR/.$APP_NAME.app.new"
    ditto "$APP" "$INSTALL_DIR/.$APP_NAME.app.new"
    rm -rf "$INSTALL_DIR/$APP_NAME.app"
    mv "$INSTALL_DIR/.$APP_NAME.app.new" "$INSTALL_DIR/$APP_NAME.app"
    rm -rf "$WORK"
    echo "==> Done: $INSTALL_DIR/$APP_NAME.app"
    exit 0
fi

echo "==> Creating $DMG"
STAGE="$WORK/dmg"
rm -rf "$STAGE"
mkdir -p "$STAGE" "$DIST"
NEW="$(mktemp -d "$DIST/.release.XXXXXX")"
DMG_NEW="$NEW/$APP_NAME-$VERSION.dmg"
APP_NEW="$NEW/$APP_NAME.app"
OLD="$NEW/old"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
# -quiet keeps a failure to itself as well, so it is said here: hdiutil fails now and then while
# another hdiutil is at work on this Mac ("resource temporarily unavailable"), and a run that
# ended without a word would not tell.
if ! hdiutil create -quiet -volname "$APP_TITLE" -srcfolder "$STAGE" -ov -format UDZO "$DMG_NEW"; then
    echo "hdiutil could not create $DMG; nothing was published" >&2
    exit 1
fi
rm -rf "$STAGE"
if [[ "$SIGN_IDENTITY" != "-" ]]; then
    codesign --force --sign "$SIGN_IDENTITY" "$DMG_NEW"
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    echo "==> Notarizing"
    xcrun notarytool submit "$DMG_NEW" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG_NEW"
fi
if ! hdiutil verify -quiet "$DMG_NEW"; then
    echo "hdiutil could not verify $DMG; nothing was published" >&2
    exit 1
fi

# hand the finished app over to dist/ (ditto keeps the signature intact)
ditto "$APP" "$APP_NEW"

# ---------- publish ----------
# Only a file is replaced by the image and only a folder by the app; anything else is left alone.
if [[ -L "$DMG" || ( -e "$DMG" && ! -f "$DMG" ) ]]; then
    echo "$DMG is there and is not a file; nothing was published" >&2
    exit 1
fi
if [[ -L "$APP_OUT" || ( -e "$APP_OUT" && ! -d "$APP_OUT" ) ]]; then
    echo "$APP_OUT is there and is not a folder; nothing was published" >&2
    exit 1
fi

# rename(2) and nothing else: mv would put the new app INTO a folder of that name and call it done
rename() { python3 -c 'import os, sys; os.rename(sys.argv[1], sys.argv[2])' "$1" "$2"; }

# What is published goes aside (not away), the new image and app take the names.
publish() {
    mkdir "$OLD" || return 1
    if [[ -e "$DMG" ]]; then rename "$DMG" "$OLD/dmg" || return 1; fi
    if [[ -e "$APP_OUT" ]]; then rename "$APP_OUT" "$OLD/app" || return 1; fi
    rename "$DMG_NEW" "$DMG" || return 1
    rename "$APP_NEW" "$APP_OUT"
}

# Put back what publish moved aside, and take away a new image that has no old one to give way to.
restore() {
    local ok=1
    if [[ -e "$OLD/dmg" ]]; then
        rename "$OLD/dmg" "$DMG" || ok=0
    elif [[ ! -e "$DMG_NEW" ]]; then
        rm -f "$DMG"
    fi
    if [[ -e "$OLD/app" ]]; then rename "$OLD/app" "$APP_OUT" || ok=0; fi
    if [[ $ok == 0 ]]; then
        echo "what was published before could not be put back; it is kept in $OLD" >&2
    else
        KEEP_STAGE=0
    fi
}

# Preserve the backup if the shell exits while either publication or rollback is in progress.
KEEP_STAGE=1
if ! publish; then
    restore
    echo "could not publish to $DIST" >&2
    exit 1
fi
KEEP_STAGE=0
echo "==> Done"
ls -lh "$DMG" || true
du -sh "$APP_OUT" || true
