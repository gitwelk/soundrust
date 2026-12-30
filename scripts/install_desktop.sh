#!/usr/bin/env bash
set -euo pipefail

repo_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
apps_dir="$data_home/applications"
icons_dir="$data_home/icons/hicolor"

mkdir -p "$apps_dir"

for size in 128 256 512; do
    target_dir="$icons_dir/${size}x${size}/apps"
    mkdir -p "$target_dir"
    cp "$repo_dir/assets/icons/soundrust-icon-${size}.png" "$target_dir/soundrust.png"
done

exec_path="${1:-soundrust}"
if [[ "$exec_path" == "soundrust" && -x "$repo_dir/target/release/soundrust" ]]; then
    exec_path="$repo_dir/target/release/soundrust"
fi

sed "s|^Exec=.*|Exec=$exec_path|" "$repo_dir/assets/soundrust.desktop" > "$apps_dir/soundrust.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps_dir" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$icons_dir" >/dev/null 2>&1 || true
fi
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
elif command -v kbuildsycoca5 >/dev/null 2>&1; then
    kbuildsycoca5 --noincremental >/dev/null 2>&1 || true
fi

echo "Installed desktop entry to $apps_dir/soundrust.desktop"
echo "Installed icons to $icons_dir/{128x128,256x256,512x512}/apps/soundrust.png"
