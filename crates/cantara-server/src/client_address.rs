//! Which network address a request comes from, as far as that can be known.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::HeaderMap;
use axum::http::request::Parts;

use crate::state::AppState;

/// The address somebody is counted under when they log in, or `None` where it
/// is not known — then nobody is, rather than everybody together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientAddress(pub Option<IpAddr>);

/// The last address of `X-Forwarded-For`: the one the proxy in front of this
/// server wrote itself. Those before it are what it was told.
fn forwarded(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()?
        .to_str()
        .ok()?
        .rsplit(',')
        .next()?
        .trim()
        .parse()
        .ok()
}

/// A household is given a whole IPv6 network and may pick a new address in it
/// for every attempt, so the network is what counts.
fn counted(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        v4 => v4,
    }
}

fn find(behind_proxy: bool, headers: &HeaderMap, peer: Option<IpAddr>) -> Option<IpAddr> {
    if behind_proxy {
        return forwarded(headers).map(counted);
    }
    // An address of this network is most likely a proxy nobody told the server
    // about, and everybody would seem to come from it.
    peer.filter(|peer| crate::oidc::is_public(*peer))
        .map(counted)
}

impl FromRequestParts<AppState> for ClientAddress {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(peer)| peer.ip());
        if !state.config.behind_proxy && parts.headers.contains_key("x-forwarded-for") {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    "requests arrive with X-Forwarded-For, but CANTARA_BEHIND_PROXY is not set: \
                     if there is a reverse proxy in front of this server, set it to true, or \
                     attempts to log in are not counted per network address"
                );
            });
        }
        Ok(ClientAddress(find(
            state.config.behind_proxy,
            &parts.headers,
            peer,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forwarded_address_counts_only_behind_a_proxy() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "9.9.9.9, 93.184.216.34".parse().unwrap());
        let ip = |text: &str| Some(text.parse::<IpAddr>().unwrap());

        // What the proxy wrote, and not what it was sent.
        assert_eq!(find(true, &headers, ip("172.18.0.1")), ip("93.184.216.34"));
        // Without one, anybody could write anything there.
        assert_eq!(find(false, &headers, ip("1.1.1.1")), ip("1.1.1.1"));
        assert_eq!(find(false, &headers, ip("172.18.0.1")), None);
        assert_eq!(find(true, &HeaderMap::new(), ip("172.18.0.1")), None);
    }

    #[test]
    fn an_ipv6_network_is_one_address() {
        let one: IpAddr = "2606:4700:1:2:3::4".parse().unwrap();
        let two: IpAddr = "2606:4700:1:2:ffff::1".parse().unwrap();
        assert_eq!(counted(one), counted(two));
        let mapped: IpAddr = "::ffff:1.1.1.1".parse().unwrap();
        assert_eq!(counted(mapped), "1.1.1.1".parse::<IpAddr>().unwrap());
    }
}
