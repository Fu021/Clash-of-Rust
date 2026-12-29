use super::Tool;
use crate::probe;

pub const DOWNLOAD_SOURCES: [(&str, &str); 2] = [
    (
        "Cloudflare",
        "https://speed.cloudflare.com/__down?bytes=50000000",
    ),
    ("OVH", "https://proof.ovh.net/files/10Gb.dat"),
];
pub const UDP_SERVERS: [&str; 3] = ["1.1.1.1", "8.8.8.8", "223.5.5.5"];

impl Tool {
    pub fn default_target(self) -> &'static str {
        match self {
            Self::Website | Self::Phase | Self::Stability => "https://www.gstatic.com/generate_204",
            Self::Route => "",
            Self::Family | Self::Http => "https://www.google.com",
            Self::Dns | Self::Tls => "www.google.com",
            Self::Tcp => "www.google.com:443",
            Self::Udp | Self::Ping | Self::Trace => UDP_SERVERS[0],
            Self::Download => DOWNLOAD_SOURCES[0].1,
        }
    }
}

/// Each tool keeps its own target for this run. A website the user entered is
/// offered once to the tools that examine websites in detail.
#[derive(Debug, Clone)]
pub struct Targets {
    values: [String; Tool::ALL.len()],
    carried: [String; Tool::ALL.len()],
}

impl Default for Targets {
    fn default() -> Self {
        Self {
            values: Tool::ALL.map(|tool| tool.default_target().into()),
            carried: Default::default(),
        }
    }
}

impl Targets {
    pub fn get(&self, tool: Tool) -> &str {
        &self.values[tool.index() as usize]
    }

    pub fn set(&mut self, tool: Tool, target: impl Into<String>) {
        self.values[tool.index() as usize] = target.into();
    }

    pub fn open(&mut self, from: Tool, to: Tool) -> &str {
        if self.get(from).trim().is_empty() {
            self.set(from, from.default_target());
        }
        let website = self.get(Tool::Website).trim().to_owned();
        let index = to.index() as usize;
        if from == Tool::Website
            && website != Tool::Website.default_target()
            && self.carried[index] != website
            && let Some(target) = related(&website, to)
        {
            self.values[index] = target;
            self.carried[index] = website;
        }
        self.get(to)
    }
}

fn related(website: &str, tool: Tool) -> Option<String> {
    let url = probe::diagnostic_url(website).ok()?;
    let host = url.host_str()?;
    match tool {
        Tool::Phase | Tool::Family | Tool::Stability | Tool::Http => Some(website.into()),
        Tool::Tls if url.scheme() == "https" && url.port().is_some() => {
            Some(format!("{host}:{}", url.port()?))
        }
        Tool::Dns | Tool::Tls => Some(host.trim_matches(['[', ']']).into()),
        Tool::Tcp => Some(format!("{host}:{}", url.port_or_known_default()?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_target_is_accepted_by_its_own_tool() {
        for tool in Tool::ALL.into_iter().filter(|tool| tool.needs_target()) {
            let url = probe::diagnostic_url(tool.default_target()).unwrap();
            if tool == Tool::Udp {
                assert_eq!(url.path(), "/");
            }
        }
    }

    #[test]
    fn interface_presets_match_the_shared_addresses() {
        let interface = include_str!("../../../../client-ui/ui/components/network-tools.slint");
        for (_, address) in DOWNLOAD_SOURCES {
            assert!(interface.contains(&format!("\"{address}\"")));
        }
        for address in UDP_SERVERS {
            assert!(interface.contains(&format!("\"{address}\"")));
        }
    }

    #[test]
    fn tools_keep_separate_targets_and_reuse_an_entered_website_once() {
        let mut targets = Targets::default();
        assert_eq!(targets.open(Tool::Website, Tool::Tcp), "www.google.com:443");
        targets.set(Tool::Website, "http://example.test:8080/path");
        assert_eq!(targets.open(Tool::Website, Tool::Tcp), "example.test:8080");
        assert_eq!(targets.open(Tool::Website, Tool::Dns), "example.test");
        assert_eq!(
            targets.open(Tool::Website, Tool::Http),
            "http://example.test:8080/path"
        );
        assert_eq!(
            targets.open(Tool::Website, Tool::Download),
            DOWNLOAD_SOURCES[0].1
        );
        assert_eq!(targets.open(Tool::Website, Tool::Tls), "example.test");
        targets.set(Tool::Dns, "other.test");
        assert_eq!(targets.open(Tool::Website, Tool::Dns), "other.test");
        assert_eq!(
            targets.open(Tool::Tcp, Tool::Phase),
            Tool::Phase.default_target()
        );
        targets.set(Tool::Udp, " ");
        targets.open(Tool::Udp, Tool::Dns);
        assert_eq!(targets.get(Tool::Udp), "1.1.1.1");
        targets.set(Tool::Website, "not a url");
        assert_eq!(targets.open(Tool::Website, Tool::Dns), "other.test");
    }
}
