use std::fmt::Write as _;

const PROXIES_MAX: usize = features::forwarded::NETWORKS_MAX + 4;

#[derive(Debug, arbitrary::Arbitrary)]
struct Cidr {
    address: std::net::IpAddr,
    prefix: Option<u8>,
    clear_host_bits: bool,
}

impl Cidr {
    fn format(&self) -> String {
        let address = if self.clear_host_bits { self.address.to_canonical() } else { self.address };
        let Some(raw_prefix) = self.prefix else {
            return address.to_string();
        };
        if !self.clear_host_bits {
            return format!("{address}/{raw_prefix}");
        }
        match address {
            std::net::IpAddr::V4(v4) => {
                let prefix = raw_prefix % 33;
                let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
                let first = std::net::Ipv4Addr::from(u32::from(v4) & mask);
                format!("{first}/{prefix}")
            },
            std::net::IpAddr::V6(v6) => {
                let prefix = raw_prefix % 129;
                let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
                let first = std::net::Ipv6Addr::from(u128::from(v6) & mask);
                format!("{first}/{prefix}")
            },
        }
    }
}

#[derive(Debug, arbitrary::Arbitrary)]
enum ProxiesInput<'bytes> {
    None,
    Networks { networks: Vec<Cidr>, trust_peer: bool },
    Raw(&'bytes str),
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Hop<'bytes> {
    Address(std::net::IpAddr),
    Spaced { leading_tab: bool, address: std::net::IpAddr, trailing_space: bool },
    Raw(&'bytes str),
}

#[derive(Debug, arbitrary::Arbitrary)]
enum LineInput<'bytes> {
    Hops(Vec<Hop<'bytes>>),
    Raw(&'bytes [u8]),
}

#[derive(Debug, arbitrary::Arbitrary)]
struct Input<'bytes> {
    proxies: ProxiesInput<'bytes>,
    peer: std::net::IpAddr,
    lines: Vec<LineInput<'bytes>>,
}

fn format_proxies(proxies: &ProxiesInput<'_>, peer: std::net::IpAddr) -> String {
    match proxies {
        ProxiesInput::None => "none".to_owned(),
        ProxiesInput::Raw(raw) => (*raw).to_owned(),
        ProxiesInput::Networks { networks, trust_peer } => {
            let mut parts: Vec<String> =
                networks.iter().take(PROXIES_MAX).map(Cidr::format).collect();
            if *trust_peer && parts.len() < features::forwarded::NETWORKS_MAX {
                parts.push(peer.to_canonical().to_string());
            }
            parts.join(",")
        },
    }
}

fn format_line(line: &LineInput<'_>) -> Vec<u8> {
    match line {
        LineInput::Raw(bytes) => bytes.to_vec(),
        LineInput::Hops(hops) => {
            let mut out = String::new();
            for (index, hop) in hops.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                match hop {
                    Hop::Address(address) => {
                        write!(&mut out, "{address}")
                            .unwrap_or_else(|error| unreachable!("{error}"));
                    },
                    Hop::Spaced { leading_tab, address, trailing_space } => {
                        if *leading_tab {
                            out.push('\t');
                        }
                        write!(&mut out, "{address}")
                            .unwrap_or_else(|error| unreachable!("{error}"));
                        if *trailing_space {
                            out.push(' ');
                        }
                    },
                    Hop::Raw(text) => out.push_str(text),
                }
            }
            out.into_bytes()
        },
    }
}

pub fn run(data: &[u8]) {
    let Ok(Input { proxies, peer, lines }) =
        <Input<'_> as arbitrary::Arbitrary>::arbitrary_take_rest(arbitrary::Unstructured::new(
            data,
        ))
    else {
        return;
    };
    let proxies = format_proxies(&proxies, peer);
    let rendered_lines: Vec<Vec<u8>> = lines.iter().map(format_line).collect();
    let line_slices: Vec<&[u8]> = rendered_lines.iter().map(Vec::as_slice).collect();
    check(&proxies, peer, &line_slices);
}

fn check(proxies: &str, peer: std::net::IpAddr, lines: &[&[u8]]) {
    for text in proxies.split(',').take(PROXIES_MAX) {
        let Ok(network) = text.parse::<features::forwarded::Network>() else {
            continue;
        };
        let first = text.split_once('/').map_or(text, |(address, _)| address);
        let first = first
            .parse::<std::net::IpAddr>()
            .unwrap_or_else(|error| unreachable!("{text}: {error}"));
        assert!(network.contains(first), "{text}: a network holds its first address");
        if network.contains(peer) {
            assert_eq!(peer.is_ipv4(), first.is_ipv4(), "{text} holds {peer}");
        }
    }
    let Ok(trusted) = proxies.parse::<features::forwarded::TrustedProxies>() else {
        return;
    };
    if proxies != "none" {
        assert!(proxies.split(',').count() <= features::forwarded::NETWORKS_MAX);
    }
    let client = features::forwarded::client_address(peer, lines.iter().copied(), &trusted);
    assert_eq!(client, client.to_canonical());
    if lines.is_empty() || trusted == features::forwarded::TrustedProxies::none() {
        assert_eq!(client, peer.to_canonical(), "with no hop to read, the peer is the client");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn structured_cidrs_and_hops_reach_client_address_walk() {
        let peer = std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 5));
        let client_ip = std::net::IpAddr::V4(std::net::Ipv4Addr::new(198, 51, 100, 7));
        let proxies = crate::forwarded::format_proxies(
            &crate::forwarded::ProxiesInput::Networks {
                networks: vec![crate::forwarded::Cidr {
                    address: std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 1, 2, 3)),
                    prefix: Some(8),
                    clear_host_bits: true,
                }],
                trust_peer: true,
            },
            peer,
        );
        assert_eq!(proxies, "10.0.0.0/8,10.0.0.5");
        let trusted: features::forwarded::TrustedProxies = proxies.parse().unwrap();
        let line = crate::forwarded::format_line(&crate::forwarded::LineInput::Hops(vec![
            crate::forwarded::Hop::Address(client_ip),
            crate::forwarded::Hop::Spaced {
                leading_tab: true,
                address: peer,
                trailing_space: true,
            },
        ]));
        let resolved =
            features::forwarded::client_address(peer, [line.as_slice()].into_iter(), &trusted);
        assert_eq!(resolved, client_ip);
        crate::forwarded::check(&proxies, peer, &[line.as_slice()]);
    }

    #[test]
    fn none_and_raw_variants_run_without_panicking() {
        let peer = std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST);
        let none = crate::forwarded::format_proxies(&crate::forwarded::ProxiesInput::None, peer);
        assert_eq!(none, "none");
        crate::forwarded::check(&none, peer, &[b"\xffnot-utf8"]);
        let raw = crate::forwarded::format_proxies(
            &crate::forwarded::ProxiesInput::Raw("10.0.0.1/8,bad"),
            peer,
        );
        crate::forwarded::check(&raw, peer, &[]);
    }
}
