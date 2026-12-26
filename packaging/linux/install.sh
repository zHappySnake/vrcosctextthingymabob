#!/bin/sh
# Installs vrcosc for the current user, no root needed. Run it again to update.
set -eu

here=$(cd -- "$(dirname -- "$0")" && pwd)
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

if [ "$(id -u)" = 0 ]; then
    echo "Run this without sudo: it installs vrcosc for your own user." >&2
    exit 1
fi
if [ ! -f "$here/vrcosc" ]; then
    echo "Can't find the vrcosc program next to this script. Extract the whole archive first." >&2
    exit 1
fi

mkdir -p "$bin" "$apps"
# Renamed into place, so this also works while vrcosc is running.
cp "$here/vrcosc" "$bin/.vrcosc.new"
chmod 755 "$bin/.vrcosc.new"
mv -f "$bin/.vrcosc.new" "$bin/vrcosc"

cat > "$apps/vrcosc.desktop" <<END
[Desktop Entry]
Type=Application
Name=vrcosc
Comment=VRChat chatbox timeline
Exec="$bin/vrcosc"
Terminal=false
Categories=Utility;
StartupWMClass=vrcosc
END
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps" >/dev/null 2>&1 || true
fi

echo "Installed. Open vrcosc from your app menu, or run $bin/vrcosc"
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "To start it by typing vrcosc, add $bin to your PATH." ;;
esac
