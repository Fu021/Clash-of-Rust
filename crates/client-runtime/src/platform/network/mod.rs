//! Read only the host's default routes, never probe an external service.
use anyhow::Result;

mod host;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Route {
    pub interface: String,
    pub gateway: String,
}

pub(crate) type Routes = Vec<Route>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub routes: Routes,
    #[cfg(target_os = "linux")]
    pub ipv6: Option<crate::platform::host_network::ipv6::Observation>,
}

impl Snapshot {
    pub(crate) fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }
}

pub(crate) fn recovery_snapshot() -> Result<Snapshot> {
    Ok(Snapshot {
        routes: snapshot()?,
        #[cfg(target_os = "linux")]
        ipv6: crate::platform::host_network::ipv6::Observation::read().ok(),
    })
}

pub(crate) fn snapshot() -> Result<Routes> {
    #[cfg(target_os = "linux")]
    let mut routes = linux::read()?;
    #[cfg(target_os = "macos")]
    let mut routes = macos::read()?;
    #[cfg(windows)]
    let mut routes = windows::read()?;
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let mut routes = Vec::new();
    routes.sort();
    routes.dedup();
    Ok(routes)
}

pub use host::HostInfo;

/// Addresses and resolvers of the physical default-route interfaces. Reads
/// local system state only; nothing is sent to an external service.
pub fn host_info() -> Result<HostInfo> {
    host::read(&snapshot()?)
}

/// Private IPv4 addresses that devices on the same network can connect to.
pub fn lan_addresses() -> Vec<std::net::IpAddr> {
    host::lan_addresses()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_default_routes_can_be_read_without_changing_network_settings() {
        let routes = snapshot().expect("native default-route discovery failed");
        assert!(routes.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(routes.iter().all(|route| !route.interface.is_empty()));
    }

    #[test]
    fn host_info_reads_local_state_without_contacting_anything() {
        let info = host_info().expect("native address discovery failed");
        assert!(info.addresses.iter().all(|ip| !ip.is_loopback()));
        assert!(info.dns.iter().all(|ip| !ip.is_loopback()));
        assert!(info.dns.len() <= 4);
    }
}
