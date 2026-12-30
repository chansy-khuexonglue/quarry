#!/bin/sh
# Installs Quarry for the current user (~/.local), with a menu entry.
set -e
cd "$(dirname "$0")"
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
install -m 755 quarry ~/.local/bin/quarry
install -m 644 quarry.png ~/.local/share/icons/hicolor/256x256/apps/quarry.png
sed "s|^Exec=quarry|Exec=$HOME/.local/bin/quarry|" quarry.desktop > ~/.local/share/applications/quarry.desktop
echo "Installed. Start Quarry from your app menu, or run ~/.local/bin/quarry"
