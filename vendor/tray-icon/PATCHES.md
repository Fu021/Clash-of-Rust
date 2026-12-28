# tray-icon Linux menu notification

This directory contains the published `tray-icon` 0.26.1 crate, with its original
MIT and Apache-2.0 licenses and sources. The archive SHA-256 is
`4f5cc5858ecf9574ddd8f0032a2ff7ffd6f7724d2b81e48b9374984b3fd6ddc9`;
its source commit is `17e3196a15aa6174a21588ac4c5a52e322878479`.
The crate's standalone lockfile is omitted; the root `Cargo.lock` is authoritative.

## Local behavior

Linux desktops draw the tray menu themselves and announce it with the DBusMenu
`AboutToShow` call. The published ksni backend receives that call and ignores it,
so an application cannot tell that its menu is about to open.

`src/platform_impl/ksni/mod.rs` now reports the call as a right-button press.
Windows and macOS already send the same event before they show the menu. No
public type or other platform changes.

The 0.29.0 release still ignores the call. Remove this override once a release
compatible with Slint's `muda` 0.21 reports it. Keep the version equal to the one
Slint's `muda` requires; see the dependency notes in `docs/development.md`.
