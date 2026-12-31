//! Select the window system before GUI libraries start any threads.
use std::{
    ffi::OsStr,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

fn prefer_x11(wsl: bool, display: Option<&OsStr>) -> bool {
    wsl && display.is_some_and(|value| !value.is_empty())
}

/// # Safety
/// Call once at process startup, before creating threads or invoking libraries
/// that may read the environment on another thread.
pub(super) unsafe fn initialize() {
    let wsl =
        std::env::var_os("WSL_DISTRO_NAME").is_some() || std::env::var_os("WSL_INTEROP").is_some();
    if prefer_x11(wsl, std::env::var_os("DISPLAY").as_deref()) {
        // Winit prefers Wayland whenever these variables exist. WSLg's
        // software-rendered Wayland path can disconnect during window startup;
        // XWayland handles the same window without changing the user's shell.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("WAYLAND_SOCKET");
        }
    }
}

/// The socket that a Wayland client opens for these variables.
fn wayland_socket(display: &OsStr, runtime: Option<&OsStr>) -> Option<PathBuf> {
    if Path::new(display).is_absolute() {
        return Some(display.into());
    }
    let runtime = Path::new(runtime?);
    runtime.is_absolute().then(|| runtime.join(display))
}

/// # Safety
/// As for [`initialize`].
pub(super) unsafe fn skip_unreachable_wayland() {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    // An inherited connection needs no socket.
    let (Some(display), None, Some(_)) = (
        set("WAYLAND_DISPLAY"),
        set("WAYLAND_SOCKET"),
        set("DISPLAY"),
    ) else {
        return;
    };
    let socket = wayland_socket(&display, set("XDG_RUNTIME_DIR").as_deref());
    if socket.is_none_or(|socket| UnixStream::connect(socket).is_err()) {
        // Winit never tries X11 once this variable exists. Remote desktops can
        // leave the name of a compositor that is not running.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_sockets_follow_the_runtime_directory_unless_absolute() {
        let path = |display: &str, runtime: Option<&str>| {
            wayland_socket(OsStr::new(display), runtime.map(OsStr::new))
        };
        assert_eq!(
            path("wayland-0", Some("/run/user/1000")),
            Some("/run/user/1000/wayland-0".into())
        );
        assert_eq!(path("/tmp/wayland", None), Some("/tmp/wayland".into()));
        assert_eq!(path("wayland-0", None), None);
        assert_eq!(path("wayland-0", Some("run")), None);
    }

    #[test]
    fn wsl_uses_x11_only_when_an_x_display_is_available() {
        assert!(prefer_x11(true, Some(OsStr::new(":0"))));
        assert!(!prefer_x11(true, None));
        assert!(!prefer_x11(true, Some(OsStr::new(""))));
        assert!(!prefer_x11(false, Some(OsStr::new(":0"))));
    }
}
