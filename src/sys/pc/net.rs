//! What this PC is connected with.

use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::*;
use windows::Win32::Networking::WinSock::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wifi,
    Ethernet,
    Bluetooth,
    Vpn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub name: String,
    /// The make of it.
    pub device: String,
    pub kind: Kind,
    pub up: bool,
    pub v4: Vec<String>,
    pub v6: Vec<String>,
    pub router: Vec<String>,
    pub dns: Vec<String>,
    pub mac: String,
    /// Bits a second.
    pub speed: u64,
    pub dhcp: bool,
}

unsafe fn address(a: &SOCKET_ADDRESS) -> Option<String> {
    let s = a.lpSockaddr.as_ref()?;
    match s.sa_family {
        AF_INET => {
            let v = &*(a.lpSockaddr as *const SOCKADDR_IN);
            Some(std::net::Ipv4Addr::from(v.sin_addr.S_un.S_addr.to_ne_bytes()).to_string())
        }
        AF_INET6 => {
            let v = &*(a.lpSockaddr as *const SOCKADDR_IN6);
            Some(std::net::Ipv6Addr::from(v.sin6_addr.u.Byte).to_string())
        }
        _ => None,
    }
}

pub fn links() -> Vec<Link> {
    let mut out = vec![];
    unsafe {
        let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
        let mut n = 32 * 1024u32;
        // Made of 8 byte pieces, because that is how what comes back is lined up.
        let mut b: Vec<u64> = vec![];
        for _ in 0..3 {
            b = vec![0; n as usize / 8 + 1];
            match WIN32_ERROR(GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(b.as_mut_ptr() as _), &mut n)) {
                ERROR_SUCCESS => break,
                ERROR_BUFFER_OVERFLOW => b.clear(),
                _ => return out,
            }
        }
        let mut p = if b.is_empty() { std::ptr::null() } else { b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH };
        while let Some(a) = p.as_ref() {
            p = a.Next;
            let device = a.Description.to_string().unwrap_or_default();
            let name = a.FriendlyName.to_string().unwrap_or_default();
            let kind = match a.IfType {
                IF_TYPE_IEEE80211 => Kind::Wifi,
                IF_TYPE_ETHERNET_CSMACD if device.contains("Bluetooth") => Kind::Bluetooth,
                IF_TYPE_ETHERNET_CSMACD => Kind::Ethernet,
                IF_TYPE_PPP | IF_TYPE_TUNNEL | IF_TYPE_PROP_VIRTUAL => Kind::Vpn,
                _ => continue,
            };
            let up = a.OperStatus == IfOperStatusUp;
            // Windows has quite a few that are only of use to itself.
            let inner = ["Wi-Fi Direct", "Teredo", "6to4", "ISATAP", "IP-HTTPS", "WAN Miniport", "Kernel Debug"];
            if inner.iter().any(|i| device.contains(i)) || kind == Kind::Vpn && !up {
                continue;
            }
            let (mut v4, mut v6, mut router, mut dns) = (vec![], vec![], vec![], vec![]);
            let mut u = a.FirstUnicastAddress;
            while let Some(q) = u.as_ref() {
                if let Some(s) = address(&q.Address) {
                    if s.contains(':') { &mut v6 } else { &mut v4 }.push(s);
                }
                u = q.Next;
            }
            let mut g = a.FirstGatewayAddress;
            while let Some(q) = g.as_ref() {
                router.extend(address(&q.Address));
                g = q.Next;
            }
            let mut d = a.FirstDnsServerAddress;
            while let Some(q) = d.as_ref() {
                dns.extend(address(&q.Address).filter(|s| !s.starts_with("fec0:")));
                d = q.Next;
            }
            let mac = &a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)];
            out.push(Link {
                name,
                device,
                kind,
                up,
                v4,
                v6,
                router,
                dns,
                mac: mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"),
                speed: if a.ReceiveLinkSpeed == u64::MAX { 0 } else { a.ReceiveLinkSpeed },
                dhcp: a.Anonymous2.Flags & IP_ADAPTER_DHCP_ENABLED != 0,
            });
        }
    }
    out.sort_by_key(|l| (!l.up, l.router.is_empty(), l.kind != Kind::Wifi, l.name.clone()));
    out
}

/// In words, such as "1 Gbps".
pub fn speed(bits: u64) -> String {
    match bits {
        0 => String::new(),
        b if b >= 1_000_000_000 => format!("{} Gbps", trim(b as f64 / 1e9)),
        b => format!("{} Mbps", trim(b as f64 / 1e6)),
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_in_words() {
        assert_eq!(speed(1_000_000_000), "1 Gbps");
        assert_eq!(speed(2_500_000_000), "2.5 Gbps");
        assert_eq!(speed(866_700_000), "866.7 Mbps");
        assert_eq!(speed(0), "");
    }
}
