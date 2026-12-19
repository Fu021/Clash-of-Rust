#!/bin/sh
# Finder drag-and-drop has no completion hook. This entry installs as the user.
set -eu
[ "$(/usr/bin/id -u)" != 0 ] || exit 1
source_app="$(/usr/bin/dirname "$0")/Clash of Rust.app"
for target in "/Applications/Clash of Rust.app" "$HOME/Applications/Clash of Rust.app"; do
    if [ -e "$target" ] || [ -L "$target" ]; then
        echo "Clash of Rust is already installed. Use the in-app updater or drag the app to Applications."
        exit 1
    fi
done
apps=/Applications
if [ ! -w "$apps" ]; then
    apps="$HOME/Applications"
    /bin/mkdir -p "$apps"
fi
target="$apps/Clash of Rust.app"
/usr/bin/codesign --verify --deep --strict "$source_app"
stage=$(/usr/bin/mktemp -d "$apps/.clash-of-rust.XXXXXXXX")
trap '/bin/rm -rf "$stage"' EXIT
/usr/bin/ditto "$source_app" "$stage/Clash of Rust.app"
/usr/bin/codesign --verify --deep --strict "$stage/Clash of Rust.app"
[ ! -e "$target" ] && [ ! -L "$target" ] || exit 1
/bin/mv -n "$stage/Clash of Rust.app" "$target"
[ ! -e "$stage/Clash of Rust.app" ] || exit 1
/usr/bin/open "$target"
