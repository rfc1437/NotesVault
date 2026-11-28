#!/bin/bash
# Build the macOS release: dist/NotesVault.app and dist/NotesVault-<version>.dmg
#
#   packaging/release-macos.sh
#
# Optional environment:
#   SIGN_IDENTITY  codesign identity, e.g. "Developer ID Application: Name (TEAMID)".
#                  Default "-" = ad-hoc signature (runs on this Mac; Gatekeeper warns elsewhere).
#   NOTARY_PROFILE keychain profile for `xcrun notarytool` (see `notarytool store-credentials`);
#                  when set, the DMG is notarized and stapled.
#   UNIVERSAL=1    build arm64 + x86_64 and merge them (needs rustup with both targets).
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="NotesVault"
APP_TITLE="Notes Vault"
BUNDLE_ID="de.rfc1437.notesvault"
BIN="notes-vault"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUILD=$(git rev-list --count HEAD 2>/dev/null || echo 1)
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
DIST="dist"
# Assemble and sign outside the project: synced folders (iCloud Drive "Documents") keep adding
# Finder attributes to bundles there, and codesign rejects those.
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/$APP_NAME.app"
DMG="$DIST/$APP_NAME-$VERSION.dmg"

# Build and set EXE to the executable Cargo says it made. Where that is depends on
# CARGO_TARGET_DIR and Cargo's configuration, and a file from an earlier build may still lie in
# target/release, so the path is taken from Cargo's own report and never guessed.
cargo_exe() {
    # Cargo's report is JSON, a message a line; python3 (it comes with the build tools) decodes
    # it, so any folder name is read as it is. A build that fails fails the pipeline.
    EXE=$(cargo build --release --message-format=json-render-diagnostics "$@" | python3 -c '
import json, sys
exe = ""
for line in sys.stdin:
    if not line.startswith("{"):
        continue
    m = json.loads(line)
    target = m.get("target") or {}
    if m.get("reason") == "compiler-artifact" and target.get("name") == sys.argv[1] and "bin" in target.get("kind", []) and m.get("executable"):
        exe = m["executable"]
sys.stdout.write(exe)' "$BIN") || exit 1
    if [[ ! -f "$EXE" ]]; then
        echo "cargo did not report a usable $BIN executable (got '$EXE')" >&2
        exit 1
    fi
}

echo "==> Building $APP_NAME $VERSION ($BUILD)"
if [[ "${UNIVERSAL:-0}" == "1" ]]; then
    cargo_exe --target aarch64-apple-darwin
    ARM_EXE="$EXE"
    cargo_exe --target x86_64-apple-darwin
    lipo -create -output "$WORK/$BIN" "$ARM_EXE" "$EXE"
    EXE="$WORK/$BIN"
else
    cargo_exe
fi

echo "==> Assembling $APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$EXE" "$APP/Contents/MacOS/$BIN"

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

echo "==> Signing ($SIGN_IDENTITY)"
# codesign refuses extended attributes (Finder info, provenance) on bundle files
xattr -cr "$APP"
if [[ "$SIGN_IDENTITY" == "-" ]]; then
    codesign --force --sign - "$APP"
else
    codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
fi
codesign --verify --strict "$APP"

echo "==> Creating $DMG"
STAGE="$WORK/dmg"
rm -rf "$STAGE" "$DMG"
mkdir -p "$STAGE" "$DIST"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "$APP_TITLE" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"
if [[ "$SIGN_IDENTITY" != "-" ]]; then
    codesign --force --sign "$SIGN_IDENTITY" "$DMG"
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    echo "==> Notarizing"
    xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
fi

# hand the finished app over to dist/ (ditto keeps the signature intact)
rm -rf "$DIST/$APP_NAME.app"
ditto "$APP" "$DIST/$APP_NAME.app"
echo "==> Done"
ls -lh "$DMG"
du -sh "$DIST/$APP_NAME.app"
