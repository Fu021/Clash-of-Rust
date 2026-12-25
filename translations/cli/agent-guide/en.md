# Clash of Rust · Agent Guide

Clash of Rust is a proxy client powered by Mihomo. On Windows, macOS, and Linux, the desktop window, terminal UI (TUI), and `cor` share subscriptions, settings, and a backend. Run commands as the account that uses the desktop app; for a separate instance, pass its `--data-dir PATH` (and `--resources`, or `--user` when running as Linux root) consistently.

## Start with the installed version

Run `cor --version`, `cor help all`, and `cor help <command>` to verify what the installed version supports, and `cor guide` for the localized website manual URL. Run `cor` or `cor ui` in an interactive terminal to open the TUI. For automation, call explicit subcommands with `--json` for single results or `--jsonl` for streams, and check both the exit code and result fields.

## Diagnose before changing settings

```sh
cor status --json
cor proxy --json
cor profile list --json
cor diagnose --offline --json
```

These commands inspect the current instance without starting the core. Inspect merged runtime YAML with `cor profile source <ID> --view runtime` or `cor config effective` (redacted by default). When active probes are appropriate, use `cor network check https://example.com --json` for DNS and observed routing, or `cor ip-check`, `cor claude check`, and `cor claude audit --offline` (local audit without network calls). Save local diagnostics with `cor diagnose --offline --output cor-diagnose.json` using an unused path.

## Make only the requested changes

- **Profiles and rules**: Manage profiles, nodes, and rules via `cor profile`, `cor node`, and `cor rule`; use IDs when names are ambiguous.
- **Global YAML override**: Use `cor config override show / check / apply / edit` to share rule providers, `hosts`, safe `dns` fields, custom proxies/groups, `proxy-providers`, `sniffer`, `tun.mtu`/`tun.stack`, and TUN/VPN excluded CIDRs across profiles (`check` and `apply` accept `-` from stdin; read-only while Claude Protection is active).
- **Settings and display recovery**: Use `cor config get / set` (see `cor help config set` for keys including `hardware_acceleration`, `mihomo_update_interval_minutes`, `subscription_update_interval_minutes`, `update_check_interval_minutes`, `fake_ip_exclusions`, `appearance_style`, and `theme_pack_disabled`). If desktop GPU hardware acceleration fails to render, run `cor config set hardware_acceleration false` or disable it in `cor ui` to return to software rendering.
- **Proxy mode, protection, and updates**: Confirm the intended proxy mode (`system`, `tun`, or `off`) before switching, and let the user handle OS authorization prompts. If Claude Protection (`cor claude protect on|off`, `cor claude watch`) blocks a mutation, report that state to the user. Use `cor update check|install|status|download` and `cor geo status|update` for app and Geo updates; manage Mihomo cores with `cor core list|available|add|use|remove|update` (switching restarts a running core), or in Settings → Core → Manage on desktop. Manage login background services with `cor service install|status|remove`. After a timeout or interruption, verify actual state before retrying.
- **Custom theme packs**: Desktop and Android support importing `.cor-theme` packs; users can export the theme specification prompt from Settings → Appearance → Themes to have an Agent build a compliant pack.

Keep default credential redaction. Review diagnostics or YAML before sharing, including URLs, domains, IPs, and local identifiers. Keep subscription URLs and `control.json` private.

## Project links

- [GitHub repository](https://github.com/Fu021/Clash-of-Rust)
- [Documentation index](https://github.com/Fu021/Clash-of-Rust/blob/main/docs/README.md)
- [CLI reference](https://github.com/Fu021/Clash-of-Rust/blob/main/docs/cli.md)
- [Theme pack prompt specification](https://github.com/Fu021/Clash-of-Rust/blob/main/resources/appearance/agent-theme-prompt.md)
- [Issue forms](https://github.com/Fu021/Clash-of-Rust/issues/new/choose)
