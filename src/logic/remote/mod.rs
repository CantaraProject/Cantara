//! Presentations running on another computer, shown by this one.
//!
//! Whoever types the address of a shared presentation into the search field is
//! offered what is behind it ([`discover`]): the presentation, the presenter
//! console, the team view. Opened on the desktop, it is drawn here by the same
//! components that draw this computer's own ([`connection`]), so that what
//! crosses the network is a presentation once, its files once, and then a few
//! bytes for every slide change. Elsewhere the address is opened in a browser.
//!
//! There are two places a presentation can be shared from, and both speak the
//! same protocol (`cantara_api::SessionServerMessage`): a Cantara server, and
//! another Cantara in the local network ([`crate::logic::network_session`]).
//! See `docs/specs/0014-remote-presentations.md`.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(feature = "desktop")]
pub mod connection;
pub mod discover;
#[cfg(feature = "desktop")]
pub mod files;

/// Where another Cantara in the local network answers programs, as against
/// browsers. Reserved, so that no view is given an address below it.
pub const LOCAL_PREFIX: &str = "/cantara";

/// How a presentation can be looked at.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "type", content = "view", rename_all = "snake_case")]
pub enum Kind {
    /// As the room sees it, or as one of its views shows it.
    Presentation(Option<Uuid>),
    /// The presenter console, which drives it.
    Console,
    /// The view for the team.
    Team,
}

/// What stands between somebody and a presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Open,
    /// The password whoever shares it in the local network has set.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "a page asks nobody in the local network")
    )]
    Password,
    /// A login at the server, which this program does not have.
    Login,
}

/// Where a presentation is shared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On a Cantara server, behind the link with this `token`.
    Server {
        base: String,
        token: String,
        session: Uuid,
        /// The server as the settings know it, where the program is logged in
        /// there.
        instance: Option<Uuid>,
    },
    /// By a Cantara in the local network, on the page at `path`.
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "a page asks nobody in the local network")
    )]
    Local { base: String, path: String },
}

/// One way to look at a presentation somewhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub place: Place,
    pub kind: Kind,
    /// What the presentation is called, or the view of it.
    pub name: String,
    pub lock: Lock,
}

impl Offer {
    /// The address that shows the same in a browser.
    pub fn browser_address(&self) -> String {
        match &self.place {
            Place::Server { base, token, .. } => {
                let link = format!("{base}/s/{token}");
                match self.kind {
                    Kind::Presentation(None) => format!("{link}?view={WATCH_VIEW}"),
                    Kind::Presentation(Some(view)) => {
                        crate::logic::server::session::watch_address(&link, view)
                    }
                    Kind::Console => link,
                    Kind::Team => crate::logic::server::session::team_address(&link),
                }
            }
            Place::Local { base, path } => format!("{base}{path}"),
        }
    }

    /// The computer it comes from, as an address is read.
    pub fn host(&self) -> &str {
        let (Place::Server { base, .. } | Place::Local { base, .. }) = &self.place;
        base.split_once("://").map_or(base, |(_, host)| host)
    }

    /// The same for the same offer, so that opening it again finds the window
    /// it already has.
    #[cfg(feature = "desktop")]
    pub fn id(&self) -> Uuid {
        let digest = md5::compute(self.browser_address());
        Uuid::from_bytes(digest.0)
    }
}

/// What stands in place of the id of a view where a presentation is only to be
/// watched, also by somebody who may control it.
pub const WATCH_VIEW: &str = "watch";

/// What a Cantara in the local network says it is sharing.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LocalOffers {
    pub pages: Vec<LocalPage>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LocalPage {
    pub kind: Kind,
    /// Where a browser finds it, and what it is called here.
    pub path: String,
    /// What the view is called. Empty for the console and the team view.
    #[serde(default)]
    pub name: String,
    /// Whether a password is asked for.
    pub password: bool,
}

/// The fields of a presentation that differ. The chapters are by far the
/// largest and hardly ever among them, so they are only written out where they
/// are.
#[cfg(feature = "network")]
pub(crate) fn changes_between(
    before: &crate::logic::states::RunningPresentation,
    now: &crate::logic::states::RunningPresentation,
) -> serde_json::Map<String, serde_json::Value> {
    let value = |of: &crate::logic::states::RunningPresentation| {
        serde_json::to_value(of.without_chapters())
    };
    let (Ok(small_before), Ok(small_now)) = (value(before), value(now)) else {
        return Default::default();
    };
    let mut changes = cantara_api::diff_top_level(&small_before, &small_now);
    if before.presentation != now.presentation
        && let Ok(chapters) = serde_json::to_value(&now.presentation)
    {
        changes.insert("presentation".to_string(), chapters);
    }
    changes
}

/// An address, taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// Scheme, host, port, and what comes before `/s/`.
    pub base: String,
    /// What follows `/s/`, where it is the link of a server.
    pub token: Option<String>,
    /// The path without a slash at its end, where it is not.
    pub path: String,
    /// The view it asks for.
    pub view: Option<String>,
}

/// Reads `query` as the address of a shared presentation.
///
/// Whatever comes back is asked for over the network, so an ordinary search
/// must not be read as one: `10:30` and `Psalm 23.4` are not addresses. With
/// `http://` in front, everything is; without, only what has a host and a port
/// or path to it, as it is copied out of a browser that hides the scheme.
pub fn address_of(query: &str) -> Option<Address> {
    let query = query.trim();
    if query.is_empty() || query.contains(char::is_whitespace) {
        return None;
    }
    let lower = query.to_ascii_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        reqwest::Url::parse(query).ok()?
    } else {
        without_a_scheme(query)?
    };
    let host = url.host_str().filter(|host| !host.is_empty())?;
    // `http://192.168.` is on its way to being one, and is read as the number
    // of another computer already.
    if host.ends_with('.') || host.parse::<std::net::Ipv4Addr>().is_ok() && !lower.contains(host) {
        return None;
    }
    // Not `origin`, which would leave a login in the address out silently.
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    let path = url.path().trim_end_matches('/');
    let view = url
        .query_pairs()
        .find(|(name, _)| name == "view")
        .map(|(_, view)| view.into_owned());
    let link = path
        .rsplit_once("/s/")
        .filter(|(_, token)| !token.is_empty() && !token.contains('/'));
    Some(match link {
        Some((before, token)) => Address {
            base: format!("{origin}{before}"),
            token: Some(token.to_string()),
            path: String::new(),
            view,
        },
        None => Address {
            base: origin,
            token: None,
            path: path.to_string(),
            view,
        },
    })
}

fn without_a_scheme(query: &str) -> Option<reqwest::Url> {
    let (authority, path) = match query.split_once('/') {
        Some((authority, path)) => (authority, Some(path)),
        None => (query, None),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
        None => (authority, None),
    };
    let is_number = host.parse::<std::net::Ipv4Addr>().is_ok();
    let is_name = host == "localhost"
        || (host.contains('.')
            && host.chars().any(|c| c.is_ascii_alphabetic())
            && host.split('.').all(|part| {
                !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-')
            }));
    let is_link = path.is_some_and(|path| path.starts_with("s/") || path.contains("/s/"));
    if !(is_number || is_name && (port.is_some() || is_link)) {
        return None;
    }
    // A server is reached over HTTPS, and a computer in the building is not.
    let scheme = if is_link && port.is_none() && !is_number {
        "https"
    } else {
        "http"
    };
    reqwest::Url::parse(&format!("{scheme}://{query}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_not_an_address() {
        for query in [
            "",
            "Amazing Grace",
            "Psalm 23",
            "10:30",
            "Johannes:3",
            "23.4",
            "1.5",
            "St. Martin",
            "Lied/Strophe",
            "song.song",
            "a/s/b",
            "http://",
            "http://192.168.",
            "http://192.168.1",
            "http://example.",
            "ftp://example.org/s/x",
            "https://user:secret@example.org/s/x",
        ] {
            assert_eq!(address_of(query), None, "{query}");
        }
    }

    #[test]
    fn the_link_of_a_server_is_taken_apart() {
        let address = address_of(" https://cantara.example.org/s/abc_-1?view=team ").unwrap();
        assert_eq!(address.base, "https://cantara.example.org");
        assert_eq!(address.token.as_deref(), Some("abc_-1"));
        assert_eq!(address.view.as_deref(), Some("team"));

        // Below a path, and as a browser shows it.
        let address = address_of("example.org/cantara/s/abc/").unwrap();
        assert_eq!(address.base, "https://example.org/cantara");
        assert_eq!(address.token.as_deref(), Some("abc"));
    }

    #[test]
    fn a_computer_in_the_building_is_an_address() {
        for (query, base, path) in [
            ("192.168.1.5:8420", "http://192.168.1.5:8420", ""),
            ("192.168.1.5", "http://192.168.1.5", ""),
            ("http://192.168.1.5:8420/", "http://192.168.1.5:8420", ""),
            (
                "laptop.local:8420/console",
                "http://laptop.local:8420",
                "/console",
            ),
            ("localhost:8420/stage", "http://localhost:8420", "/stage"),
        ] {
            let address = address_of(query).unwrap_or_else(|| panic!("{query}"));
            assert_eq!((address.base.as_str(), address.path.as_str()), (base, path));
            assert_eq!(address.token, None);
        }
    }

    #[test]
    fn an_offer_has_an_address_for_a_browser() {
        let offer = |kind| Offer {
            place: Place::Server {
                base: "https://example.org".to_string(),
                token: "abc".to_string(),
                session: Uuid::nil(),
                instance: None,
            },
            kind,
            name: String::new(),
            lock: Lock::Open,
        };
        for (kind, address) in [
            (
                Kind::Presentation(None),
                "https://example.org/s/abc?view=watch",
            ),
            (Kind::Console, "https://example.org/s/abc"),
            (Kind::Team, "https://example.org/s/abc?view=team"),
        ] {
            assert_eq!(offer(kind).browser_address(), address);
        }
        assert_eq!(offer(Kind::Team).host(), "example.org");
    }
}
