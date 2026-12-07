#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_UUID="ledge@perkelelabs.com"
EXT_SRC="$ROOT_DIR/gnome-extension/$EXT_UUID"
EXT_DST="$HOME/.local/share/gnome-shell/extensions/$EXT_UUID"
SERVICE_DST="$HOME/.config/systemd/user/ledge.service"
BIN_DST="$HOME/.local/bin/ledge"
KEYBINDING_PATH="/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ledge/"
KEYBINDING_SCHEMA="org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:$KEYBINDING_PATH"

echo "==> Running tests and building release binary inside Podman..."
"$ROOT_DIR/scripts/build.sh" test
"$ROOT_DIR/scripts/build.sh" extract "$BIN_DST"

echo "==> Installing GNOME Shell extension ($EXT_UUID)..."
mkdir -p "$HOME/.local/share/gnome-shell/extensions"
rm -rf "$EXT_DST"
cp -r "$EXT_SRC" "$EXT_DST"

echo "==> Installing desktop entry..."
mkdir -p "$HOME/.local/share/applications"
cp "$ROOT_DIR/data/com.perkelelabs.Ledge.desktop" "$HOME/.local/share/applications/com.perkelelabs.Ledge.desktop"

echo "==> Installing systemd user service..."
mkdir -p "$HOME/.config/systemd/user"
cp "$ROOT_DIR/systemd/ledge.service" "$SERVICE_DST"
systemctl --user daemon-reload
systemctl --user enable --now ledge.service
systemctl --user restart ledge.service

echo "==> Registering global shortcut (<Alt>l -> ledge toggle)..."
EXISTING="$(gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings)"
if [[ "$EXISTING" != *"$KEYBINDING_PATH"* ]]; then
    if [[ "$EXISTING" == "@as []" || "$EXISTING" == "[]" ]]; then
        UPDATED="['$KEYBINDING_PATH']"
    else
        UPDATED="${EXISTING%]}, '$KEYBINDING_PATH']"
    fi
    gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings "$UPDATED"
fi
gsettings set "$KEYBINDING_SCHEMA" name "Toggle Ledge"
gsettings set "$KEYBINDING_SCHEMA" command "$BIN_DST toggle"
gsettings set "$KEYBINDING_SCHEMA" binding "<Alt>l"

echo "==> Enabling/reloading GNOME Shell extension (requires relogin on Wayland if newly installed)..."
ENABLED_EXTS="$(gsettings get org.gnome.shell enabled-extensions)"
if [[ "$ENABLED_EXTS" != *"$EXT_UUID"* ]]; then
    if [[ "$ENABLED_EXTS" == "@as []" || "$ENABLED_EXTS" == "[]" ]]; then
        UPDATED_EXTS="['$EXT_UUID']"
    else
        UPDATED_EXTS="${ENABLED_EXTS%]}, '$EXT_UUID']"
    fi
    gsettings set org.gnome.shell enabled-extensions "$UPDATED_EXTS"
fi
if gnome-extensions info "$EXT_UUID" 2>/dev/null | grep -q "State: ACTIVE"; then
    gnome-extensions disable "$EXT_UUID" 2>/dev/null || true
    gnome-extensions enable "$EXT_UUID" 2>/dev/null || true
else
    gnome-extensions enable "$EXT_UUID" 2>/dev/null || true
fi

echo "Done! Ledge is installed:"
echo "  Binary:    $BIN_DST"
echo "  Service:   systemctl --user status ledge.service"
echo "  Extension: $EXT_DST"
echo "  Shortcut:  Opt+L (<Alt>l) toggles Ledge"
