//! A server's libraries in the browser build.
//!
//! The browser has no file system, so a library goes where every other
//! repository of the web build goes: the in-memory VFS, under
//! `web-server://{library}/{relative path}`. What version each path holds is
//! remembered, so that a second look only fetches what changed.
//!
//! What was fetched also goes into the browser's database, with the last
//! index:
//!
//! ```text
//! server-index/{library}
//! server/{library}/{version}
//! ```
//!
//! That is the web build's counterpart to [`super::cache`], and works for the
//! same reason: a version never changes. A later visit fetches only what is
//! new, and one without a network has the library as it was last.

use std::cell::RefCell;
use std::collections::HashMap;

use uuid::Uuid;

use super::{ClientError, ServerItem, client_for, remember_item};
use crate::logic::library_progress::Progress;
use crate::logic::settings::RepositoryType;
use crate::logic::sourcefiles::SourceFile;
use crate::logic::web_database;

thread_local! {
    /// The version each VFS path holds.
    static VERSIONS: RefCell<HashMap<String, Uuid>> = RefCell::new(HashMap::new());
}

/// Puts a version into the VFS. A change to it that has not reached the server
/// yet is what was last saved here, and what is to be read here.
fn hold(path: &str, version: Uuid, bytes: Vec<u8>) {
    let bytes = super::pending::change_of(path).map_or(bytes, |change| change.content.into_bytes());
    RepositoryType::store_web_file(path, bytes);
    VERSIONS.with(|versions| versions.borrow_mut().insert(path.to_string(), version));
}

/// Has the file at `path` fetched again with the next look at the library.
pub fn let_go(path: &str) {
    VERSIONS.with(|versions| versions.borrow_mut().remove(path));
}

/// The keys of the database the files of a library lie under.
fn kept_files(library: Uuid) -> String {
    format!("server/{library}/")
}

fn kept_index(library: Uuid) -> String {
    format!("server-index/{library}")
}

/// Forgets every library: whoever sits down at this browser next is not to
/// find them in it.
#[cfg(feature = "server-client")]
pub async fn forget_everything() {
    web_database::forget("server").await;
}

/// Fetches a lazily listed file into the VFS.
pub async fn fetch(path: &str, lazy: &super::Lazy) -> Result<(), String> {
    let client = client_for(lazy.instance).ok_or("the server is not known")?;
    let bytes = client
        .content(lazy.tenant, lazy.version)
        .await
        .map_err(|error| error.to_string())?
        .bytes()
        .await
        .map_err(|error| error.to_string())?;
    if let Some(library) = path
        .strip_prefix("web-server://")
        .and_then(|rest| rest.split('/').next()?.parse::<Uuid>().ok())
    {
        let key = format!("{}{}", kept_files(library), lazy.version);
        web_database::put(&key, &bytes).await;
    }
    RepositoryType::store_web_file(path, bytes.to_vec());
    VERSIONS.with(|versions| versions.borrow_mut().insert(path.to_string(), lazy.version));
    Ok(())
}

/// Whether the VFS holds `path`.
pub fn is_local(path: &str) -> bool {
    RepositoryType::web_read_file(path).is_some()
}

pub fn prefix(library: Uuid) -> String {
    format!("web-server://{library}")
}

/// The index of a library: the server's, or the last one it gave where it
/// cannot be reached.
async fn index_of(
    client: &super::Client,
    tenant: Uuid,
    library: Uuid,
) -> Option<cantara_api::LibraryIndex> {
    let key = kept_index(library);
    match client.index(tenant, library, None).await {
        Ok(index) => {
            if let Ok(json) = serde_json::to_vec(&index) {
                web_database::put(&key, &json).await;
            }
            let current = index
                .entries
                .iter()
                .map(|entry| entry.version.to_string())
                .collect();
            web_database::forget_except(&kept_files(library), &current).await;
            Some(index)
        }
        Err(error) => {
            log::warn!("{}: {error}", client.base());
            // Not an outage: this account may not have the library any more.
            if matches!(
                error,
                ClientError::Unauthorized
                    | ClientError::Refused {
                        status: 403 | 404,
                        ..
                    }
            ) {
                return None;
            }
            serde_json::from_slice(&web_database::get(&key).await?).ok()
        }
    }
}

/// The files of a server library, fetched into the VFS.
pub async fn files_of(
    instance: Uuid,
    tenant: Uuid,
    library: Uuid,
    offline: bool,
    _progress: &Progress,
) -> Vec<SourceFile> {
    let Some(client) = client_for(instance) else {
        return Vec::new();
    };
    let Some(index) = index_of(&client, tenant, library).await else {
        return Vec::new();
    };
    let prefix = prefix(library);
    // What an earlier visit has fetched, looked up once per visit.
    let seen = VERSIONS.with(|versions| {
        versions
            .borrow()
            .keys()
            .any(|path| path.starts_with(&prefix))
    });
    let mut kept = if seen {
        HashMap::new()
    } else {
        web_database::all(&kept_files(library)).await
    };
    let mut files = Vec::with_capacity(index.entries.len());
    for entry in &index.entries {
        let path = format!("{prefix}/{}", entry.relative_path);
        if let Some(bytes) = kept.remove(&entry.version.to_string()) {
            hold(&path, entry.version, bytes);
        }
        let current =
            VERSIONS.with(|versions| versions.borrow().get(&path) == Some(&entry.version));
        // A video plays from the server as it streams, and is never fetched
        // whole into memory. A picture or a PDF of a library that is not kept
        // whole is fetched when it is first used — see `ensure_local`.
        let lazy = !offline && !entry.kind.is_text();
        if entry.kind == cantara_api::ItemKind::Video {
            super::register_media_url(&path, client.content_url(tenant, entry.version));
        } else if lazy && !current {
            super::remember_lazy(
                &path,
                super::Lazy {
                    instance,
                    tenant,
                    version: entry.version,
                    sha256: entry.sha256.clone(),
                },
            );
        } else if !current {
            let bytes = match client.content(tenant, entry.version).await {
                Ok(response) => match response.bytes().await {
                    Ok(bytes) => bytes.to_vec(),
                    Err(error) => {
                        log::warn!("{}: {error}", entry.relative_path);
                        continue;
                    }
                },
                Err(error) => {
                    log::warn!("{}: {error}", entry.relative_path);
                    continue;
                }
            };
            let key = format!("{}{}", kept_files(library), entry.version);
            web_database::put(&key, &bytes).await;
            hold(&path, entry.version, bytes);
        }
        let Some(mut file) = SourceFile::from_web_path(&path, &prefix) else {
            continue;
        };
        file.md5_hash = Some(entry.md5.clone());
        remember_item(
            &path,
            ServerItem {
                instance,
                tenant,
                library,
                lineage: entry.lineage,
                version: entry.version,
            },
        );
        files.push(file);
    }
    files
}

/// What the web build a server serves does first: find out who is logged in
/// — or send them to the server's login page — and make the libraries they
/// may use the repositories.
#[cfg(feature = "server-client")]
pub async fn connect_to_origin(
    mut settings: dioxus::prelude::Signal<crate::logic::settings::Settings>,
) {
    use dioxus::prelude::*;

    use super::{SAME_ORIGIN, ServerInstance};

    let Some(client) = client_for(SAME_ORIGIN) else {
        return;
    };
    let me = match client.me().await {
        Ok(me) => me,
        Err(ClientError::Unauthorized) => {
            if let Some(window) = web_sys::window() {
                let location = window.location();
                let here = location.pathname().unwrap_or_else(|_| "/".to_string());
                // A shared presentation decides for itself whether a login is
                // needed: a link to watch is for anybody.
                if !here.starts_with("/s/") {
                    let _ = location.set_href(&format!("/login?next={here}"));
                }
            }
            return;
        }
        Err(error) => {
            log::warn!("{error}");
            return;
        }
    };
    let info = client.info().await.ok();
    let name = info
        .as_ref()
        .map(|info| info.name.clone())
        .unwrap_or_else(|| "Cantara".to_string());
    let sharing = info.as_ref().is_none_or(|info| info.sharing_enabled);

    // Somebody else used this browser before, and did not log out.
    let somebody_else = settings
        .peek()
        .server_instance(SAME_ORIGIN)
        .is_some_and(|instance| instance.user_email != me.user.email);
    if somebody_else {
        forget_everything().await;
    }

    let previous = settings
        .peek()
        .server_instance(SAME_ORIGIN)
        .and_then(|instance| instance.tenant);
    let membership = me
        .tenants
        .iter()
        .find(|membership| Some(membership.tenant.uuid) == previous)
        .or_else(|| me.tenants.first());
    let membership = membership.cloned();
    if membership.is_none() && me.user.is_server_admin {
        // The server has no organisation yet. Whoever runs it creates the
        // first on the administration page, which needs to know the server.
        let mut settings = settings.write();
        settings.wizard_completed = true;
        settings.add_server_instance(ServerInstance {
            uuid: SAME_ORIGIN,
            url: client.base().to_string(),
            name,
            tenant: None,
            tenant_name: String::new(),
            user_email: me.user.email.clone(),
            user_name: me.user.display_name.clone(),
            sharing,
            token_fallback: None,
        });
        settings.save();
        return;
    }
    let Some(membership) = membership else {
        log::warn!("the account belongs to no organisation on this server");
        return;
    };
    let tenant = membership.tenant.uuid;
    let libraries = match client.libraries(tenant).await {
        Ok(libraries) => libraries,
        // The connection was lost in between. What is known stays.
        Err(error) => {
            log::warn!("{error}");
            return;
        }
    };

    let mut settings = settings.write();
    settings.wizard_completed = true;
    settings.add_server_instance(ServerInstance {
        uuid: SAME_ORIGIN,
        url: client.base().to_string(),
        name,
        tenant: Some(tenant),
        tenant_name: membership.tenant.name.clone(),
        user_email: me.user.email.clone(),
        user_name: me.user.display_name.clone(),
        sharing,
        token_fallback: None,
    });
    settings
        .repositories
        .retain(|repository| match &repository.repository_type {
            RepositoryType::Server {
                instance,
                tenant: used,
                library,
                ..
            } if *instance == SAME_ORIGIN => {
                *used == tenant && libraries.iter().any(|offered| offered.uuid == *library)
            }
            _ => true,
        });
    for library in &libraries {
        settings.use_server_library(SAME_ORIGIN, tenant, library, true);
    }
    // For a visit without a network, which has nobody to ask.
    settings.save();
}
