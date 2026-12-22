# Sourced into the native package's post-install/upgrade script, in a subshell.
# Ask the installing user's service manager to start the GUI. Never run it as root.
PATH=/usr/bin:/bin
export PATH
[ "${DEBIAN_FRONTEND:-}" != noninteractive ] || exit 0
[ -z "${SSH_CONNECTION:-}${SSH_TTY:-}${CI:-}${COR_SKIP_LAUNCH:-}${DPKG_ROOT:-}" ] || exit 0
[ -x /usr/bin/systemd-run ] && [ -x /usr/bin/loginctl ] || exit 0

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
in_app_update && exit 0

# Use the caller's session. On upgrades where pre-install stopped a running GUI
# (including graphical package managers without SUDO_UID/PKEXEC_UID), fall back
# to the stopped GUI owner's UID while still verifying a local unlocked desktop.
relaunch=${COR_RELAUNCH_UID:-}
case "$relaunch" in '') ;; 0*|*[!0-9]*) exit 0 ;; esac
caller=${SUDO_UID:-${PKEXEC_UID:-}}
case "$caller" in '') ;; 0*|*[!0-9]*) exit 0 ;; esac
if [ -n "$relaunch" ]; then
    [ -z "$caller" ] || [ "$caller" = "$relaunch" ] || exit 0
    caller=$relaunch
fi
session_details() {
    timeout 2 loginctl show-session "$1" -p User -p Type -p Active -p Remote -p LockedHint -p Class
}
# Some desktop terminals run in a user service outside the login scope.
# Never replace a known SSH/TTY session with the user's graphical session.
if ! details=$(session_details self); then
    [ -n "$caller" ] || exit 0
    session=$(timeout 2 loginctl show-user "$caller" -p Display --value) || exit 0
    case "$session" in ''|*[!a-zA-Z0-9_-]*|-*) exit 0 ;; esac
    details=$(session_details "$session") || exit 0
fi
uid= type= active= remote= locked= class=
while IFS='=' read -r key value; do
    case "$key" in
        User) uid=$value ;;
        Type) type=$value ;;
        Active) active=$value ;;
        Remote) remote=$value ;;
        LockedHint) locked=$value ;;
        Class) class=$value ;;
    esac
done <<SESSION
$details
SESSION
case "$uid" in ''|0*|*[!0-9]*) exit 0 ;; esac
[ -z "$caller" ] || [ "$caller" = "$uid" ] || exit 0
[ "$class:$active:$remote:$locked" = user:yes:no:no ] || exit 0
case "$type" in x11|wayland) ;; *) exit 0 ;; esac
timeout 3 systemd-run --user --machine="$uid@.host" --quiet --collect --no-block -p KillMode=process -- /usr/bin/clash-of-rust || :
