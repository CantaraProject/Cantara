//! Which addresses of this device another one in the room can open.
//!
//! The obvious question — which address would be used to reach the internet —
//! has the wrong answer on a phone. With mobile data on, that is the mobile
//! network whenever the wi-fi has no way out, and always while the phone is
//! itself the hotspot. The address shown was then one nobody in the hall can
//! reach. So the interfaces are listed, and those that lead out of the room
//! are left out.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

/// How likely it is that a device in the same room reaches an interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// Wi-fi, a hotspot, a cable.
    Room,
    /// A VPN, or a network that exists only between this computer's virtual
    /// machines. Better than nothing, since a VPN may be how the devices are
    /// connected.
    Virtual,
    /// The mobile network. Its addresses look private and are not reachable.
    Mobile,
}

/// Goes by the name, which is all that every platform says about an interface.
/// A name that says nothing counts as the room.
fn reach_of(interface: &str) -> Reach {
    // `v4-` is Android's IPv4 on top of a network that has only IPv6. Its
    // address exists on the phone alone.
    const MOBILE: [&str; 9] = [
        "rmnet", "ccmni", "pdp", "wwan", "seth", "radio", "clat", "v4-", "cellular",
    ];
    const VIRTUAL: [&str; 17] = [
        "tun",
        "tap",
        "ppp",
        "utun",
        "ipsec",
        "wg",
        "tailscale",
        "zt",
        "docker",
        "br-",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "vethernet",
        "dummy",
        "lxc",
    ];

    let name = interface.to_lowercase();
    let starts_with = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
    if starts_with(&MOBILE) || name.contains("rmnet") {
        Reach::Mobile
    } else if starts_with(&VIRTUAL) {
        Reach::Virtual
    } else {
        Reach::Room
    }
}

/// The addresses to give to another device, the likeliest first. Empty when
/// this device is in no network that another one could share.
pub fn addresses() -> Vec<IpAddr> {
    let routed = address_by_route();
    match local_ip_address::list_afinet_netifas() {
        Ok(interfaces) => reachable(&interfaces, routed),
        Err(error) => {
            log::warn!("the network interfaces could not be listed: {error}");
            routed.into_iter().collect()
        }
    }
}

/// The likeliest of [`addresses`]. `localhost` if there is none: it says
/// plainly that nobody else is going to reach it.
pub fn local_address() -> IpAddr {
    addresses()
        .first()
        .copied()
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// What a browser opens to reach `port` at `address`.
pub fn address_at(address: IpAddr, port: u16) -> String {
    format!("http://{address}:{port}")
}

/// Picks from the interfaces and puts them in order. `routed` is the address
/// used for the internet: a good hint among several that are equally good.
fn reachable(interfaces: &[(String, IpAddr)], routed: Option<IpAddr>) -> Vec<IpAddr> {
    let of = |wanted: Reach| {
        let mut found: Vec<Ipv4Addr> = interfaces
            .iter()
            .filter(|(name, _)| reach_of(name) == wanted)
            // The server listens on IPv4 only.
            .filter_map(|(_, address)| match address {
                IpAddr::V4(address) => Some(*address),
                IpAddr::V6(_) => None,
            })
            .filter(|address| !address.is_loopback() && !address.is_unspecified())
            .collect();
        // Stable, so equals stay in the order the system lists them.
        found.sort_by_key(|address| {
            (
                // What an interface gives itself when nobody gave it one.
                address.is_link_local(),
                Some(IpAddr::V4(*address)) != routed,
                !address.is_private(),
            )
        });
        found.dedup();
        found
    };

    let mut found = of(Reach::Room);
    if found.is_empty() {
        found = of(Reach::Virtual);
    }
    // An address nobody handed out is only worth showing on its own.
    if found.iter().any(|address| !address.is_link_local()) {
        found.retain(|address| !address.is_link_local());
    }
    found.into_iter().map(IpAddr::V4).collect()
}

/// Which address the operating system would use to reach the outside world.
///
/// No packet is sent — a UDP socket that has never been written to sends
/// nothing — and no name server is consulted.
fn address_by_route() -> Option<IpAddr> {
    let address = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            // Reserved for documentation, so it is never a real host.
            socket.connect((Ipv4Addr::new(203, 0, 113, 1), 80))?;
            socket.local_addr()
        })
        .ok()?
        .ip();

    (!address.is_unspecified() && !address.is_loopback()).then_some(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(address: &str) -> IpAddr {
        address.parse().expect("an address")
    }

    /// What a device with these interfaces shows, the first being the likeliest.
    fn shown(interfaces: &[(&str, &str)], routed: Option<&str>) -> Vec<String> {
        let interfaces: Vec<(String, IpAddr)> = interfaces
            .iter()
            .map(|(name, address)| (name.to_string(), ip(address)))
            .collect();
        reachable(&interfaces, routed.map(ip))
            .iter()
            .map(IpAddr::to_string)
            .collect()
    }

    /// The address is what a user types into a phone, so it has to be one.
    #[test]
    fn the_address_can_be_typed() {
        let address = local_address();

        assert!(!address.is_unspecified());
        assert!(!address.is_multicast());
    }

    /// Wi-fi without internet: Android then sends everything over the mobile
    /// network, whose address was the one shown.
    #[test]
    fn the_wifi_is_shown_while_the_internet_is_mobile() {
        assert_eq!(
            shown(
                &[
                    ("lo", "127.0.0.1"),
                    ("rmnet_data1", "10.93.4.17"),
                    ("wlan0", "192.168.1.23"),
                ],
                Some("10.93.4.17"),
            ),
            ["192.168.1.23"]
        );
    }

    /// The phone as hotspot: its own network has never a way to the internet
    /// except through the phone.
    #[test]
    fn the_hotspot_is_shown_while_the_internet_is_mobile() {
        for hotspot in ["ap0", "swlan0", "wlan1", "softap0"] {
            assert_eq!(
                shown(
                    &[("ccmni1", "10.93.4.17"), (hotspot, "192.168.43.1")],
                    Some("10.93.4.17"),
                ),
                ["192.168.43.1"],
                "{hotspot}"
            );
        }
    }

    #[test]
    fn a_vpn_does_not_hide_the_wifi() {
        assert_eq!(
            shown(
                &[("tun0", "10.8.0.2"), ("wlan0", "192.168.1.23")],
                Some("10.8.0.2"),
            ),
            ["192.168.1.23"]
        );
        assert_eq!(shown(&[("tun0", "10.8.0.2")], None), ["10.8.0.2"]);
    }

    #[test]
    fn on_the_mobile_network_alone_there_is_no_address() {
        assert!(
            shown(
                &[
                    ("lo", "127.0.0.1"),
                    ("rmnet_data1", "10.93.4.17"),
                    ("v4-rmnet_data2", "192.0.0.4"),
                ],
                Some("10.93.4.17"),
            )
            .is_empty()
        );
        assert!(shown(&[], None).is_empty());
    }

    /// Wi-fi and hotspot at once: only the user knows who is in which.
    #[test]
    fn every_network_of_the_room_is_shown_the_one_with_internet_first() {
        assert_eq!(
            shown(
                &[("ap0", "192.168.43.1"), ("wlan0", "192.168.1.23")],
                Some("192.168.1.23"),
            ),
            ["192.168.1.23", "192.168.43.1"]
        );
    }

    /// The virtual networks of a developer's computer are nobody's business.
    #[test]
    fn a_computer_shows_its_cable_and_not_its_containers() {
        assert_eq!(
            shown(
                &[
                    ("docker0", "172.17.0.1"),
                    ("enp3s0", "172.20.1.2"),
                    ("vEthernet (WSL)", "172.28.0.1"),
                ],
                None,
            ),
            ["172.20.1.2"]
        );
    }

    #[test]
    fn a_public_address_is_better_than_none() {
        assert_eq!(shown(&[("eth0", "203.0.113.7")], None), ["203.0.113.7"]);
    }

    /// Two computers and a cable between them give themselves such addresses.
    #[test]
    fn a_self_assigned_address_is_the_last_resort() {
        assert_eq!(shown(&[("eth0", "169.254.3.4")], None), ["169.254.3.4"]);
        assert_eq!(
            shown(&[("eth0", "169.254.3.4"), ("wlan0", "10.0.0.5")], None),
            ["10.0.0.5"]
        );
    }
}
