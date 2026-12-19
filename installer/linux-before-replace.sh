# Embedded in the package pre-install hook. Match the installed inode, never a
# process name. Only the GUI owner's unprivileged process may touch its files.
PATH=/usr/bin:/bin
export PATH
app=/opt/clash-of-rust/clash-of-rust
renderer=/opt/clash-of-rust/clash-desktop-ui
[ -f "$app" ] || exit 0
[ -z "${DPKG_ROOT:-}" ] || exit 0

running() {
    for exe in /proc/[0-9]*/exe; do
        if [ "$exe" -ef "$app" ] || [ "$exe" -ef "$renderer" ]; then return 0; fi
    done
    return 1
}
running || exit 0
# In-app updates already request a normal exit once the helper is ready.
sleep 1
for exe in /proc/[0-9]*/exe; do
    [ "$exe" -ef "$app" ] || continue
    proc=${exe%/exe}
    uid=$(stat -c %u "$proc") || continue
    gid=$(stat -c %g "$proc") || continue
    case "$gid" in ''|0*|*[!0-9]*) continue ;; esac
    case "$uid" in ''|0*|*[!0-9]*) continue ;; esac
    [ "${SUDO_UID:-${PKEXEC_UID:-$uid}}" = "$uid" ] || continue
    # The open lock identifies the exact profile, including custom data dirs.
    timeout 3 setpriv --reuid="$uid" --regid="$gid" --clear-groups --no-new-privs \
        env -i PATH=/usr/bin:/bin /bin/sh -c '
        set -eu
        for fd in "$1"/fd/*; do
            lock=$(readlink "$fd") || continue
            case "$lock" in /*/gui-session.lock) ;; *) continue ;; esac
            cd "${lock%/*}"
            [ "$fd" -ef gui-session.lock ] || exit 1
            nonce=$(sed -nE "s/^\\{\"pid\":${1##*/},\"nonce\":\"([0-9a-f-]{36})\"\\}$/\\1/p" gui-session.json)
            [ "${#nonce}" = 36 ] || exit 1
            tmp=$(mktemp .gui-exit.XXXXXXXX)
            printf %s "$nonce" > "$tmp"
            mv -fT "$tmp" gui-exit
            exit 0
        done
    ' sh "$proc" || :
done
# A renderer can outlive its owner briefly. Refuse to replace either while live.
for delay in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
    running || exit 0
    sleep 1
done
running || exit 0
echo 'Clash of Rust is still running. Quit the installed desktop client and retry.' >&2
exit 1
