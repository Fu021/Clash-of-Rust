# Embedded in the package pre-install hook. Match the installed inode, never a
# process name. Only the GUI owner's unprivileged process may touch its files.
PATH=/usr/bin:/bin
export PATH
app=/opt/clash-of-rust/clash-of-rust
renderer=/opt/clash-of-rust/clash-desktop-ui
relaunch_dir=/run/clash-of-rust
relaunch_file=$relaunch_dir/relaunch-uid
rm -f "$relaunch_file" 2>/dev/null || :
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
relaunch_uid=
for exe in /proc/[0-9]*/exe; do
    [ "$exe" -ef "$app" ] || continue
    proc=${exe%/exe}
    uid=$(stat -c %u "$proc") || continue
    gid=$(stat -c %g "$proc") || continue
    case "$gid" in ''|0*|*[!0-9]*) continue ;; esac
    case "$uid" in ''|0*|*[!0-9]*) continue ;; esac
    [ "${SUDO_UID:-${PKEXEC_UID:-$uid}}" = "$uid" ] || continue
    # The open lock identifies the exact profile, including custom data dirs.
    if timeout 3 setpriv --reuid="$uid" --regid="$gid" --clear-groups --no-new-privs \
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
        exit 1
    ' sh "$proc"; then
        relaunch_uid=$uid
    fi
done
in_app_update() {
    pid=$$
    depth=0
    while [ "$depth" -lt 16 ]; do
        case "$pid" in ''|0|1|*[!0-9]*) return 1 ;; esac
        if [ -r /proc/"$pid"/cmdline ]; then
            arg0=
            arg1=
            {
                IFS= read -r arg0 || :
                IFS= read -r arg1 || :
            } <<CMD
$(tr '\0' '\n' < /proc/"$pid"/cmdline 2>/dev/null)
CMD
            case "$arg0:$arg1" in
                */clash-of-rust-update-*/update-helper:--install-update|*/clash-of-rust-update-*/update-helper:--install-update-terminal)
                    return 0 ;;
            esac
        fi
        stat_line=$(cat /proc/"$pid"/stat 2>/dev/null) || return 1
        tail=${stat_line##*) }
        IFS=' ' read -r _ ppid _ <<STAT
$tail
STAT
        case "$ppid" in ''|0|1|*[!0-9]*) return 1 ;; esac
        [ "$ppid" != "$pid" ] || return 1
        pid=$ppid
        depth=$((depth + 1))
    done
    return 1
}
record_relaunch() {
    [ -n "$relaunch_uid" ] || return 0
    in_app_update && return 0
    [ ! -L "$relaunch_dir" ] || return 0
    mkdir -p "$relaunch_dir" 2>/dev/null || return 0
    chmod 0700 "$relaunch_dir" 2>/dev/null || :
    [ ! -L "$relaunch_file" ] || return 0
    printf '%s\n' "$relaunch_uid" > "$relaunch_file" 2>/dev/null || :
}
# A renderer can outlive its owner briefly. Refuse to replace either while live.
for delay in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
    if ! running; then record_relaunch; exit 0; fi
    sleep 1
done
if ! running; then record_relaunch; exit 0; fi
echo 'Clash of Rust is still running. Quit the installed desktop client and retry.' >&2
exit 1
