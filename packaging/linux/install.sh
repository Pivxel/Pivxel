#!/bin/sh
# Install Pivxel for the current user (no sudo).
# From the release zip, just run it. From source, build first:
#   cargo build --release --workspace
# Remove it again by running this script with --uninstall
set -eu

here=$(cd "$(dirname "$0")" && pwd)
# The release zip has the programs next to this script.
if [ -f "$here/pivxel" ]; then
    bin_src="$here"
else
    bin_src="$here/../../target/release"
fi
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

refresh() {
    command -v update-mime-database >/dev/null 2>&1 && update-mime-database "$data/mime" || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -qtf "$data/icons/hicolor" || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/pivxel" "$bin/pivxel-cli" "$data/applications/pivxel.desktop" "$data/mime/packages/pivxel.xml"
    rm -f "$bin"/libonnxruntime_providers_*.so
    for s in 64 128 256 512; do
        rm -f "$data/icons/hicolor/${s}x${s}/apps/pivxel.png"
    done
    refresh
    echo "Pivxel removed. Your sprites and settings were kept."
    exit 0
fi

if [ ! -x "$bin_src/pivxel" ]; then
    echo "No release build found. Run: cargo build --release --workspace" >&2
    exit 1
fi

install -Dm755 "$bin_src/pivxel" "$bin/pivxel"
if [ -x "$bin_src/pivxel-cli" ]; then
    install -Dm755 "$bin_src/pivxel-cli" "$bin/pivxel-cli"
fi
for lib in "$bin_src"/libonnxruntime_providers_*.so; do
    [ -f "$lib" ] || continue
    install -Dm755 "$lib" "$bin/$(basename "$lib")"
done
for s in 64 128 256 512; do
    install -Dm644 "$here/icons/pivxel-$s.png" "$data/icons/hicolor/${s}x${s}/apps/pivxel.png"
done
install -Dm644 "$here/pivxel-mime.xml" "$data/mime/packages/pivxel.xml"
mkdir -p "$data/applications"
# Use the full path, so the menu works even if ~/.local/bin is not on PATH.
sed "s|^Exec=pivxel|Exec=\"$bin/pivxel\"|" "$here/pivxel.desktop" > "$data/applications/pivxel.desktop"
refresh
echo "Pivxel installed. Open it from your app menu."
