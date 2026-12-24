use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanAddress {
    pub ip: String,
    pub name: String,
    pub is_virtual: bool,
    pub is_primary: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct RawAdapter {
    pub ip: Ipv4Addr,
    pub name: String,
    pub description: String,
}

pub fn detect_lan_addresses() -> Vec<LanAddress> {
    let primary = probe_primary_ipv4();
    let raw = enumerate_adapters(primary);
    rank_addresses(raw, primary)
}

fn probe_primary_ipv4() -> Option<Ipv4Addr> {
    for target in ["223.5.5.5:80", "8.8.8.8:80"] {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(std::net::SocketAddr::V4(SocketAddrV4 { .. })) = socket.local_addr() {
            if let Ok(std::net::SocketAddr::V4(local)) = socket.local_addr() {
                let ip = *local.ip();
                if is_usable_ipv4(ip) {
                    return Some(ip);
                }
            }
        }
    }
    None
}

fn enumerate_adapters(primary: Option<Ipv4Addr>) -> Vec<RawAdapter> {
    #[cfg(windows)]
    {
        let found = enumerate_windows_adapters();
        if !found.is_empty() {
            return found;
        }
    }
    match primary {
        Some(ip) if is_usable_ipv4(ip) => vec![RawAdapter {
            ip,
            name: "LAN".to_owned(),
            description: String::new(),
        }],
        _ => Vec::new(),
    }
}

#[cfg(windows)]
fn enumerate_windows_adapters() -> Vec<RawAdapter> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    let mut buffer: Vec<u64> = Vec::new();

    for _ in 0..3 {
        let words = (size as usize).div_ceil(std::mem::size_of::<u64>());
        buffer.resize(words.max(1), 0);
        // SAFETY: `buffer` is 8-byte aligned and has at least `size` bytes of storage.
        let status = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET.0),
                flags,
                None,
                Some(buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &mut size,
            )
        };
        if status == NO_ERROR.0 {
            break;
        }
        if status != ERROR_BUFFER_OVERFLOW.0 {
            return Vec::new();
        }
    }

    if buffer.is_empty() {
        return Vec::new();
    }

    let mut result = Vec::new();
    // SAFETY: `GetAdaptersAddresses` succeeded and populated a linked list inside `buffer`.
    unsafe {
        let mut current = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        while !current.is_null() {
            let adapter = &*current;
            // `IfOperStatusUp` == 1 in `IF_OPER_STATUS`.
            if adapter.OperStatus.0 == 1 {
                let name = if adapter.FriendlyName.is_null() {
                    String::new()
                } else {
                    adapter.FriendlyName.to_string().unwrap_or_default()
                };
                let description = if adapter.Description.is_null() {
                    String::new()
                } else {
                    adapter.Description.to_string().unwrap_or_default()
                };
                let display_name = if !name.trim().is_empty() {
                    name.trim().to_owned()
                } else if !description.trim().is_empty() {
                    description.trim().to_owned()
                } else {
                    "LAN".to_owned()
                };

                let mut unicast = adapter.FirstUnicastAddress;
                while !unicast.is_null() {
                    let u = &*unicast;
                    let sockaddr = u.Address.lpSockaddr;
                    if !sockaddr.is_null() && (*sockaddr).sa_family == AF_INET {
                        let addr_in = &*sockaddr.cast::<SOCKADDR_IN>();
                        let bytes = addr_in.sin_addr.S_un.S_un_b;
                        let ip = Ipv4Addr::new(bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4);
                        if is_usable_ipv4(ip) {
                            result.push(RawAdapter {
                                ip,
                                name: display_name.clone(),
                                description: description.clone(),
                            });
                        }
                    }
                    unicast = u.Next;
                }
            }
            current = adapter.Next;
        }
    }
    result
}

pub(crate) fn is_usable_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !ip.is_broadcast()
}

pub(crate) fn is_virtual_ip(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    // 198.18.0.0/15 (Clash / Mihomo fake-ip & TUN)
    if o[0] == 198 && (o[1] & 0xfe) == 18 {
        return true;
    }
    // 100.64.0.0/10 (Tailscale / CGNAT)
    if o[0] == 100 && (o[1] & 0xc0) == 64 {
        return true;
    }
    false
}

pub(crate) fn is_virtual_name(name: &str, description: &str) -> bool {
    const KEYWORDS: [&str; 19] = [
        "hyper-v",
        "vethernet",
        "wsl",
        "vmware",
        "virtualbox",
        "vbox",
        "clash",
        "mihomo",
        "sing-box",
        "wintun",
        "wireguard",
        "tailscale",
        "zerotier",
        "tap-",
        "tun",
        "docker",
        "loopback",
        "npcap",
        "hamachi",
    ];
    let name_lower = name.to_ascii_lowercase();
    let desc_lower = description.to_ascii_lowercase();
    KEYWORDS
        .iter()
        .any(|kw| name_lower.contains(kw) || desc_lower.contains(kw))
}

fn is_rfc1918(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

fn rank_key(ip: Ipv4Addr, is_virtual: bool, primary: Option<Ipv4Addr>) -> u8 {
    let matches_primary = primary == Some(ip);
    if !is_virtual {
        if matches_primary && is_rfc1918(ip) {
            return 0;
        }
        let o = ip.octets();
        if o[0] == 192 && o[1] == 168 {
            return 1;
        }
        if is_rfc1918(ip) {
            return 2;
        }
        if matches_primary {
            return 3;
        }
        return 4;
    }
    if matches_primary {
        5
    } else {
        6
    }
}

pub(crate) fn rank_addresses(raw: Vec<RawAdapter>, primary: Option<Ipv4Addr>) -> Vec<LanAddress> {
    struct Entry {
        rank: u8,
        ip_val: Ipv4Addr,
        address: LanAddress,
    }

    let mut entries: Vec<Entry> = raw
        .into_iter()
        .filter(|item| is_usable_ipv4(item.ip))
        .map(|item| {
            let is_virtual =
                is_virtual_ip(item.ip) || is_virtual_name(&item.name, &item.description);
            let rank = rank_key(item.ip, is_virtual, primary);
            let name = if item.name.trim().is_empty() {
                "LAN".to_owned()
            } else {
                item.name.trim().to_owned()
            };
            Entry {
                rank,
                ip_val: item.ip,
                address: LanAddress {
                    ip: item.ip.to_string(),
                    name,
                    is_virtual,
                    is_primary: false,
                },
            }
        })
        .collect();

    entries.sort_by(|left, right| {
        left.rank
            .cmp(&right.rank)
            .then_with(|| left.ip_val.octets().cmp(&right.ip_val.octets()))
            .then_with(|| left.address.name.cmp(&right.address.name))
    });

    let mut seen = HashSet::new();
    let mut ranked = Vec::new();
    for entry in entries {
        if seen.insert(entry.ip_val) {
            ranked.push(entry.address);
        }
    }
    if let Some(first) = ranked.first_mut() {
        first.is_primary = true;
    }
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_loopback_and_link_local_addresses() {
        assert!(!is_usable_ipv4(Ipv4Addr::LOCALHOST));
        assert!(!is_usable_ipv4(Ipv4Addr::new(169, 254, 12, 34)));
        assert!(!is_usable_ipv4(Ipv4Addr::UNSPECIFIED));
        assert!(is_usable_ipv4(Ipv4Addr::new(192, 168, 1, 20)));
    }

    #[test]
    fn identifies_virtual_ips_and_adapter_names() {
        assert!(is_virtual_ip(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(is_virtual_ip(Ipv4Addr::new(198, 19, 10, 2)));
        assert!(is_virtual_ip(Ipv4Addr::new(100, 100, 12, 8)));
        assert!(!is_virtual_ip(Ipv4Addr::new(192, 168, 50, 8)));
        assert!(!is_virtual_ip(Ipv4Addr::new(172, 16, 0, 10)));

        assert!(is_virtual_name(
            "vEthernet (WSL)",
            "Hyper-V Virtual Ethernet Adapter"
        ));
        assert!(is_virtual_name("Meta", "Mihomo Tunnel"));
        assert!(is_virtual_name("VMware Network Adapter VMnet8", ""));
        assert!(is_virtual_name("Tailscale", "Tailscale Tunnel"));
        assert!(!is_virtual_name("WLAN", "Intel(R) Wi-Fi 6 AX201"));
    }

    #[test]
    fn ranks_physical_primary_lan_ahead_of_virtual_adapters() {
        let raw = vec![
            RawAdapter {
                ip: Ipv4Addr::new(172, 24, 112, 1),
                name: "vEthernet (WSL)".into(),
                description: "Hyper-V Virtual Ethernet".into(),
            },
            RawAdapter {
                ip: Ipv4Addr::new(198, 18, 0, 1),
                name: "Clash".into(),
                description: "Wintun Userspace Tunnel".into(),
            },
            RawAdapter {
                ip: Ipv4Addr::new(10, 0, 0, 5),
                name: "Ethernet 2".into(),
                description: "Realtek PCIe".into(),
            },
            RawAdapter {
                ip: Ipv4Addr::new(192, 168, 31, 88),
                name: "WLAN".into(),
                description: "Intel Wi-Fi".into(),
            },
            RawAdapter {
                ip: Ipv4Addr::new(192, 168, 31, 88),
                name: "WLAN Duplicate".into(),
                description: "Intel Wi-Fi".into(),
            },
            RawAdapter {
                ip: Ipv4Addr::new(127, 0, 0, 1),
                name: "Loopback".into(),
                description: "".into(),
            },
        ];

        let ranked = rank_addresses(raw, Some(Ipv4Addr::new(192, 168, 31, 88)));
        assert_eq!(ranked.len(), 4);
        assert_eq!(ranked[0].ip, "192.168.31.88");
        assert!(ranked[0].is_primary);
        assert!(!ranked[0].is_virtual);
        assert_eq!(ranked[1].ip, "10.0.0.5");
        assert!(!ranked[1].is_virtual);
        assert!(!ranked[1].is_primary);
        assert!(ranked[2].is_virtual);
        assert!(ranked[3].is_virtual);
    }
}
