//! Administering an organisation on a Cantara server: its members, groups,
//! invitations and libraries, and who may use which library.
//!
//! In the same program rather than a second front end (S7 of
//! `docs/specs/0008-server-version.md`), and through the same API every
//! client uses. What a user may not do the server refuses; this page only
//! leaves out what would be refused anyway.

use cantara_api::{
    AccountInfo, CreateGrant, CreateInvitation, CreateTenant, GrantInfo, Grantee, GroupInfo,
    GroupMemberInfo, GroupRole, ImportReport, ItemKind, LibraryInfo, MemberInfo, Role,
    SaveGroupMember, SaveLibrary, SaveUploadLimit, SessionPermission, TenantInfo, UploadLimit,
};
use dioxus::prelude::*;
use rust_i18n::t;
use uuid::Uuid;

use super::dialogs::{confirm_box, prompt_box};
use super::session_permissions::{SessionPermissions, Whom};
use crate::Route;
use crate::logic::server::{Client, ClientError, SAME_ORIGIN, client_for};
use crate::logic::settings::use_settings;
use crate::logic::states::LibraryRefresh;

/// Which server, and which organisation on it, the page administers.
#[derive(Clone, Copy, PartialEq)]
struct Target {
    instance: Uuid,
    tenant: Uuid,
}

impl Target {
    fn client(&self) -> Option<Client> {
        client_for(self.instance)
    }
}

/// Everything shown at once, fetched together and again after every change.
#[derive(Clone, PartialEq, Default)]
struct Overview {
    members: Vec<MemberInfo>,
    groups: Vec<GroupInfo>,
    invitations: Vec<cantara_api::InvitationInfo>,
    libraries: Vec<LibraryInfo>,
}

async fn overview(target: Target) -> Result<Overview, String> {
    let client = target
        .client()
        .ok_or_else(|| t!("settings.server_unknown").to_string())?;
    let error = |error: crate::logic::server::ClientError| error.to_string();
    Ok(Overview {
        members: client.members(target.tenant).await.map_err(error)?,
        groups: client.groups(target.tenant).await.map_err(error)?,
        invitations: client.invitations(target.tenant).await.unwrap_or_default(),
        libraries: client.libraries(target.tenant).await.map_err(error)?,
    })
}

#[component]
pub fn AdminPage() -> Element {
    let settings = use_settings();
    let nav = use_navigator();
    let instances: Vec<_> = settings.read().server_instances.to_vec();
    let mut chosen: Signal<Option<Uuid>> = use_signal(|| None);
    // An organisation picked here is administered, and no more than that: the
    // program goes on working with the libraries of its own.
    let picked: Signal<Option<Picked>> = use_signal(|| None);
    let instance = chosen()
        .and_then(|uuid| {
            instances
                .iter()
                .find(|instance| instance.uuid == uuid)
                .cloned()
        })
        .or_else(|| instances.first().cloned());
    let administered = instance.as_ref().and_then(|instance| {
        match picked().filter(|picked| picked.instance == instance.uuid) {
            Some(picked) => Some((picked.tenant.uuid, picked.tenant.name)),
            None => instance
                .tenant
                .map(|tenant| (tenant, instance.tenant_name.clone())),
        }
    });

    let shown = instance.as_ref().map(|instance| instance.uuid);

    rsx! {
        main { class: "container admin-page",
            nav {
                ul {
                    li {
                        button {
                            class: "secondary smaller-buttons",
                            onclick: move |_| { nav.push(Route::Selection {}); },
                            { t!("admin.back").to_string() }
                        }
                    }
                }
                ul { li { strong { { t!("admin.title").to_string() } } } }
            }
            if instances.len() > 1 {
                select {
                    onchange: move |event| chosen.set(Uuid::parse_str(&event.value()).ok()),
                    for option in instances.clone() {
                        option { value: "{option.uuid}", { format!("{} — {}", option.name, option.tenant_name) } }
                    }
                }
            }
            match instance {
                None => rsx! { p { { t!("admin.no_server").to_string() } } },
                Some(instance) => rsx! {
                    Organisations {
                        key: "organisations-{instance.uuid}",
                        instance: instance.uuid,
                        administered: administered.as_ref().map(|(tenant, _)| *tenant),
                        picked,
                    }
                    if let Some((tenant, name)) = administered {
                        // Another organisation is another page: nothing typed
                        // for one is to end up in the other.
                        AdminContent {
                            key: "{instance.uuid}-{tenant}",
                            target: Target { instance: instance.uuid, tenant },
                            name: format!("{} — {}", instance.name, name),
                        }
                    }
                },
            }
            for uuid in shown {
                Accounts { key: "accounts-{uuid}", instance: uuid }
            }
        }
    }
}

/// An organisation chosen on the page, in place of the program's own.
#[derive(Clone, PartialEq)]
struct Picked {
    instance: Uuid,
    tenant: TenantInfo,
}

/// The organisations a user administers on a server, and what the server is
/// set up for.
#[derive(Clone, PartialEq)]
struct Administered {
    tenants: Vec<TenantInfo>,
    /// Whether they may create further ones.
    may_create: bool,
    /// Whether the server takes itself to have only one.
    single_tenant: bool,
}

async fn administered_on(instance: Uuid) -> Result<Administered, String> {
    let client = client_for(instance).ok_or_else(|| t!("settings.server_unknown").to_string())?;
    let me = client.me().await.map_err(|error| error.to_string())?;
    let info = client.info().await.map_err(|error| error.to_string())?;
    Ok(Administered {
        tenants: me
            .tenants
            .into_iter()
            .filter(|membership| membership.is_admin)
            .map(|membership| membership.tenant)
            .collect(),
        may_create: me.user.is_server_admin,
        single_tenant: info.single_tenant,
    })
}

/// The name as it can stand in an address, which is what the server asks for
/// beside it: `Gemeinde Süd` becomes `gemeinde-sued`.
fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    for character in name.to_lowercase().chars() {
        match character {
            'a'..='z' | '0'..='9' => slug.push(character),
            'ä' => slug.push_str("ae"),
            'ö' => slug.push_str("oe"),
            'ü' => slug.push_str("ue"),
            'ß' => slug.push_str("ss"),
            _ if slug.is_empty() || slug.ends_with('-') => {}
            _ => slug.push('-'),
        }
    }
    // As long as the server takes, all of it ASCII by now.
    slug.truncate(64);
    slug.trim_end_matches('-').to_string()
}

fn tenant_error(error: ClientError) -> String {
    match error {
        ClientError::Refused { status: 409, .. } => t!("admin.tenant_slug_taken").to_string(),
        other => other.to_string(),
    }
}

/// The organisations of a server: which one the page administers, their names,
/// and for whoever runs the server a way to create another.
///
/// Nothing is shown to somebody who administers a single one and may not
/// create any.
#[component]
fn Organisations(
    instance: Uuid,
    administered: Option<Uuid>,
    picked: Signal<Option<Picked>>,
) -> Element {
    let mut settings = use_settings();
    let mut generation = use_signal(|| 0u32);
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let data = use_resource(move || async move {
        let _ = generation();
        administered_on(instance).await
    });
    let mut name = use_signal(String::new);
    // Follows the name until somebody types one.
    let mut slug: Signal<Option<String>> = use_signal(|| None);

    // The name the program knows its own organisation by, or, where it has
    // none yet, the organisation itself.
    let mut remember = move |tenant: &TenantInfo| {
        let own = settings
            .peek()
            .server_instance(instance)
            .and_then(|instance| instance.tenant);
        if own.is_none() || own == Some(tenant.uuid) {
            settings
                .write()
                .set_server_tenant(instance, tenant.uuid, tenant.name.clone());
        }
    };

    let create = move |event: Event<FormData>| {
        event.prevent_default();
        let request = CreateTenant {
            name: name().trim().to_string(),
            slug: slug().unwrap_or_else(|| slug_of(&name())),
        };
        spawn(async move {
            let Some(client) = client_for(instance) else {
                return;
            };
            match client.create_tenant(&request).await {
                Ok(tenant) => {
                    name.set(String::new());
                    slug.set(None);
                    message.set(Some(
                        t!("admin.tenant_created", name = tenant.name).to_string(),
                    ));
                    remember(&tenant);
                    picked.set(Some(Picked { instance, tenant }));
                }
                Err(error) => message.set(Some(tenant_error(error))),
            }
            generation += 1;
        });
    };

    let rename = move |tenant: TenantInfo| {
        spawn(async move {
            let Some(name) =
                prompt_box(t!("admin.tenant_name").to_string(), tenant.name.clone()).await
            else {
                return;
            };
            let Some(client) = client_for(instance) else {
                return;
            };
            // The short name stays: it is part of the addresses of the
            // organisation's login providers.
            let request = CreateTenant {
                name,
                slug: tenant.slug,
            };
            match client.update_tenant(tenant.uuid, &request).await {
                Ok(tenant) => {
                    message.set(None);
                    remember(&tenant);
                    if administered == Some(tenant.uuid) {
                        picked.set(Some(Picked { instance, tenant }));
                    }
                }
                Err(error) => message.set(Some(tenant_error(error))),
            }
            generation += 1;
        });
    };

    let shown = match data.read().clone() {
        // What went wrong is said further down as well, where there is an
        // organisation to administer.
        None => return rsx! {},
        Some(Err(error)) if administered.is_none() => return rsx! { p { { error } } },
        Some(Err(_)) => return rsx! {},
        Some(Ok(shown)) => shown,
    };
    if !shown.may_create && shown.tenants.len() < 2 {
        return rsx! {
            if administered.is_none() {
                p { { t!("admin.no_tenant").to_string() } }
            }
        };
    }
    rsx! {
        section { class: "admin-organisations",
            h4 { { t!("admin.tenants").to_string() } }
            if let Some(message) = message() {
                p { role: "status", class: "admin-message", { message } }
            }
            if shown.tenants.is_empty() {
                p { { t!("admin.tenants_none").to_string() } }
            }
            table {
                tbody {
                    for tenant in shown.tenants.clone() {
                        tr { key: "{tenant.uuid}",
                            td {
                                if administered == Some(tenant.uuid) {
                                    strong { aria_current: "true", { tenant.name.clone() } }
                                } else {
                                    { tenant.name.clone() }
                                }
                                br {}
                                small { class: "muted", { tenant.slug.clone() } }
                            }
                            td { style: "text-align: end",
                                if administered != Some(tenant.uuid) {
                                    button {
                                        class: "smaller-buttons",
                                        onclick: {
                                            let tenant = tenant.clone();
                                            move |_| {
                                                message.set(None);
                                                picked.set(Some(Picked { instance, tenant: tenant.clone() }));
                                            }
                                        },
                                        { t!("admin.open").to_string() }
                                    }
                                    " "
                                }
                                button {
                                    class: "secondary smaller-buttons",
                                    onclick: move |_| rename(tenant.clone()),
                                    { t!("admin.tenant_rename").to_string() }
                                }
                            }
                        }
                    }
                }
            }
            if shown.may_create {
                details { open: shown.tenants.is_empty(),
                    summary { { t!("admin.tenant_add").to_string() } }
                    if shown.single_tenant {
                        p { class: "muted", { t!("admin.tenant_single").to_string() } }
                    }
                    form { onsubmit: create,
                        div { class: "grid",
                            label {
                                { t!("admin.tenant_name").to_string() }
                                input { required: true, value: name(), oninput: move |event| name.set(event.value()) }
                            }
                            label {
                                { t!("admin.tenant_slug").to_string() }
                                input {
                                    required: true,
                                    maxlength: 64,
                                    title: t!("admin.tenant_slug_hint").to_string(),
                                    pattern: "[a-z0-9\\-]+",
                                    value: slug().unwrap_or_else(|| slug_of(&name())),
                                    oninput: move |event| slug.set(Some(event.value()).filter(|slug| !slug.is_empty())),
                                }
                            }
                        }
                        button { r#type: "submit", { t!("admin.tenant_create").to_string() } }
                    }
                }
            }
        }
        hr {}
    }
}

#[component]
fn AdminContent(target: Target, name: String) -> Element {
    let mut generation = use_signal(|| 0u32);
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let data = use_resource(move || async move {
        let _ = generation();
        overview(target).await
    });

    // Runs a change, says how it went, and fetches everything again.
    let act = move |change: std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Option<String>, String>>>,
    >| {
        spawn(async move {
            match change.await {
                Ok(note) => message.set(note),
                Err(error) => message.set(Some(error)),
            }
            generation += 1;
        });
    };

    let add_library = move |_| {
        act(Box::pin(async move {
            let Some(name) = prompt_box(t!("admin.library_name").to_string(), String::new()).await
            else {
                return Ok(None);
            };
            let client = target
                .client()
                .ok_or_else(|| t!("settings.server_unknown").to_string())?;
            client
                .create_library(
                    target.tenant,
                    &SaveLibrary {
                        name,
                        description: String::new(),
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
            Ok(None)
        }));
    };

    let add_group = move |_| {
        act(Box::pin(async move {
            let Some(name) = prompt_box(t!("admin.group_name").to_string(), String::new()).await
            else {
                return Ok(None);
            };
            let client = target
                .client()
                .ok_or_else(|| t!("settings.server_unknown").to_string())?;
            client
                .create_group(target.tenant, &name)
                .await
                .map_err(|error| error.to_string())?;
            Ok(None)
        }));
    };

    let mut invite_email = use_signal(String::new);
    let mut invite_group: Signal<Option<Uuid>> = use_signal(|| None);
    let mut invite_manager = use_signal(|| false);
    let mut invitation_link: Signal<Option<String>> = use_signal(|| None);
    let mut invitation_mailed = use_signal(|| false);
    let invite = move |event: Event<FormData>| {
        event.prevent_default();
        let email = invite_email();
        let request = CreateInvitation {
            email,
            group: invite_group(),
            role: if invite_manager() {
                GroupRole::Manager
            } else {
                GroupRole::Member
            },
        };
        spawn(async move {
            let Some(client) = target.client() else {
                return;
            };
            match client.invite(target.tenant, &request).await {
                Ok(created) => {
                    invitation_mailed.set(created.mailed);
                    invitation_link.set(created.link);
                    invite_email.set(String::new());
                    message.set(None);
                }
                Err(error) => message.set(Some(error.to_string())),
            }
            generation += 1;
        });
    };

    let overview = data.read().clone();
    rsx! {
        h3 { { name } }
        if let Some(message) = message() {
            p { role: "status", class: "admin-message", { message } }
        }
        match overview {
            None => rsx! { p { aria_busy: "true", { t!("settings.server_asking").to_string() } } },
            Some(Err(error)) => rsx! { p { { error } } },
            Some(Ok(overview)) => rsx! {
                // ── Libraries ───────────────────────────────────────────
                section {
                    h4 { { t!("admin.libraries").to_string() } }
                    for library in overview.libraries.clone() {
                        LibraryAdmin {
                            key: "{library.uuid}",
                            target,
                            library: library,
                            members: overview.members.clone(),
                            groups: overview.groups.clone(),
                            generation,
                            message,
                        }
                    }
                    button { class: "smaller-buttons", onclick: add_library, { t!("admin.library_add").to_string() } }
                }
                hr {}
                // ── Members ─────────────────────────────────────────────
                section {
                    h4 { { t!("admin.members").to_string() } }
                    table {
                        thead { tr {
                            th { { t!("admin.member_name").to_string() } }
                            th { { t!("admin.member_email").to_string() } }
                            th { { t!("admin.member_admin").to_string() } }
                            th {}
                        } }
                        tbody {
                            for member in overview.members.clone() {
                                tr { key: "{member.user.uuid}",
                                    td { { member.user.display_name.clone() } }
                                    td { { member.user.email.clone() } }
                                    td {
                                        input {
                                            r#type: "checkbox",
                                            role: "switch",
                                            checked: member.is_admin,
                                            onchange: {
                                                let user = member.user.uuid;
                                                move |event: Event<FormData>| {
                                                    let wanted = event.checked();
                                                    act(Box::pin(async move {
                                                        let client = target.client().ok_or_else(|| t!("settings.server_unknown").to_string())?;
                                                        client.set_admin(target.tenant, user, wanted).await.map_err(|error| error.to_string())?;
                                                        Ok(None)
                                                    }));
                                                }
                                            },
                                        }
                                    }
                                    td {
                                        a {
                                            href: "#",
                                            onclick: {
                                                let user = member.user.uuid;
                                                let name = member.user.display_name;
                                                move |event: Event<MouseData>| {
                                                    event.prevent_default();
                                                    let name = name.clone();
                                                    act(Box::pin(async move {
                                                        if !confirm_box(t!("admin.member_remove_confirm", name = name).to_string()).await {
                                                            return Ok(None);
                                                        }
                                                        let client = target.client().ok_or_else(|| t!("settings.server_unknown").to_string())?;
                                                        client.remove_member(target.tenant, user).await.map_err(|error| error.to_string())?;
                                                        Ok(None)
                                                    }));
                                                }
                                            },
                                            { t!("admin.remove").to_string() }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                hr {}
                // ── Invitations ─────────────────────────────────────────
                section {
                    h4 { { t!("admin.invitations").to_string() } }
                    form { onsubmit: invite,
                        fieldset { role: "group",
                            input {
                                r#type: "email",
                                required: true,
                                placeholder: t!("admin.member_email").to_string(),
                                value: invite_email(),
                                oninput: move |event| invite_email.set(event.value()),
                            }
                            select {
                                onchange: move |event| invite_group.set(Uuid::parse_str(&event.value()).ok()),
                                option { value: "", { t!("admin.invite_no_group").to_string() } }
                                for group in overview.groups.iter().filter(|group| !group.system).cloned() {
                                    option { value: "{group.uuid}", { group.name.clone() } }
                                }
                            }
                            button { r#type: "submit", { t!("admin.invite").to_string() } }
                        }
                        if invite_group().is_some() {
                            label {
                                input {
                                    r#type: "checkbox",
                                    checked: invite_manager(),
                                    onchange: move |event| invite_manager.set(event.checked()),
                                }
                                { t!("admin.invite_as_manager").to_string() }
                            }
                        }
                    }
                    if let Some(link) = invitation_link() {
                        p {
                            if invitation_mailed() {
                                { t!("admin.invitation_mailed").to_string() }
                                br {}
                            }
                            { t!("admin.invitation_link").to_string() }
                            br {}
                            code { { link } }
                        }
                    }
                    ul {
                        for invitation in overview.invitations.clone() {
                            li { key: "{invitation.uuid}",
                                {
                                    format!(
                                        "{}{} — {} {}",
                                        invitation.email,
                                        invitation.group.as_ref().map(|group| format!(" ({})", group.name)).unwrap_or_default(),
                                        t!("admin.invitation_until"),
                                        invitation.expires_at.format("%d.%m.%Y"),
                                    )
                                }
                                " "
                                a {
                                    href: "#",
                                    onclick: {
                                        let uuid = invitation.uuid;
                                        move |event: Event<MouseData>| {
                                            event.prevent_default();
                                            act(Box::pin(async move {
                                                let client = target.client().ok_or_else(|| t!("settings.server_unknown").to_string())?;
                                                client.withdraw_invitation(target.tenant, uuid).await.map_err(|error| error.to_string())?;
                                                Ok(None)
                                            }));
                                        }
                                    },
                                    { t!("admin.withdraw").to_string() }
                                }
                            }
                        }
                    }
                }
                hr {}
                // ── Groups ──────────────────────────────────────────────
                section {
                    h4 { { t!("admin.groups").to_string() } }
                    for group in overview.groups.clone() {
                        GroupAdmin { key: "{group.uuid}", target, group: group, members: overview.members.clone(), generation, message }
                    }
                    button { class: "smaller-buttons", onclick: add_group, { t!("admin.group_add").to_string() } }
                }
                hr {}
                DefaultPermissions {
                    target,
                    whom: Whom { members: overview.members.clone(), groups: overview.groups.clone() },
                }
                hr {}
                UploadLimits { target }
                hr {}
                OidcProviders { target }
            },
        }
    }
}

/// What members may do with a presentation where whoever shares it says
/// nothing else.
#[component]
fn DefaultPermissions(target: Target, whom: Whom) -> Element {
    let mut permissions: Signal<Option<Vec<SessionPermission>>> = use_signal(|| None);
    let mut problem: Signal<Option<String>> = use_signal(|| None);
    use_future(move || async move {
        let Some(client) = target.client() else {
            return;
        };
        match client.session_permissions(target.tenant, None).await {
            Ok(now) => permissions.set(Some(now)),
            Err(error) => problem.set(Some(error.to_string())),
        }
    });
    let save = move |wanted: Vec<SessionPermission>| {
        permissions.set(Some(wanted.clone()));
        spawn(async move {
            let Some(client) = target.client() else {
                return;
            };
            match client
                .save_session_permissions(target.tenant, None, &wanted)
                .await
            {
                Ok(now) => {
                    problem.set(None);
                    permissions.set(Some(now));
                }
                Err(error) => problem.set(Some(error.to_string())),
            }
        });
    };
    rsx! {
        section { id: "default-permissions",
            h4 { { t!("admin.presentations").to_string() } }
            p { class: "muted", { t!("admin.presentations_help").to_string() } }
            if let Some(permissions) = permissions() {
                SessionPermissions { permissions, whom, onchange: save }
            }
            if let Some(problem) = problem() {
                p { role: "alert", { problem } }
            }
        }
    }
}

#[component]
fn GroupAdmin(
    target: Target,
    group: GroupInfo,
    members: Vec<MemberInfo>,
    generation: Signal<u32>,
    message: Signal<Option<String>>,
) -> Element {
    let uuid = group.uuid;
    let mut inner = use_signal(|| 0u32);
    let people = use_resource(move || async move {
        let _ = inner();
        let _ = generation();
        match target.client() {
            Some(client) => client
                .group_members(target.tenant, uuid)
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        }
    });
    let run = move |change: std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), crate::logic::server::ClientError>>>,
    >| {
        spawn(async move {
            if let Err(error) = change.await {
                message.set(Some(error.to_string()));
            }
            inner += 1;
        });
    };
    let in_group: Vec<GroupMemberInfo> = people.read().clone().unwrap_or_default();
    let outside: Vec<MemberInfo> = members
        .iter()
        .filter(|member| {
            !in_group
                .iter()
                .any(|inside| inside.user.uuid == member.user.uuid)
        })
        .cloned()
        .collect();

    rsx! {
        details {
            summary {
                { format!("{} ({})", group.name, group.member_count) }
                if group.system { small { class: "muted", { format!(" — {}", t!("admin.group_admins")) } } }
            }
            ul {
                for person in in_group.clone() {
                    li { key: "{person.user.uuid}",
                        { person.user.display_name.clone() }
                        if person.role == GroupRole::Manager { small { class: "muted", { format!(" ({})", t!("admin.manager")) } } }
                        " "
                        a {
                            href: "#",
                            onclick: {
                                let user = person.user.uuid;
                                move |event: Event<MouseData>| {
                                    event.prevent_default();
                                    run(Box::pin(async move {
                                        match target.client() {
                                            Some(client) => client.remove_group_member(target.tenant, uuid, user).await,
                                            None => Ok(()),
                                        }
                                    }));
                                }
                            },
                            { t!("admin.remove").to_string() }
                        }
                    }
                }
            }
            if !outside.is_empty() {
                select {
                    onchange: {
                        move |event: Event<FormData>| {
                            let Ok(user) = Uuid::parse_str(&event.value()) else { return };
                            run(Box::pin(async move {
                                match target.client() {
                                    Some(client) => client.save_group_member(target.tenant, uuid, &SaveGroupMember { user, role: GroupRole::Member }).await,
                                    None => Ok(()),
                                }
                            }));
                        }
                    },
                    option { value: "", selected: true, { t!("admin.group_add_member").to_string() } }
                    for member in outside {
                        option { value: "{member.user.uuid}", { member.user.display_name.clone() } }
                    }
                }
            }
            if !group.system {
                a {
                    href: "#",
                    onclick: {
                        let name = group.name;
                        let mut generation = generation;
                        move |event: Event<MouseData>| {
                            event.prevent_default();
                            let name = name.clone();
                            spawn(async move {
                                if !confirm_box(t!("admin.group_delete_confirm", name = name).to_string()).await {
                                    return;
                                }
                                if let Some(client) = target.client()
                                    && let Err(error) = client.delete_group(target.tenant, uuid).await
                                {
                                    message.set(Some(error.to_string()));
                                }
                                generation += 1;
                            });
                        }
                    },
                    { t!("admin.group_delete").to_string() }
                }
            }
        }
    }
}

fn role_label(role: Role) -> String {
    match role {
        Role::Read => t!("admin.role_read").to_string(),
        Role::Write => t!("admin.role_write").to_string(),
        Role::Manage => t!("admin.role_manage").to_string(),
    }
}

/// Puts a file into a library. An archive is unpacked there, unless it is a
/// translation of the Bible, whose books would each become one of their own.
async fn upload_file(
    client: &Client,
    tenant: Uuid,
    library: Uuid,
    file: &dioxus::html::FileData,
) -> Result<(), String> {
    let name = file.name();
    let bytes = file.read_bytes().await.map_err(|error| error.to_string())?;
    let bible =
        crate::logic::bible::prepare_if_bible(&name, &bytes).map_err(|error| error.to_string())?;
    let import = bible.is_none() && name.to_lowercase().ends_with(".zip");
    let (name, bytes) = bible.unwrap_or_else(|| (name, bytes.to_vec()));
    let answer = client
        .upload(tenant, library, &name, bytes, import)
        .await
        .map_err(|error| error.to_string())?;
    if import
        && let Ok(report) = serde_json::from_value::<ImportReport>(answer)
        && report.created + report.new_versions + report.unchanged == 0
    {
        return Err(t!("detail.add_unknown_kind").to_string());
    }
    Ok(())
}

#[component]
fn LibraryAdmin(
    target: Target,
    library: LibraryInfo,
    members: Vec<MemberInfo>,
    groups: Vec<GroupInfo>,
    generation: Signal<u32>,
    message: Signal<Option<String>>,
) -> Element {
    let uuid = library.uuid;
    let mut inner = use_signal(|| 0u32);
    let grants = use_resource(move || async move {
        let _ = inner();
        match target.client() {
            Some(client) => client
                .grants(target.tenant, "library", uuid)
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        }
    });
    let mut uploading = use_signal(|| false);
    let mut library_refresh: LibraryRefresh = use_context();
    let mut settings = use_settings();
    let offered = library.clone();
    let mut grantee: Signal<Option<Grantee>> = use_signal(|| None);
    let mut role = use_signal(|| Role::Read);

    let upload = move |files: Vec<dioxus::html::FileData>| {
        let offered = offered.clone();
        async move {
            if files.is_empty() {
                return;
            }
            let Some(client) = target.client() else {
                return;
            };
            uploading.set(true);
            let mut stored = 0;
            let mut problems = Vec::new();
            for file in files {
                let name = file.name();
                match upload_file(&client, target.tenant, uuid, &file).await {
                    Ok(()) => stored += 1,
                    Err(error) => problems.push(format!("{name}: {error}")),
                }
            }
            uploading.set(false);
            message.set(Some(if problems.is_empty() {
                t!("admin.uploaded", count = stored).to_string()
            } else {
                problems.join("; ")
            }));
            if stored > 0 {
                // The web build uses every library of its organisation, but
                // knows only those there were when it was loaded. That of
                // another one is administered here and no more.
                let new_here = target.instance == SAME_ORIGIN
                    && settings
                        .peek()
                        .server_instance(SAME_ORIGIN)
                        .is_some_and(|instance| instance.tenant == Some(target.tenant))
                    && !settings.peek().uses_server_library(target.instance, uuid);
                if new_here {
                    let mut settings = settings.write();
                    settings.use_server_library(target.instance, target.tenant, &offered, true);
                    settings.save();
                }
                library_refresh.request();
            }
            let mut generation = generation;
            generation += 1;
        }
    };

    let add_grant = move |_| {
        let Some(grantee) = grantee() else { return };
        let request = CreateGrant {
            grantee,
            role: role(),
        };
        spawn(async move {
            if let Some(client) = target.client()
                && let Err(error) = client.grant(target.tenant, "library", uuid, &request).await
            {
                message.set(Some(error.to_string()));
            }
            inner += 1;
        });
    };

    let listed: Vec<GrantInfo> = grants.read().clone().unwrap_or_default();
    let manage = library.role == Role::Manage;
    rsx! {
        article { class: "listed-article",
            h6 {
                { library.name.clone() }
                small { class: "muted", { format!(" — {}", t!("settings.server_library_count", count = library.item_count)) } }
            }
            if library.role >= Role::Write {
                label {
                    { t!("admin.upload").to_string() }
                    crate::components::file_input::FileInput {
                        multiple: true,
                        disabled: uploading(),
                        onfiles: upload,
                    }
                }
                if uploading() { p { aria_busy: "true", { t!("admin.uploading").to_string() } } }
            }
            if manage {
                p { small { { t!("admin.grants").to_string() } } }
                ul {
                    for grant in listed {
                        li { key: "{grant.uuid}",
                            { format!("{} — {}", grant.grantee_name, role_label(grant.role)) }
                            " "
                            a {
                                href: "#",
                                onclick: {
                                    let grant_uuid = grant.uuid;
                                    move |event: Event<MouseData>| {
                                        event.prevent_default();
                                        spawn(async move {
                                            if let Some(client) = target.client()
                                                && let Err(error) = client.revoke_grant(target.tenant, "library", uuid, grant_uuid).await
                                            {
                                                message.set(Some(error.to_string()));
                                            }
                                            inner += 1;
                                        });
                                    }
                                },
                                { t!("admin.remove").to_string() }
                            }
                        }
                    }
                }
                fieldset { role: "group",
                    select {
                        onchange: move |event| {
                            let value = event.value();
                            grantee.set(match value.split_once(':') {
                                Some(("user", id)) => Uuid::parse_str(id).ok().map(Grantee::User),
                                Some(("group", id)) => Uuid::parse_str(id).ok().map(Grantee::Group),
                                _ => None,
                            });
                        },
                        option { value: "", { t!("admin.grant_to").to_string() } }
                        for group in groups.iter().filter(|group| !group.system).cloned() {
                            option { value: "group:{group.uuid}", { format!("{} ({})", group.name, t!("admin.group")) } }
                        }
                        for member in members.clone() {
                            option { value: "user:{member.user.uuid}", { member.user.display_name.clone() } }
                        }
                    }
                    select {
                        onchange: move |event| role.set(match event.value().as_str() {
                            "write" => Role::Write,
                            "manage" => Role::Manage,
                            _ => Role::Read,
                        }),
                        option { value: "read", { role_label(Role::Read) } }
                        option { value: "write", { role_label(Role::Write) } }
                        option { value: "manage", { role_label(Role::Manage) } }
                    }
                    button { onclick: add_grant, disabled: grantee().is_none(), { t!("admin.grant").to_string() } }
                }
                a {
                    href: "#",
                    class: "secondary",
                    onclick: {
                        let name = library.name;
                        let mut generation = generation;
                        move |event: Event<MouseData>| {
                            event.prevent_default();
                            let name = name.clone();
                            spawn(async move {
                                if !confirm_box(t!("admin.library_delete_confirm", name = name).to_string()).await {
                                    return;
                                }
                                if let Some(client) = target.client()
                                    && let Err(error) = client.delete_library(target.tenant, uuid).await
                                {
                                    message.set(Some(error.to_string()));
                                }
                                generation += 1;
                            });
                        }
                    },
                    { t!("admin.library_delete").to_string() }
                }
            }
        }
    }
}

/// The organisation's own OpenID Connect providers: its people log in through
/// their own directory, and — where wanted — become members by doing so.
#[component]
fn OidcProviders(target: Target) -> Element {
    use cantara_api::SaveTenantOidcProvider;

    let mut generation = use_signal(|| 0u32);
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let providers = use_resource(move || async move {
        let _ = generation();
        match target.client() {
            Some(client) => client
                .oidc_providers(target.tenant)
                .await
                .map_err(|error| error.to_string()),
            None => Err(t!("settings.server_unknown").to_string()),
        }
    });
    let mut name = use_signal(String::new);
    let mut slug = use_signal(String::new);
    let mut issuer = use_signal(String::new);
    let mut client_id = use_signal(String::new);
    let mut client_secret = use_signal(String::new);
    let mut auto_join = use_signal(|| false);

    let add = move |event: Event<FormData>| {
        event.prevent_default();
        let request = SaveTenantOidcProvider {
            slug: slug(),
            name: name(),
            issuer: issuer(),
            client_id: client_id(),
            client_secret: Some(client_secret()).filter(|secret| !secret.is_empty()),
            auto_join: auto_join(),
        };
        spawn(async move {
            let Some(client) = target.client() else {
                return;
            };
            match client.create_oidc_provider(target.tenant, &request).await {
                Ok(_) => {
                    for mut field in [name, slug, issuer, client_id, client_secret] {
                        field.set(String::new());
                    }
                    auto_join.set(false);
                    message.set(None);
                }
                Err(error) => message.set(Some(error.to_string())),
            }
            generation += 1;
        });
    };

    rsx! {
        section {
            h4 { { t!("admin.oidc").to_string() } }
            p { class: "muted", { t!("admin.oidc_description").to_string() } }
            match providers.read().clone() {
                None => rsx! { p { aria_busy: "true" } },
                Some(Err(error)) => rsx! { p { { error } } },
                Some(Ok(providers)) => rsx! {
                    for provider in providers {
                        article { key: "{provider.uuid}", class: "listed-article",
                            h6 { { provider.name.clone() } }
                            small {
                                { format!("{} · {}", provider.issuer, provider.client_id) }
                                if provider.auto_join { { format!(" · {}", t!("admin.oidc_auto_join_short")) } }
                                br {}
                                { format!("{} {}", t!("admin.oidc_redirect"), provider.redirect_uri) }
                                br {}
                                { format!("{} {}", t!("admin.oidc_login_path"), provider.login_path) }
                            }
                            br {}
                            a {
                                href: "#",
                                onclick: {
                                    let uuid = provider.uuid;
                                    let provider_name = provider.name;
                                    move |event: Event<MouseData>| {
                                        event.prevent_default();
                                        let provider_name = provider_name.clone();
                                        spawn(async move {
                                            if !confirm_box(t!("admin.oidc_delete_confirm", name = provider_name).to_string()).await {
                                                return;
                                            }
                                            if let Some(client) = target.client()
                                                && let Err(error) = client.delete_oidc_provider(target.tenant, uuid).await
                                            {
                                                message.set(Some(error.to_string()));
                                            }
                                            generation += 1;
                                        });
                                    }
                                },
                                { t!("admin.remove").to_string() }
                            }
                        }
                    }
                },
            }
            form { onsubmit: add,
                div { class: "grid",
                    input { placeholder: t!("admin.oidc_name").to_string(), required: true, value: name(), oninput: move |event| name.set(event.value()) }
                    input { placeholder: t!("admin.oidc_slug").to_string(), required: true, value: slug(), oninput: move |event| slug.set(event.value()) }
                }
                input { r#type: "url", placeholder: t!("admin.oidc_issuer").to_string(), required: true, value: issuer(), oninput: move |event| issuer.set(event.value()) }
                div { class: "grid",
                    input { placeholder: t!("admin.oidc_client_id").to_string(), required: true, value: client_id(), oninput: move |event| client_id.set(event.value()) }
                    input { r#type: "password", placeholder: t!("admin.oidc_client_secret").to_string(), value: client_secret(), oninput: move |event| client_secret.set(event.value()) }
                }
                label {
                    input { r#type: "checkbox", checked: auto_join(), onchange: move |event| auto_join.set(event.checked()) }
                    { t!("admin.oidc_auto_join").to_string() }
                }
                button { r#type: "submit", class: "smaller-buttons", { t!("admin.oidc_add").to_string() } }
            }
            if let Some(message) = message() {
                p { role: "status", { message } }
            }
        }
    }
}

const MEGABYTE: f64 = 1024.0 * 1024.0;

/// A size as it stands in the field for it: in megabytes, without zeros
/// nobody typed.
fn in_megabytes(bytes: u64) -> String {
    let text = format!("{:.3}", bytes as f64 / MEGABYTE);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What was typed in such a field: nothing for the default, or a size, which
/// the server then holds against what it takes.
fn typed_megabytes(typed: &str) -> Result<Option<u64>, ()> {
    let typed = typed.trim().replace(',', ".");
    if typed.is_empty() {
        return Ok(None);
    }
    match typed.parse::<f64>() {
        Ok(size) if size > 0.0 && size.is_finite() => {
            Ok(Some(((size * MEGABYTE).round() as u64).max(1)))
        }
        _ => Err(()),
    }
}

/// The presentation files of some formats.
fn presentation_files(formats: &str) -> String {
    format!(
        "{} ({formats})",
        t!("settings.source_type.presentation_files")
    )
}

/// What the settings call the sources of a kind.
fn kind_label(kind: ItemKind) -> String {
    match kind {
        ItemKind::Song => t!("settings.source_type.songs"),
        ItemKind::Image => t!("settings.source_type.pictures"),
        ItemKind::Video => t!("settings.source_type.videos"),
        // Formats of the same thing, which the server gives a limit each.
        ItemKind::Pdf => return presentation_files("PDF"),
        ItemKind::Presentation => return presentation_files("PowerPoint, LibreOffice"),
        ItemKind::Markdown => t!("settings.source_type.markdown"),
        ItemKind::Bible => t!("bible.title"),
        ItemKind::Other => return kind.as_str().to_string(),
    }
    .to_string()
}

/// How large a file of each kind may be in the organisation.
#[component]
fn UploadLimits(target: Target) -> Element {
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let mut limits: Signal<Vec<UploadLimit>> = use_signal(Vec::new);
    // What stands in the fields, in the order of the limits.
    let mut typed: Signal<Vec<String>> = use_signal(Vec::new);
    let mut show = move |loaded: Vec<UploadLimit>| {
        typed.set(
            loaded
                .iter()
                .map(|limit| limit.bytes.map(in_megabytes).unwrap_or_default())
                .collect(),
        );
        limits.set(loaded);
    };
    use_future(move || async move {
        let Some(client) = target.client() else {
            return;
        };
        match client.upload_limits(target.tenant).await {
            Ok(loaded) => show(loaded),
            // A server from before there were limits.
            Err(ClientError::Refused { status: 404, .. }) => {}
            Err(error) => message.set(Some(error.to_string())),
        }
    });

    let save = move |event: Event<FormData>| {
        event.prevent_default();
        let mut wanted = Vec::new();
        for (limit, typed) in limits.peek().iter().zip(typed.peek().iter()) {
            // The browser has refused anything else already.
            let Ok(bytes) = typed_megabytes(typed) else {
                return;
            };
            wanted.push(SaveUploadLimit {
                kind: limit.kind,
                bytes,
            });
        }
        spawn(async move {
            let Some(client) = target.client() else {
                return;
            };
            match client.save_upload_limits(target.tenant, &wanted).await {
                Ok(saved) => {
                    show(saved);
                    message.set(Some(t!("detail.saved").to_string()));
                }
                Err(error) => message.set(Some(error.to_string())),
            }
        });
    };

    rsx! {
        if !limits.read().is_empty() || message.read().is_some() {
            section { class: "admin-upload-limits",
                h4 { { t!("admin.limits").to_string() } }
                p { class: "muted", { t!("admin.limits_description").to_string() } }
                form { onsubmit: save,
                    for (index , limit) in limits().into_iter().enumerate() {
                        label { key: "{limit.kind.as_str()}",
                            { kind_label(limit.kind) }
                            input {
                                r#type: "number",
                                min: "0.001",
                                max: in_megabytes(limit.most_bytes),
                                step: "any",
                                placeholder: in_megabytes(limit.default_bytes),
                                value: typed.read().get(index).cloned().unwrap_or_default(),
                                oninput: move |event| {
                                    if let Some(field) = typed.write().get_mut(index) {
                                        *field = event.value();
                                    }
                                },
                            }
                            small {
                                {
                                    t!(
                                        "admin.limits_range",
                                        default = format!("{} MB", in_megabytes(limit.default_bytes)),
                                        most = format!("{} MB", in_megabytes(limit.most_bytes))
                                    ).to_string()
                                }
                            }
                        }
                    }
                    button { r#type: "submit", class: "smaller-buttons", { t!("detail.save").to_string() } }
                }
                if let Some(message) = message() {
                    p { role: "status", { message } }
                }
            }
        }
    }
}

/// The accounts of a server, for whoever runs it, and nothing for anybody
/// else.
#[component]
fn Accounts(instance: Uuid) -> Element {
    let mut generation = use_signal(|| 0u32);
    let mut message: Signal<Option<String>> = use_signal(|| None);
    let mut password_link: Signal<Option<String>> = use_signal(|| None);
    let data = use_resource(move || async move {
        let _ = generation();
        let client = client_for(instance)?;
        let me = client.me().await.ok()?.user;
        if !me.is_server_admin {
            return None;
        }
        // Nothing either on a server from before there was such a list.
        Some((me.uuid, client.accounts().await.ok()?))
    });

    let disable = move |account: AccountInfo| {
        spawn(async move {
            let disabled = !account.disabled;
            if disabled
                && !confirm_box(
                    t!(
                        "admin.account_disable_confirm",
                        name = account.user.display_name
                    )
                    .to_string(),
                )
                .await
            {
                return;
            }
            let Some(client) = client_for(instance) else {
                return;
            };
            let changed = client.disable_account(account.user.uuid, disabled).await;
            message.set(changed.err().map(|error| error.to_string()));
            generation += 1;
        });
    };
    let new_password = move |account: Uuid| {
        spawn(async move {
            let Some(client) = client_for(instance) else {
                return;
            };
            match client.password_link(account).await {
                Ok(created) => {
                    message.set(None);
                    password_link.set(Some(created.link));
                }
                Err(error) => message.set(Some(error.to_string())),
            }
        });
    };

    let Some(Some((own, accounts))) = data.read().clone() else {
        return rsx! {};
    };
    rsx! {
        section { class: "admin-accounts",
            hr {}
            h4 { { t!("admin.accounts").to_string() } }
            if let Some(message) = message() {
                p { role: "status", class: "admin-message", { message } }
            }
            if let Some(link) = password_link() {
                p { role: "status",
                    { t!("admin.invitation_link").to_string() }
                    br {}
                    code { { link } }
                }
            }
            table {
                tbody {
                    for account in accounts {
                        tr { key: "{account.user.uuid}",
                            td {
                                { account.user.display_name.clone() }
                                if account.disabled { { format!(" ({})", t!("admin.account_disabled")) } }
                                br {}
                                small { class: "muted", { account.user.email.clone() } }
                            }
                            td { style: "text-align: end",
                                if !account.disabled {
                                    button {
                                        class: "smaller-buttons secondary",
                                        onclick: {
                                            let uuid = account.user.uuid;
                                            move |_| new_password(uuid)
                                        },
                                        { t!("admin.password_link").to_string() }
                                    }
                                    " "
                                }
                                if account.user.uuid != own {
                                    button {
                                        class: "smaller-buttons secondary",
                                        onclick: {
                                            let account = account.clone();
                                            move |_| disable(account.clone())
                                        },
                                        if account.disabled {
                                            { t!("admin.account_enable").to_string() }
                                        } else {
                                            { t!("admin.account_disable").to_string() }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_typed_in_megabytes() {
        assert_eq!(typed_megabytes(" "), Ok(None));
        assert_eq!(typed_megabytes("5"), Ok(Some(5 * 1024 * 1024)));
        assert_eq!(typed_megabytes("0,5"), Ok(Some(512 * 1024)));
        for wrong in ["0", "-1", "viel", "inf", "NaN"] {
            assert_eq!(typed_megabytes(wrong), Err(()), "{wrong}");
        }
        assert_eq!(in_megabytes(5 * 1024 * 1024), "5");
        assert_eq!(in_megabytes(100 * 1024 * 1024), "100");
        assert_eq!(in_megabytes(512 * 1024), "0.5");
    }

    #[test]
    fn a_short_name_is_one_the_server_takes() {
        for (name, slug) in [
            ("Gemeinde Süd", "gemeinde-sued"),
            (
                "  St. Johannis (Groß-Umstadt) ",
                "st-johannis-gross-umstadt",
            ),
            ("Église 2", "glise-2"),
            ("教会", ""),
        ] {
            assert_eq!(slug_of(name), slug);
        }
        let long = slug_of(&"ab ".repeat(40));
        assert!(long.len() <= 64 && !long.ends_with('-'), "{long}");
    }
}
