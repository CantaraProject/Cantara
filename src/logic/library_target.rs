//! Where a file can be put: into a folder on this computer, or into a library
//! on a Cantara server.
//!
//! The folders follow the rules of [`repository_files`](super::repository_files)
//! and a server's library follows the same ones here: nothing that lies there
//! is ever replaced. A server would keep the old version of it, but the entry
//! everybody else sees would be another one from then on.

use dioxus::prelude::{ReadableExt, Signal, WritableExt};
use uuid::Uuid;

use super::server::{ClientError, client_for};
use super::settings::Settings;
use super::sourcefiles::{SourceFile, SourceFileType};

/// A library on a server that the user may write to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ServerLibrary {
    pub instance: Uuid,
    pub tenant: Uuid,
    pub library: Uuid,
    /// `Songs (Our church)`.
    pub label: String,
}

/// Why a file could not be put on a server.
#[derive(Clone, PartialEq, Debug, thiserror::Error)]
pub enum UploadError {
    #[error("not logged in to this server")]
    NoServer,
    /// It lies there already, under this name.
    #[error("already there as {0}")]
    AlreadyThere(String),
    #[error("{0} cannot be read: {1}")]
    Unreadable(String, String),
    #[error("{0}")]
    Client(ClientError),
}

impl From<ClientError> for UploadError {
    fn from(error: ClientError) -> Self {
        UploadError::Client(error)
    }
}

impl UploadError {
    /// The message to show, as a translation key with its parameters.
    pub fn message_key(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            UploadError::NoServer => ("detail.upload_error_login", vec![]),
            UploadError::Client(ClientError::Unauthorized) => ("detail.upload_error_login", vec![]),
            UploadError::Client(error) => (
                "detail.upload_error_server",
                vec![("reason", error.to_string())],
            ),
            UploadError::AlreadyThere(name) => {
                ("detail.upload_error_there", vec![("name", name.clone())])
            }
            UploadError::Unreadable(name, reason) => (
                "detail.upload_error_unreadable",
                vec![("name", name.clone()), ("reason", reason.clone())],
            ),
        }
    }
}

/// Whether any server is logged in to, and so may have a library to write to.
pub fn has_server(settings: &Settings) -> bool {
    settings
        .server_instances
        .iter()
        .any(|instance| instance.tenant.is_some())
}

/// Every library the user may write to, on every server they are logged in to.
///
/// A server that does not answer has none to offer: nothing could be put
/// there now.
///
/// Takes the signal rather than what is in it: with
/// `server_libraries(&settings.peek().clone()).await` the settings stay
/// borrowed until the servers have answered, and writing to them meanwhile
/// panics.
pub async fn server_libraries(settings: Signal<Settings>) -> Vec<ServerLibrary> {
    let instances = settings.peek().server_instances.clone();
    let mut found = Vec::new();
    for instance in &instances {
        let (Some(tenant), Some(client)) = (instance.tenant, client_for(instance.uuid)) else {
            continue;
        };
        match client.libraries(tenant).await {
            Ok(libraries) => found.extend(
                libraries
                    .into_iter()
                    .filter(|library| library.role >= cantara_api::Role::Write)
                    .map(|library| ServerLibrary {
                        instance: instance.uuid,
                        tenant,
                        library: library.uuid,
                        label: match instance.name.is_empty() {
                            true => library.name,
                            false => format!("{} ({})", library.name, instance.name),
                        },
                    }),
            ),
            Err(error) => log::info!("no libraries of {}: {error}", instance.name),
        }
    }
    found
}

/// `name`, or the first of `name (2)`, `name (3)` … that is not taken.
///
/// Split at the first dot like the names on disk, so that `.song.yml` stays
/// whole. A server tells names apart by case and Windows does not, so here
/// they are not either.
fn free_name(name: &str, taken: &[String]) -> String {
    let taken: std::collections::HashSet<String> =
        taken.iter().map(|name| name.to_lowercase()).collect();
    let (stem, suffix) = match name.split_once('.') {
        Some((stem, suffix)) => (stem, format!(".{suffix}")),
        None => (name, String::new()),
    };
    let mut candidate = name.to_string();
    let mut number = 2;
    while taken.contains(&candidate.to_lowercase()) {
        candidate = format!("{stem} ({number}){suffix}");
        number += 1;
    }
    candidate
}

/// The identifier a song carries, by which a server knows it again.
fn uuid_of_song(name: &str, bytes: &[u8]) -> Option<Uuid> {
    if SourceFileType::of(name) != Some(SourceFileType::Song) {
        return None;
    }
    let content = super::sourcefiles::decode_source_text(name, bytes.to_vec()).ok()?;
    let song = super::export::song_from_content(name, &content).ok()?;
    song.tags()
        .iter()
        .find(|(tag, _)| tag.eq_ignore_ascii_case("uuid"))
        .and_then(|(_, uuid)| Uuid::parse_str(uuid.trim()).ok())
}

/// Puts a file into a library on a server.
pub async fn upload(
    library: &ServerLibrary,
    name: &str,
    bytes: Vec<u8>,
) -> Result<(), UploadError> {
    let client = client_for(library.instance).ok_or(UploadError::NoServer)?;
    let there = client
        .index(library.tenant, library.library, None)
        .await?
        .entries;

    let uuid = uuid_of_song(name, &bytes);
    let md5 = format!("{:x}", md5::compute(&bytes));
    if let Some(entry) = there
        .iter()
        .find(|entry| Some(entry.lineage) == uuid || entry.md5 == md5)
    {
        return Err(UploadError::AlreadyThere(entry.relative_path.clone()));
    }

    let taken: Vec<String> = there.into_iter().map(|entry| entry.relative_path).collect();
    client
        .upload(
            library.tenant,
            library.library,
            &free_name(name, &taken),
            bytes,
            false,
        )
        .await?;
    Ok(())
}

/// Makes a library one of the repositories, if it is not yet: what somebody
/// puts there for use here would not be found otherwise.
pub async fn put_to_use(mut settings: Signal<Settings>, library: &ServerLibrary) {
    let used = settings
        .peek()
        .uses_server_library(library.instance, library.library);
    if used {
        return;
    }
    let Some(client) = client_for(library.instance) else {
        return;
    };
    match client.libraries(library.tenant).await {
        Ok(libraries) => {
            if let Some(info) = libraries.iter().find(|info| info.uuid == library.library) {
                let mut settings = settings.write();
                settings.use_server_library(library.instance, library.tenant, info, true);
                settings.save();
            }
        }
        Err(error) => log::warn!("{} is not put to use: {error}", library.label),
    }
}

/// The name a file of the library has, wherever this program keeps it: what a
/// server sent lies in the cache under another one.
pub fn file_name_of(file: &SourceFile) -> String {
    file.relative_path
        .as_deref()
        .and_then(|path| path.rsplit('/').next())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| file.file_name())
        .to_string()
}

/// Puts an element of the library into a library on a server.
pub async fn upload_element(library: &ServerLibrary, file: &SourceFile) -> Result<(), UploadError> {
    let name = file_name_of(file);
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = std::fs::read(&file.path)
        .map_err(|error| UploadError::Unreadable(name.clone(), error.to_string()))?;
    #[cfg(target_arch = "wasm32")]
    let bytes = super::settings::RepositoryType::web_read_file(&file.path.to_string_lossy())
        .ok_or_else(|| UploadError::Unreadable(name.clone(), String::new()))?;
    upload(library, &name, bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let taken = ["Song.song.yml", "song (2).song.yml", "Picture.png"].map(str::to_string);
        assert_eq!(free_name("New.png", &taken), "New.png");
        assert_eq!(free_name("picture.png", &taken), "picture (2).png");
        assert_eq!(free_name("Song.song.yml", &taken), "Song (3).song.yml");
    }

    #[test]
    fn a_song_is_known_by_its_uuid_and_a_picture_is_not() {
        let uuid = Uuid::new_v4();
        let song = format!("#title: A song\n#uuid: {uuid}\n\nWords\n");
        assert_eq!(uuid_of_song("A.song", song.as_bytes()), Some(uuid));
        assert_eq!(uuid_of_song("A.song", b"#title: A song\n\nWords\n"), None);
        assert_eq!(uuid_of_song("A.png", song.as_bytes()), None);
    }

    #[test]
    fn a_file_from_a_server_keeps_its_name() {
        let file = SourceFile {
            name: "Song".to_string(),
            path: "/cache/0b7f/content.song".into(),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: Some("Lieder/Song.song".to_string()),
        };
        assert_eq!(file_name_of(&file), "Song.song");
    }
}
