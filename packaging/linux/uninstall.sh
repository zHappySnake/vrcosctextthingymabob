#!/bin/sh
# Removes what install.sh installed. Your messages and settings stay.
set -eu

bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
config="${XDG_CONFIG_HOME:-$HOME/.config}/vrcosc"

if [ "$(id -u)" = 0 ]; then
    echo "Run this without sudo, as the user who installed vrcosc." >&2
    exit 1
fi
if [ ! -e "$bin/vrcosc" ] && [ ! -e "$apps/vrcosc.desktop" ]; then
    echo "vrcosc isn't installed for this user."
    exit 0
fi

# The .new files are only there if an install or update was cut off.
rm -f "$bin/vrcosc" "$bin/vrcosc.new" "$bin/.vrcosc.new" "$apps/vrcosc.desktop"
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps" >/dev/null 2>&1 || true
fi

echo "Uninstalled."
if [ -d "$config" ]; then
    echo "Your messages and settings are still in $config. Delete that folder if you don't need them."
fi
