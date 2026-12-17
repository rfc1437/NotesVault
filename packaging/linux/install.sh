#!/bin/sh
# Install or update Notes Vault for this user, from the folder this script is in:
#
#   ./install.sh
#
# The programs go to ~/.local/bin, the entry of the app launcher to
# ~/.local/share/applications and the icon to ~/.local/share/icons. Nothing needs root.
# Run it again (from a newer archive) to update.
#
# Optional environment:
#   PREFIX  install below this folder in place of ~/.local (bin/ and share/ in it).
set -eu
cd "$(dirname "$0")"

PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
if [ -n "${XDG_DATA_HOME:-}" ] && [ "$PREFIX" = "$HOME/.local" ]; then
    DATA_DIR="$XDG_DATA_HOME"
else
    DATA_DIR="$PREFIX/share"
fi
APPS_DIR="$DATA_DIR/applications"
ICON_DIR="$DATA_DIR/icons/hicolor/512x512/apps"
# The window's Wayland app id is "NotesVault": the entry carries that name, so the desktop
# finds the entry (and its icon) of a running window.
DESKTOP="NotesVault.desktop"

for f in notes-vault notes-vault-tui notes-vault-script notes-vault-web "$DESKTOP" notes-vault.png; do
    [ -f "$f" ] || { echo "install.sh: $f is missing next to this script" >&2; exit 1; }
done

mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICON_DIR"
# (install puts a new file in place of the old one, so a program that is running is no obstacle)
install -m 755 notes-vault notes-vault-tui notes-vault-script notes-vault-web "$BIN_DIR/"
install -m 644 notes-vault.png "$ICON_DIR/notes-vault.png"
# The launcher starts the program by its full path: ~/.local/bin is not on the PATH of every
# desktop session. (The path is quoted as the Desktop Entry rules ask.)
exe=$(printf '%s' "$BIN_DIR/notes-vault" | sed 's/[\\"`$]/\\\\&/g; s/[|&]/\\&/g')
sed "s|^Exec=.*|Exec=\"$exe\"|" "$DESKTOP" >"$APPS_DIR/$DESKTOP.new"
chmod 644 "$APPS_DIR/$DESKTOP.new"
mv -f "$APPS_DIR/$DESKTOP.new" "$APPS_DIR/$DESKTOP"

# tell the desktop, where it keeps caches of these folders
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$APPS_DIR" || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$DATA_DIR/icons/hicolor" 2>/dev/null || true
fi

echo "Notes Vault is installed:"
echo "  $BIN_DIR/notes-vault (the window), notes-vault-tui (the terminal), notes-vault-script,"
echo "  notes-vault-web"
echo "  $APPS_DIR/$DESKTOP"
echo "  $ICON_DIR/notes-vault.png"
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Note: $BIN_DIR is not on your PATH; add it to start the programs from a shell." ;;
esac
# (the app looks for it the same way, or where its settings say)
if ! command -v ladybird-driver >/dev/null 2>&1 && ! command -v ladybird >/dev/null 2>&1 \
    && ! command -v obscura >/dev/null 2>&1; then
    echo "Note: the agent's web tools need a browser, Ladybird or Obscura, and neither was found"
    echo "  (on Arch and Omarchy: the package ladybird-bin, or obscura-browser-bin from the AUR)."
    echo "  Everything else works without one."
fi
