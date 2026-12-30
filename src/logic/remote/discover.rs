//! What is behind the address of a shared presentation.

use std::time::Duration;

use cantara_api::{SessionAccess, SessionLink};
use uuid::Uuid;

use super::{Address, Kind, Lock, Offer, Place};
use crate::logic::server::{Client, ClientError, ServerInstance};

/// How long whoever is at the address may take to answer. Somebody is waiting
/// in front of the search field.
#[cfg(not(target_arch = "wasm32"))]
const PATIENCE: Duration = Duration::from_secs(5);

/// How long nothing is typed before an address is asked for.
pub const TYPING: Duration = Duration::from_millis(400);

/// What was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Found {
    /// What was typed is not an address.
    #[default]
    NoAddress,
    Looking,
    /// Best first. Never empty.
    Offers(Vec<Offer>),
    /// Somebody answered, and nothing is shared there.
    Nothing,
    Unreachable,
}

impl Found {
    pub fn offers(&self) -> &[Offer] {
        match self {
            Found::Offers(offers) => offers,
            _ => &[],
        }
    }

    fn of(offers: Vec<Offer>) -> Self {
        if offers.is_empty() {
            Found::Nothing
        } else {
            Found::Offers(offers)
        }
    }
}

/// Asks at `address` what is shared there. `instances` are the servers the
/// program is logged in at, whose login is only ever sent to themselves.
pub async fn discover(address: Address, instances: Vec<ServerInstance>) -> Found {
    let instance = instances
        .into_iter()
        .find(|instance| instance.url.trim_end_matches('/') == address.base);
    let asked = async {
        if let Some(token) = &address.token {
            return behind_a_link(&address, token, instance.as_ref()).await;
        }
        if let Some(instance) = &instance {
            return running_on(instance).await;
        }
        in_the_local_network(&address).await
    };
    #[cfg(not(target_arch = "wasm32"))]
    {
        match within(PATIENCE, asked).await {
            Some(found) => found,
            None => Found::Unreachable,
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        asked.await
    }
}

/// `asked`, or `None` when it takes longer than `patience`.
#[cfg(not(target_arch = "wasm32"))]
async fn within<T>(patience: Duration, asked: impl Future<Output = T>) -> Option<T> {
    use futures_util::future::{Either, select};

    let asked = std::pin::pin!(asked);
    let waiting = std::pin::pin!(crate::logic::timer::sleep(patience));
    match select(asked, waiting).await {
        Either::Left((found, _)) => Some(found),
        Either::Right(_) => None,
    }
}

async fn behind_a_link(address: &Address, token: &str, instance: Option<&ServerInstance>) -> Found {
    let client = client_at(&address.base, instance);
    let Some(client) = client else {
        return Found::Nothing;
    };
    match client.link(token).await {
        Ok(link) => Found::of(offers_of_link(address, token, &link, instance)),
        // The address for members, and nobody is logged in.
        Err(ClientError::Unauthorized) if Uuid::parse_str(token).is_ok() => {
            Found::of(vec![Offer {
                place: Place::Server {
                    base: address.base.clone(),
                    token: token.to_string(),
                    session: Uuid::nil(),
                    instance: None,
                },
                kind: Kind::Presentation(None),
                name: String::new(),
                lock: Lock::Login,
            }])
        }
        Err(ClientError::Unreachable(_)) => Found::Unreachable,
        Err(_) => Found::Nothing,
    }
}

/// The API at `base`. In a browser only that of the page's own server, as it
/// lets a page ask nobody else.
fn client_at(base: &str, instance: Option<&ServerInstance>) -> Option<Client> {
    if let Some(client) =
        instance.and_then(|instance| crate::logic::server::client_for(instance.uuid))
    {
        return Some(client);
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::logic::server::client_for(crate::logic::server::SAME_ORIGIN)
            .filter(|client| client.base() == base)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(Client::new(base, None))
    }
}

/// Everything somebody with `access` may open, what they are most likely after
/// first.
pub fn kinds_for(access: SessionAccess) -> Vec<Kind> {
    match access {
        SessionAccess::Watch => vec![Kind::Presentation(None)],
        SessionAccess::Team => vec![Kind::Presentation(None), Kind::Team],
        SessionAccess::Control => vec![Kind::Console, Kind::Presentation(None), Kind::Team],
    }
}

fn offers_of_link(
    address: &Address,
    token: &str,
    link: &SessionLink,
    instance: Option<&ServerInstance>,
) -> Vec<Offer> {
    let asked_for = address.view.as_deref();
    let view = asked_for.and_then(|view| Uuid::parse_str(view).ok());
    // The address for members says what each of them may do. A link to watch is
    // passed on without saying which of the two it is for.
    let access = match link.access {
        SessionAccess::Watch if Uuid::parse_str(token).is_err() => SessionAccess::Team,
        access => access,
    };
    let mut kinds: Vec<Kind> = kinds_for(access)
        .into_iter()
        .map(|kind| match kind {
            Kind::Presentation(_) => Kind::Presentation(view),
            other => other,
        })
        .collect();
    let first = match asked_for {
        Some(crate::logic::server::session::TEAM_VIEW) => Some(Kind::Team),
        Some(_) => Some(Kind::Presentation(view)),
        None => None,
    };
    if let Some(first) = first {
        kinds.sort_by_key(|kind| *kind != first);
    }
    let lock = if link.login_required && instance.is_none() {
        Lock::Login
    } else {
        Lock::Open
    };
    kinds
        .into_iter()
        .map(|kind| Offer {
            place: Place::Server {
                base: address.base.clone(),
                token: token.to_string(),
                session: link.session,
                instance: instance.map(|instance| instance.uuid),
            },
            kind,
            name: link.name.clone(),
            lock,
        })
        .collect()
}

/// What a member may open of a presentation on a server they are logged in
/// at.
pub fn offers_for_member(
    instance: &ServerInstance,
    session: Uuid,
    name: &str,
    access: SessionAccess,
) -> Vec<Offer> {
    kinds_for(access)
        .into_iter()
        .map(|kind| Offer {
            place: Place::Server {
                base: instance.url.trim_end_matches('/').to_string(),
                // The address for members is made of the session's id.
                token: session.to_string(),
                session,
                instance: Some(instance.uuid),
            },
            kind,
            name: name.to_string(),
            lock: Lock::Open,
        })
        .collect()
}

/// What is running on a server, where its bare address was typed.
async fn running_on(instance: &ServerInstance) -> Found {
    let (Some(tenant), Some(client)) = (
        instance.tenant,
        crate::logic::server::client_for(instance.uuid),
    ) else {
        return Found::Nothing;
    };
    match client.sessions(tenant).await {
        Ok(sessions) => Found::of(
            sessions
                .iter()
                .filter(|session| session.running && session.member_link.is_some())
                .flat_map(|session| {
                    offers_for_member(instance, session.uuid, &session.name, session.access)
                })
                .collect(),
        ),
        Err(ClientError::Unreachable(_)) => Found::Unreachable,
        Err(_) => Found::Nothing,
    }
}

/// What a Cantara in the local network shares. A page on the web cannot ask
/// one: it is another address, and one without HTTPS.
#[cfg(target_arch = "wasm32")]
async fn in_the_local_network(_address: &Address) -> Found {
    Found::Nothing
}

#[cfg(not(target_arch = "wasm32"))]
async fn in_the_local_network(address: &Address) -> Found {
    use super::{LOCAL_PREFIX, LocalOffers};

    let Ok(client) = crate::logic::settings::http_client_builder().build() else {
        return Found::Unreachable;
    };
    let asked = client
        .get(format!("{}{LOCAL_PREFIX}/offers", address.base))
        .send()
        .await;
    let answer = match asked {
        Ok(answer) if answer.status().is_success() => answer,
        Ok(_) => return Found::Nothing,
        Err(_) => return Found::Unreachable,
    };
    match answer.json::<LocalOffers>().await {
        Ok(offers) => Found::of(offers_of_computer(address, offers)),
        Err(_) => Found::Nothing,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn offers_of_computer(address: &Address, mut offers: super::LocalOffers) -> Vec<Offer> {
    offers
        .pages
        .sort_by_key(|page| page.path.trim_end_matches('/') != address.path);
    offers
        .pages
        .into_iter()
        .map(|page| Offer {
            place: Place::Local {
                base: address.base.clone(),
                path: page.path,
            },
            kind: page.kind,
            name: page.name,
            lock: if page.password {
                Lock::Password
            } else {
                Lock::Open
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{LocalOffers, LocalPage, address_of};
    use super::*;

    fn link(access: SessionAccess, login_required: bool) -> SessionLink {
        SessionLink {
            session: Uuid::nil(),
            name: "Gottesdienst".to_string(),
            access,
            login_required,
        }
    }

    fn kinds(query: &str, link: &SessionLink) -> Vec<Kind> {
        let address = address_of(query).unwrap();
        let token = address.token.clone().unwrap();
        offers_of_link(&address, &token, link, None)
            .into_iter()
            .map(|offer| offer.kind)
            .collect()
    }

    #[test]
    fn a_link_offers_what_it_lets_in_to() {
        let watch = link(SessionAccess::Watch, false);
        let control = link(SessionAccess::Control, true);
        let presentation = Kind::Presentation(None);

        assert_eq!(
            kinds("https://a.org/s/abc", &watch),
            [presentation, Kind::Team]
        );
        assert_eq!(
            kinds("https://a.org/s/abc", &control),
            [Kind::Console, presentation, Kind::Team]
        );
        // What the address asks for comes first.
        assert_eq!(
            kinds("https://a.org/s/abc?view=team", &watch),
            [Kind::Team, presentation]
        );
        let view = Uuid::from_u128(7);
        assert_eq!(
            kinds(&format!("https://a.org/s/abc?view={view}"), &control)[0],
            Kind::Presentation(Some(view))
        );
        // A member who may only watch is not offered the team view.
        let members = format!("https://a.org/s/{}", Uuid::from_u128(9));
        assert_eq!(kinds(&members, &watch), [presentation]);

        let address = address_of("https://a.org/s/abc").unwrap();
        let offers = offers_of_link(&address, "abc", &control, None);
        assert!(offers.iter().all(|offer| offer.lock == Lock::Login));
    }

    #[test]
    fn a_computer_offers_the_page_of_the_address_first() {
        let page = |kind, path: &str, password| LocalPage {
            kind,
            path: path.to_string(),
            name: String::new(),
            password,
        };
        let offers = LocalOffers {
            pages: vec![
                page(Kind::Presentation(None), "/", false),
                page(Kind::Console, "/console", true),
            ],
        };
        let of = |query: &str| offers_of_computer(&address_of(query).unwrap(), offers.clone());

        assert_eq!(of("10.0.0.2:8420")[0].kind, Kind::Presentation(None));
        let console = &of("10.0.0.2:8420/console/")[0];
        assert_eq!(console.kind, Kind::Console);
        assert_eq!(console.lock, Lock::Password);
        assert_eq!(console.browser_address(), "http://10.0.0.2:8420/console");
    }
}
