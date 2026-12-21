#!/bin/sh
# Finder drag-and-drop has no completion hook. This entry installs as the user.
set -eu
[ "$(/usr/bin/id -u)" != 0 ] || exit 1
source_app="$(/usr/bin/dirname "$0")/Clash of Rust.app"
target=
for app in "/Applications/Clash of Rust.app" "$HOME/Applications/Clash of Rust.app"; do
    [ ! -L "$app" ] || exit 1
    [ -e "$app" ] || continue
    if [ -n "$target" ]; then
        echo "Two installations found. Keep one copy in Applications and retry." >&2
        exit 1
    fi
    target=$app
done
old=
if [ -n "$target" ]; then
    old=$(/usr/bin/stat -f "%d:%i" "$target")
    apps=$(/usr/bin/dirname "$target")
    [ "$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$target/Contents/Info.plist")" = org.clashofrust.desktop ] || exit 1
    [ -w "$apps" ] || exit 1
    /usr/bin/codesign --verify --deep --strict "$target"
else
    apps=/Applications
    if [ ! -w "$apps" ]; then
        apps="$HOME/Applications"
        /bin/mkdir -p "$apps"
    fi
    target="$apps/Clash of Rust.app"
fi
/usr/bin/codesign --verify --deep --strict "$source_app"
stage=$(/usr/bin/mktemp -d "$apps/.clash-of-rust.XXXXXXXX")
cleanup() {
    if [ -e "$stage/previous.app" ]; then
        [ ! -e "$target" ] && /bin/mv "$stage/previous.app" "$target" || return 1
    fi
    /bin/rm -rf "$stage"
}
trap cleanup EXIT
/usr/bin/ditto "$source_app" "$stage/Clash of Rust.app"
/usr/bin/codesign --verify --deep --strict "$stage/Clash of Rust.app"

if [ -n "$old" ]; then
    [ "$(/usr/bin/stat -f "%d:%i" "$target")" = "$old" ] || exit 1
    # Only request a graceful exit from the registered instance of this app.
    data="${CLASH_OF_RUST_DATA_DIR:-$HOME/Library/Application Support/org.clash-of-rust.ClashOfRust}"
    record="$data/gui-session.json"
    binary="$target/Contents/MacOS/clash-of-rust"
    if [ -f "$record" ]; then
        pid=$(/usr/bin/plutil -extract pid raw -o - "$record" 2>/dev/null || true)
        case "$pid" in
            ''|0*|*[!0-9]*) ;;
            *)
                if /usr/sbin/lsof -t "$binary" 2>/dev/null | /usr/bin/grep -Fxq "$pid"; then
                    nonce=$(/usr/bin/plutil -extract nonce raw -o - "$record" 2>/dev/null || true)
                    if [ "${#nonce}" = 36 ]; then
                        request=$(/usr/bin/mktemp "$data/.gui-exit.XXXXXXXX")
                        printf %s "$nonce" > "$request"
                        /bin/mv -f "$request" "$data/gui-exit"
                    fi
                fi
                ;;
        esac
    fi
    renderer="$target/Contents/Helpers/Clash of Rust UI.app/Contents/MacOS/clash-desktop-ui"
    count=0
    while :; do
        processes=$(/bin/ps -axww -o comm=)
        if ! printf '%s\n' "$processes" | /usr/bin/grep -Fxq -e "$binary" -e "$renderer" &&
           ! /usr/sbin/lsof -t "$binary" "$renderer" 2>/dev/null | /usr/bin/grep -q .; then break; fi
        [ "$count" -lt 20 ] || { echo "Quit Clash of Rust and retry." >&2; exit 1; }
        count=$((count+1))
        sleep 1
    done
    [ "$(/usr/bin/stat -f "%d:%i" "$target")" = "$old" ] || exit 1
    /bin/mv "$target" "$stage/previous.app"
fi
[ ! -e "$target" ] && [ ! -L "$target" ] || exit 1
/bin/mv -n "$stage/Clash of Rust.app" "$target"
[ ! -e "$stage/Clash of Rust.app" ] || exit 1
if ! /usr/bin/open "$target"; then
    /bin/mv "$target" "$stage/Clash of Rust.app"
    exit 1
fi
trap - EXIT
/bin/rm -rf "$stage"
