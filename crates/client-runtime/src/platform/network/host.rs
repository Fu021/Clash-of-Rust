//! Read-only view of the addresses and resolvers of the physical default-route
//! interfaces. The core's own TUN uses split routes, so it never counts as one.
use super::Routes;
use anyhow::Result;
use std::net::IpAddr;

pub use clash_client_core::overview::HostInfo;

fn global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !(ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()),
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                // fe80::/10 link-local and the fec0:0:0:ffff::/64 legacy resolver anycasts.
                || first & 0xffc0 == 0xfe80
                || first == 0xfec0)
        }
    }
}

/// IPv4 first, then at most one IPv6; resolvers keep the system's own order.
fn tidy(info: HostInfo) -> HostInfo {
    let mut seen = std::collections::HashSet::new();
    let mut addresses: Vec<_> = info
        .addresses
        .into_iter()
        .filter(|ip| global(*ip) && seen.insert(*ip))
        .collect();
    addresses.sort_by_key(|ip| ip.is_ipv6());
    if let Some(first) = addresses.iter().position(IpAddr::is_ipv6) {
        addresses.truncate(first + 1);
    }
    let mut dns = Vec::new();
    for ip in info.dns {
        if global(ip) && !dns.contains(&ip) {
            dns.push(ip);
        }
    }
    dns.truncate(4);
    HostInfo { addresses, dns }
}

#[cfg(any(unix, test))]
fn parse_resolv(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next()? == "nameserver").then_some(())?;
            // Scoped link-local resolvers (`fe80::1%eth0`) fail to parse and are skipped.
            fields.next()?.parse().ok()
        })
        .collect()
}

#[cfg(unix)]
fn resolvers() -> Vec<IpAddr> {
    let read = |path| std::fs::read_to_string(path).map(|text| parse_resolv(&text));
    let mut servers = read("/etc/resolv.conf").unwrap_or_default();
    // A local stub (systemd-resolved) hides the real upstream list.
    if servers.iter().all(|ip| ip.is_loopback())
        && let Ok(upstream) = read("/run/systemd/resolve/resolv.conf")
        && !upstream.is_empty()
    {
        servers = upstream;
    }
    servers
}

#[cfg(unix)]
pub(super) fn read(routes: &Routes) -> Result<HostInfo> {
    use std::{ffi::CStr, ptr};
    struct List(*mut libc::ifaddrs);
    impl Drop for List {
        fn drop(&mut self) {
            unsafe { libc::freeifaddrs(self.0) };
        }
    }
    let mut head = ptr::null_mut();
    anyhow::ensure!(
        unsafe { libc::getifaddrs(&mut head) } == 0,
        "读取网卡地址失败"
    );
    let list = List(head);
    let mut addresses = Vec::new();
    let mut cursor = list.0;
    while !cursor.is_null() {
        let entry = unsafe { &*cursor };
        cursor = entry.ifa_next;
        if entry.ifa_addr.is_null() {
            continue;
        }
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_string_lossy();
        if !routes.iter().any(|route| route.interface == name) {
            continue;
        }
        // Only the union arm selected by the reported family is read.
        match i32::from(unsafe { (*entry.ifa_addr).sa_family }) {
            libc::AF_INET => {
                let socket: libc::sockaddr_in =
                    unsafe { ptr::read_unaligned(entry.ifa_addr.cast()) };
                addresses.push(IpAddr::from(socket.sin_addr.s_addr.to_ne_bytes()));
            }
            libc::AF_INET6 => {
                let socket: libc::sockaddr_in6 =
                    unsafe { ptr::read_unaligned(entry.ifa_addr.cast()) };
                addresses.push(IpAddr::from(socket.sin6_addr.s6_addr));
            }
            _ => {}
        }
    }
    Ok(tidy(HostInfo {
        addresses,
        dns: resolvers(),
    }))
}

#[cfg(windows)]
use windows_sys::Win32::{
    NetworkManagement::IpHelper::IP_ADAPTER_ADDRESSES_LH,
    Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6},
};

#[cfg(windows)]
fn ip(socket: *const SOCKADDR) -> Option<IpAddr> {
    use std::ptr;
    if socket.is_null() {
        return None;
    }
    // The family selects the structure that was actually written.
    match unsafe { (*socket).sa_family } {
        AF_INET => {
            let socket = unsafe { ptr::read_unaligned(socket.cast::<SOCKADDR_IN>()) };
            Some(IpAddr::from(
                unsafe { socket.sin_addr.S_un.S_addr }.to_ne_bytes(),
            ))
        }
        AF_INET6 => {
            let socket = unsafe { ptr::read_unaligned(socket.cast::<SOCKADDR_IN6>()) };
            Some(IpAddr::from(unsafe { socket.sin6_addr.u.Byte }))
        }
        _ => None,
    }
}

#[cfg(windows)]
fn unicast(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Vec<IpAddr> {
    let mut addresses = Vec::new();
    let mut unicast = adapter.FirstUnicastAddress;
    while !unicast.is_null() {
        let item = unsafe { &*unicast };
        addresses.extend(ip(item.Address.lpSockaddr));
        unicast = item.Next;
    }
    addresses
}

#[cfg(windows)]
fn visit_adapters(mut visit: impl FnMut(&IP_ADAPTER_ADDRESSES_LH)) -> Result<()> {
    use std::{ffi::c_void, ptr};
    use windows_sys::Win32::NetworkManagement::IpHelper::GetAdaptersAddresses;
    const SKIP_ANYCAST_MULTICAST: u32 = 0x0002 | 0x0004;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    let mut size = 16 * 1024_u32;
    let mut buffer: Vec<u64> = Vec::new();
    let mut status = ERROR_BUFFER_OVERFLOW;
    for _ in 0..4 {
        buffer.resize(size as usize / 8 + 1, 0);
        status = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                SKIP_ANYCAST_MULTICAST,
                ptr::null::<c_void>(),
                buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        if status != ERROR_BUFFER_OVERFLOW {
            break;
        }
    }
    anyhow::ensure!(status == 0, "读取网卡地址失败：{status}");
    let mut adapter = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    let mut visited = 0;
    while !adapter.is_null() && visited < 1024 {
        visited += 1;
        let entry = unsafe { &*adapter };
        adapter = entry.Next;
        visit(entry);
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn read(routes: &Routes) -> Result<HostInfo> {
    let mut info = HostInfo::default();
    visit_adapters(|entry| {
        let luid = unsafe { entry.Luid.Value }.to_string();
        if !routes.iter().any(|route| route.interface == luid) {
            return;
        }
        info.addresses.extend(unicast(entry));
        let mut server = entry.FirstDnsServerAddress;
        while !server.is_null() {
            let item = unsafe { &*server };
            info.dns.extend(ip(item.Address.lpSockaddr));
            server = item.Next;
        }
    })?;
    Ok(tidy(info))
}

/// Every address other devices can use, including a hotspot without a default
/// route of its own.
#[cfg(windows)]
pub(super) fn lan_addresses() -> Vec<IpAddr> {
    use clash_client_core::config::lan;
    const IF_OPER_STATUS_UP: i32 = 1;
    let mut addresses = Vec::new();
    let result = visit_adapters(|entry| {
        if entry.OperStatus != IF_OPER_STATUS_UP || entry.FriendlyName.is_null() {
            return;
        }
        let mut length = 0;
        // Windows returns a NUL-terminated name; its documented limit is 256.
        while length < 256 && unsafe { *entry.FriendlyName.add(length) } != 0 {
            length += 1;
        }
        let name = String::from_utf16_lossy(unsafe {
            std::slice::from_raw_parts(entry.FriendlyName, length)
        });
        addresses.extend(
            unicast(entry)
                .into_iter()
                .filter(|address| lan::reachable(&name, *address)),
        );
    });
    // The settings page shows its "no network" hint when nothing can be read.
    if result.is_err() {
        addresses.clear();
    }
    lan::sort_addresses(addresses)
}

#[cfg(unix)]
pub(super) fn lan_addresses() -> Vec<IpAddr> {
    clash_client_core::config::lan::addresses()
}

#[cfg(not(any(unix, windows)))]
pub(super) fn lan_addresses() -> Vec<IpAddr> {
    Vec::new()
}

#[cfg(not(any(unix, windows)))]
pub(super) fn read(_routes: &Routes) -> Result<HostInfo> {
    Ok(HostInfo::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolv_conf_keeps_only_parsable_nameservers() {
        let text = "# generated\nsearch lan\nnameserver 192.168.1.1\nnameserver fe80::1%eth0\nnameserver 2001:4860:4860::8888\noptions edns0\n";
        assert_eq!(
            parse_resolv(text),
            vec![
                "192.168.1.1".parse::<IpAddr>().unwrap(),
                "2001:4860:4860::8888".parse().unwrap()
            ]
        );
    }

    #[test]
    fn tidy_drops_local_scopes_and_prefers_one_global_ipv6() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        let info = tidy(HostInfo {
            addresses: vec![
                ip("fe80::1"),
                ip("2408:8000::5"),
                ip("169.254.3.4"),
                ip("192.168.1.23"),
                ip("192.168.1.24"),
                ip("192.168.1.23"),
                ip("2408:8000::6"),
                ip("127.0.0.1"),
            ],
            dns: vec![
                ip("fec0:0:0:ffff::1"),
                ip("223.5.5.5"),
                ip("223.5.5.5"),
                ip("::1"),
            ],
        });
        assert_eq!(
            info.addresses,
            vec![ip("192.168.1.23"), ip("192.168.1.24"), ip("2408:8000::5")]
        );
        assert_eq!(info.dns, vec![ip("223.5.5.5")]);
    }
}
