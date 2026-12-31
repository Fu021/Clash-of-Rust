//! Looks up the network that announces an address in the bundled ASN database,
//! so tracing a node sends no addresses to an outside service.
use std::{net::IpAddr, path::Path};

const METADATA: &[u8] = b"\xab\xcd\xefMaxMind.com";
const DEPTH: u8 = 8;

pub(super) struct Networks {
    bytes: Vec<u8>,
    nodes: usize,
    record: usize,
    ipv6: bool,
}

/// Who runs a network. Provinces and cities have their own network numbers, so
/// the owner's name is what they share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Operator {
    Telecom,
    Unicom,
    Mobile,
}

impl Operator {
    fn named(owner: &[u8]) -> Option<Self> {
        let owner: String = owner
            .iter()
            .filter(|byte| byte.is_ascii_alphanumeric())
            .map(|byte| byte.to_ascii_lowercase() as char)
            .collect();
        let starts = |names: &[&str]| names.iter().any(|name| owner.starts_with(name));
        if starts(&["chinatelecom"]) || starts(&["chinanet"]) && !starts(&["chinanetwork"]) {
            Some(Self::Telecom)
        } else if starts(&["chinaunicom", "cncgroup"]) {
            Some(Self::Unicom)
        } else if starts(&["chinamobile", "chinatietong"]) {
            Some(Self::Mobile)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Network {
    pub number: u64,
    pub operator: Option<Operator>,
}

enum Value<'a> {
    Number(u64),
    Text(&'a [u8]),
    Map(usize),
    Other,
}

impl Networks {
    pub fn open(path: &Path) -> Option<Self> {
        Self::parse(std::fs::read(path).ok()?)
    }

    fn parse(bytes: Vec<u8>) -> Option<Self> {
        let start = bytes
            .windows(METADATA.len())
            .rposition(|window| window == METADATA)?
            + METADATA.len();
        let field = |name| match find(&bytes[start..], 0, name)? {
            Value::Number(value) => usize::try_from(value).ok(),
            _ => None,
        };
        let (nodes, record) = (field("node_count")?, field("record_size")?);
        let ipv6 = field("ip_version")? == 6;
        (matches!(record, 24 | 28 | 32) && nodes.checked_mul(record / 4)? < start).then_some(Self {
            nodes,
            record,
            ipv6,
            bytes,
        })
    }

    pub fn find(&self, address: IpAddr) -> Option<Network> {
        let (bits, count) = match address {
            IpAddr::V4(address) if self.ipv6 => (u128::from(u32::from(address)), 128),
            IpAddr::V4(address) => (u128::from(u32::from(address)), 32),
            IpAddr::V6(address) if self.ipv6 => (u128::from(address), 128),
            IpAddr::V6(_) => return None,
        };
        let mut node = 0;
        for bit in (0..count).rev() {
            if node >= self.nodes {
                break;
            }
            node = self.child(node, (bits >> bit) & 1 == 1)?;
        }
        let data = self.bytes.get(self.nodes * self.record / 4 + 16..)?;
        let offset = node.checked_sub(self.nodes)?.checked_sub(16)?;
        let Value::Number(number) = find(data, offset, "autonomous_system_number")? else {
            return None;
        };
        let operator = match find(data, offset, "autonomous_system_organization") {
            Some(Value::Text(owner)) => Operator::named(owner),
            _ => None,
        };
        // These provincial networks are not registered under the group's name.
        let operator = operator.or(match number {
            4847 => Some(Operator::Telecom),
            24400 | 24444 | 24445 | 24547 | 38019 | 132510 | 132525 | 140105 => {
                Some(Operator::Mobile)
            }
            _ => None,
        });
        Some(Network { number, operator })
    }

    fn child(&self, node: usize, right: bool) -> Option<usize> {
        let start = node * self.record / 4;
        let record = self.bytes.get(start..start + self.record / 4)?;
        let side = self.record / 8;
        Some(match (self.record, right) {
            (28, false) => number(&record[..3]) | usize::from(record[3] >> 4) << 24,
            (28, true) => number(&record[4..]) | usize::from(record[3] & 15) << 24,
            (_, false) => number(&record[..side]),
            (_, true) => number(&record[side..]),
        })
    }
}

fn number(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |value, byte| value << 8 | usize::from(*byte))
}

/// Reads one value and returns where the next one starts. Skipping a map or an
/// array walks its contents.
fn value(data: &[u8], at: usize, depth: u8) -> Option<(Value<'_>, usize)> {
    let control = *data.get(at)?;
    let mut next = at + 1;
    let mut kind = control >> 5;
    if kind == 1 {
        let width = usize::from(control >> 3 & 3) + 1;
        let rest = number(data.get(next..next + width)?);
        let high = usize::from(control & 7);
        let target = match width {
            1 => high << 8 | rest,
            2 => (high << 16 | rest) + 2048,
            3 => (high << 24 | rest) + 526_336,
            _ => rest,
        };
        let (found, _) = value(data, target, depth.checked_sub(1)?)?;
        return Some((found, next + width));
    }
    if kind == 0 {
        kind = data.get(next)?.checked_add(7)?;
        next += 1;
    }
    let mut size = usize::from(control & 31);
    if size > 28 {
        let width = size - 28;
        size = [29, 285, 65_821][width - 1] + number(data.get(next..next + width)?);
        next += width;
    }
    match kind {
        7 | 11 => {
            let map = next;
            let depth = depth.checked_sub(1)?;
            for _ in 0..size * if kind == 7 { 2 } else { 1 } {
                (_, next) = value(data, next, depth)?;
            }
            let found = if kind == 7 {
                Value::Map(map)
            } else {
                Value::Other
            };
            Some((found, next))
        }
        14 => Some((Value::Other, next)),
        _ => {
            let bytes = data.get(next..next + size)?;
            let found = match kind {
                2 => Value::Text(bytes),
                5 | 6 | 9 if size <= 8 => Value::Number(number(bytes) as u64),
                _ => Value::Other,
            };
            Some((found, next + size))
        }
    }
}

fn find<'a>(data: &'a [u8], at: usize, name: &str) -> Option<Value<'a>> {
    let (Value::Map(mut next), end) = value(data, at, DEPTH)? else {
        return None;
    };
    // A map reached through a pointer lies elsewhere, so `end` cannot bound it.
    let elsewhere = data.get(at)? >> 5 == 1;
    while elsewhere || next < end {
        let (key, after) = value(data, next, DEPTH)?;
        let (found, after) = value(data, after, DEPTH)?;
        match key {
            Value::Text(key) if key == name.as_bytes() => return Some(found),
            Value::Text(_) => next = after,
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Vec<u8> {
        let length = value.len() as u8;
        let mut bytes = if length < 29 {
            vec![2 << 5 | length]
        } else {
            vec![2 << 5 | 29, length - 29]
        };
        bytes.extend(value.as_bytes());
        bytes
    }

    /// One node: the left half of IPv4 belongs to AS4134, the right to nobody.
    fn database(record: usize) -> Vec<u8> {
        let (left, right) = (1 + 16, 1);
        let mut bytes = match record {
            24 => vec![0, 0, left, 0, 0, right],
            28 => vec![0, 0, left, 0, 0, 0, right],
            _ => vec![0, 0, 0, left, 0, 0, 0, right],
        };
        bytes.extend([0; 16]);
        bytes.push(7 << 5 | 2);
        bytes.extend(text("autonomous_system_number"));
        bytes.extend([6 << 5 | 2, 0x10, 0x26]);
        bytes.extend(text("autonomous_system_organization"));
        bytes.extend(text("Chinanet"));
        bytes.extend(METADATA);
        bytes.push(7 << 5 | 3);
        for (name, value) in [
            ("node_count", 1),
            ("record_size", record as u8),
            ("ip_version", 4),
        ] {
            bytes.extend(text(name));
            bytes.extend([5 << 5 | 1, value]);
        }
        bytes
    }

    #[test]
    fn every_record_size_names_the_network() {
        for record in [24, 28, 32] {
            let networks = Networks::parse(database(record)).unwrap();
            assert_eq!(
                networks.find("61.137.3.137".parse().unwrap()),
                Some(Network {
                    number: 4134,
                    operator: Some(Operator::Telecom)
                })
            );
            assert_eq!(networks.find("203.0.113.1".parse().unwrap()), None);
            assert_eq!(networks.find("2001:db8::1".parse().unwrap()), None);
        }
    }

    #[test]
    fn provincial_networks_belong_to_their_operator() {
        for (owner, operator) in [
            ("Chinanet", Some(Operator::Telecom)),
            (
                "CHINATELECOM Hubei province Wuhan 5G network",
                Some(Operator::Telecom),
            ),
            ("China Telecom(Group)", Some(Operator::Telecom)),
            ("China Unicom Shanghai network", Some(Operator::Unicom)),
            (
                "CNCGROUP IP network of ShangHai IDC",
                Some(Operator::Unicom),
            ),
            (
                "China Mobile Communicaitons Corporation",
                Some(Operator::Mobile),
            ),
            ("China Networks Inter-Exchange", None),
            ("UNICOM Systems Inc.", None),
            ("Laos Mobile Communications Sole Co., Ltd", None),
        ] {
            assert_eq!(Operator::named(owner.as_bytes()), operator, "{owner}");
        }
    }

    #[test]
    fn damaged_databases_are_ignored() {
        let database = database(24);
        for length in 0..database.len() {
            assert!(Networks::parse(database[..length].to_vec()).is_none());
        }
        for index in 0..database.len() {
            for byte in [0, 0x20, 0x3f, 0xe1, 0xff] {
                let mut damaged = database.clone();
                damaged[index] = byte;
                if let Some(networks) = Networks::parse(damaged) {
                    networks.find("61.137.3.137".parse().unwrap());
                }
            }
        }
    }
}
