//! Who in an organisation may do what with a presentation shared through its
//! server: watch it, read along in the team view, control it.
//!
//! The same editor for one presentation, where whoever shares it decides, and
//! for the organisation's defaults, which hold where nobody did.

use cantara_api::{GroupInfo, MemberInfo, SessionAccess, SessionGrantee, SessionPermission};
use dioxus::prelude::*;
use rust_i18n::t;

/// The people and groups that can be named.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Whom {
    pub members: Vec<MemberInfo>,
    pub groups: Vec<GroupInfo>,
}

impl Whom {
    pub async fn of(client: &crate::logic::server::Client, tenant: uuid::Uuid) -> Self {
        Whom {
            members: client.members(tenant).await.unwrap_or_default(),
            groups: client.groups(tenant).await.unwrap_or_default(),
        }
    }

    /// Everybody who is not named yet, groups first.
    fn not_named(&self, permissions: &[SessionPermission]) -> Vec<(SessionGrantee, String)> {
        let groups = self
            .groups
            .iter()
            // The administrators may do everything anyway.
            .filter(|group| !group.system)
            .map(|group| (SessionGrantee::Group(group.uuid), group.name.clone()));
        let members = self.members.iter().map(|member| {
            (
                SessionGrantee::User(member.user.uuid),
                member.user.display_name.clone(),
            )
        });
        groups
            .chain(members)
            .filter(|(grantee, _)| permissions.iter().all(|known| known.grantee != *grantee))
            .collect()
    }
}

/// `permissions` with `grantee` allowed `access`, or nothing.
fn with(
    permissions: &[SessionPermission],
    grantee: SessionGrantee,
    name: &str,
    access: Option<SessionAccess>,
) -> Vec<SessionPermission> {
    let mut permissions = permissions.to_vec();
    let known = permissions
        .iter()
        .position(|known| known.grantee == grantee);
    match (known, access) {
        (Some(at), Some(access)) => permissions[at].access = access,
        (Some(at), None) => {
            permissions.remove(at);
        }
        (None, Some(access)) => permissions.push(SessionPermission {
            grantee,
            grantee_name: name.to_string(),
            access,
        }),
        (None, None) => {}
    }
    permissions
}

const LEVELS: [(&str, Option<SessionAccess>); 4] = [
    ("none", None),
    ("watch", Some(SessionAccess::Watch)),
    ("team", Some(SessionAccess::Team)),
    ("control", Some(SessionAccess::Control)),
];

fn level_label(level: &str) -> String {
    match level {
        "watch" => t!("remote.may_watch"),
        "team" => t!("remote.may_team"),
        "control" => t!("remote.control"),
        _ => t!("remote.may_nothing"),
    }
    .to_string()
}

#[component]
pub fn SessionPermissions(
    permissions: Vec<SessionPermission>,
    whom: Whom,
    onchange: EventHandler<Vec<SessionPermission>>,
) -> Element {
    let everyone = SessionPermission {
        grantee: SessionGrantee::Everyone,
        grantee_name: t!("remote.all_members").to_string(),
        access: SessionAccess::Watch,
    };
    let everyone_may = permissions
        .iter()
        .find(|known| known.grantee == SessionGrantee::Everyone)
        .map(|known| known.access);
    let rows: Vec<(SessionPermission, Option<SessionAccess>)> =
        std::iter::once((everyone, everyone_may))
            .chain(
                permissions
                    .iter()
                    .filter(|known| known.grantee != SessionGrantee::Everyone)
                    .map(|known| (known.clone(), Some(known.access))),
            )
            .collect();
    let others = whom.not_named(&permissions);
    let for_others = permissions.clone();

    rsx! {
        div { class: "session-permissions",
            for (row , access) in rows {
                label { key: "{row.grantee:?}", class: "session-permission",
                    span { { row.grantee_name.clone() } }
                    select {
                        onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                        onchange: {
                            let permissions = permissions.clone();
                            move |event: FormEvent| {
                                let chosen = event.value();
                                let level = LEVELS.iter().find(|(name, _)| *name == chosen);
                                if let Some((_, access)) = level {
                                    onchange.call(with(&permissions, row.grantee, &row.grantee_name, *access));
                                }
                            }
                        },
                        for (name , level) in LEVELS {
                            option { value: name, selected: level == access, { level_label(name) } }
                        }
                    }
                }
            }
            if !others.is_empty() {
                select {
                    // Drawn anew once somebody was named, so that it offers
                    // the next.
                    key: "{for_others.len()}",
                    class: "session-permission-add",
                    aria_label: t!("remote.name_somebody").to_string(),
                    onkeydown: |event: Event<KeyboardData>| event.stop_propagation(),
                    onchange: {
                        let others = others.clone();
                        move |event: FormEvent| {
                            let chosen = event.value().parse::<usize>().ok().and_then(|at| others.get(at));
                            if let Some((grantee, name)) = chosen {
                                onchange.call(with(&for_others, *grantee, name, Some(SessionAccess::Team)));
                            }
                        }
                    },
                    option { value: "", selected: true, { t!("remote.name_somebody").to_string() } }
                    for (at , (_ , name)) in others.iter().enumerate() {
                        option { value: "{at}", { name.clone() } }
                    }
                }
            }
            small { class: "muted", { t!("remote.always_allowed").to_string() } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_named_twice() {
        let group = SessionGrantee::Group(uuid::Uuid::from_u128(1));
        let one = with(&[], group, "Band", Some(SessionAccess::Team));
        let changed = with(&one, group, "Band", Some(SessionAccess::Control));
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].access, SessionAccess::Control);
        assert!(with(&changed, group, "Band", None).is_empty());

        let whom = Whom {
            members: Vec::new(),
            groups: vec![
                GroupInfo {
                    uuid: uuid::Uuid::from_u128(1),
                    name: "Band".into(),
                    system: false,
                    member_count: 1,
                },
                GroupInfo {
                    uuid: uuid::Uuid::from_u128(2),
                    name: "Admins".into(),
                    system: true,
                    member_count: 1,
                },
            ],
        };
        assert_eq!(whom.not_named(&[]), [(group, "Band".to_string())]);
        assert!(whom.not_named(&one).is_empty());
    }
}
