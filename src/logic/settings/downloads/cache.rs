//! Downloaded repositories on this computer, kept the way
//! [`crate::logic::server::cache`] keeps a server's libraries.
//!
//! ```text
//! {cache}/cantara/downloads/{repository}/index.json
//! {cache}/cantara/downloads/{repository}/files/{version}/...
//! ```
//!
//! A version is named after the content of the archive it was unpacked from,
//! so what lies under it never changes: a newer archive is unpacked beside it,
//! and only then does the index name that one. Whatever goes wrong on the way
//! — no network, a login page in place of the archive, a full disk — leaves
//! the repository as it was last.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use reqwest::{StatusCode, header};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use zip::ZipArchive;

use super::{Download, unpack};
use crate::logic::archive::Limits;
use crate::logic::disk_cache;
use crate::logic::library_progress::Progress;
use crate::logic::parallel::in_background;
use crate::logic::settings::http_client_builder;
use crate::logic::sourcefiles::{SourceFile, count_source_files, get_source_files_in_background};

/// How long to wait for the next piece of an archive. GitHub puts it together
/// when it is asked for, which takes a while for a large repository.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// How old something the index does not name has to be to be removed. Until
/// then it may be what another running Cantara is just unpacking.
const KEEP_UNREFERENCED: Duration = Duration::from_secs(24 * 60 * 60);

/// What is kept of a repository.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Index {
    /// The version the repository is at.
    version: String,
    /// The one before. Files of it may still be in a running presentation.
    previous: Option<String>,
    /// What the server calls the archive. Asked with it, a server that has
    /// nothing newer says so instead of sending the archive once more.
    etag: Option<String>,
}

/// The folders of the repositories the network has answered for since the
/// program was started. They are not asked for again until the next start.
static UP_TO_DATE: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn is_up_to_date(dir: &Path) -> bool {
    UP_TO_DATE
        .lock()
        .is_ok_and(|known| known.as_ref().is_some_and(|known| known.contains(dir)))
}

fn set_up_to_date(dir: &Path, up_to_date: bool) {
    if let Ok(mut known) = UP_TO_DATE.lock() {
        let known = known.get_or_insert_with(HashSet::new);
        if up_to_date {
            known.insert(dir.to_path_buf());
        } else {
            known.remove(dir);
        }
    }
}

/// The folder a repository is kept in. Its name is a hash because a URL may
/// hold anything, and be of any length.
fn directory(download: &Download) -> Option<PathBuf> {
    let name = format!("{:x}", md5::compute(&download.key));
    Some(disk_cache::root()?.join("downloads").join(name))
}

fn version_dir(dir: &Path, version: &str) -> PathBuf {
    dir.join("files").join(version)
}

/// What is kept in `dir`, if the files are there as well.
fn kept(dir: &Path) -> Option<Index> {
    disk_cache::read_index(dir).filter(|index: &Index| version_dir(dir, &index.version).is_dir())
}

/// The files of a downloaded repository: brought up to date where the network
/// can be reached, from the cache where it cannot.
pub async fn files_of(download: &Download, progress: &Progress) -> Vec<SourceFile> {
    match directory(download) {
        Some(dir) => files_in(&dir, download, progress).await,
        None => Vec::new(),
    }
}

async fn files_in(dir: &Path, download: &Download, progress: &Progress) -> Vec<SourceFile> {
    let mut index = kept(dir);
    if index.is_none() || !is_up_to_date(dir) {
        match update(dir, download, index.as_ref()).await {
            Ok(updated) => {
                set_up_to_date(dir, true);
                index = Some(updated);
            }
            Err(error) => log::warn!("{}: {error}; using what is cached", download.key),
        }
    }
    match index {
        Some(index) => {
            get_source_files_in_background(version_dir(dir, &index.version), progress).await
        }
        None => Vec::new(),
    }
}

/// How many files the cached copy of a repository holds, without asking the
/// network — what the settings page shows.
pub fn count(download: &Download) -> Option<usize> {
    let dir = directory(download)?;
    kept(&dir).map(|index| count_source_files(&version_dir(&dir, &index.version)))
}

/// Forgets a repository that is no longer one of the user's.
pub async fn forget(download: &Download) {
    if let Some(dir) = directory(download) {
        set_up_to_date(&dir, false);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Has the next [`files_of`] ask the network once more, although it has
/// answered since the program was started.
pub async fn look_again(download: &Download) {
    if let Some(dir) = directory(download) {
        set_up_to_date(&dir, false);
    }
}

/// Asks for the archive and unpacks it, unless it is the one that is known.
async fn update(dir: &Path, download: &Download, known: Option<&Index>) -> Result<Index, String> {
    let client = http_client_builder()
        .http1_only()
        .read_timeout(READ_TIMEOUT)
        .build()
        .map_err(|error| error.to_string())?;
    let mut request = download.request(&client);
    if let Some(etag) = known.and_then(|known| known.etag.as_deref()) {
        request = request.header(header::IF_NONE_MATCH, etag);
    }
    let response = request.send().await.map_err(|error| error.to_string())?;
    if let Some(known) = known
        && response.status() == StatusCode::NOT_MODIFIED
    {
        return Ok(known.clone());
    }
    if !response.status().is_success() {
        return Err(format!("the server answered {}", response.status()));
    }
    let etag = response
        .headers()
        .get(header::ETAG)
        .and_then(|etag| etag.to_str().ok())
        .map(str::to_string);

    // Beside the versions, so that what is unpacked can be moved there in one
    // step. Whatever fails below, this takes the remains with it.
    let versions = dir.join("files");
    std::fs::create_dir_all(&versions).map_err(|error| error.to_string())?;
    let temporary = TempDir::new_in(&versions).map_err(|error| error.to_string())?;
    let archive = temporary.path().join("download.zip");
    let limit = Limits::default().download_bytes;
    let mut version = disk_cache::save_response(response, &archive, Some(limit)).await?;
    // Half of it names the content just as well, and Windows allows a path
    // only so many characters.
    version.truncate(32);

    let target = version_dir(dir, &version);
    if !target.is_dir() {
        let unpacked = temporary.path().join("files");
        let destination = unpacked.clone();
        in_background(move || unpack_into(&archive, &destination))
            .await
            .unwrap_or_else(|| Err("the archive could not be unpacked".to_string()))?;
        std::fs::rename(&unpacked, &target).map_err(|error| error.to_string())?;
    }

    let previous = known.and_then(|known| {
        if known.version == version {
            known.previous.clone()
        } else {
            Some(known.version.clone())
        }
    });
    let index = Index {
        version,
        previous,
        etag,
    };
    disk_cache::write_index(dir, &index);
    let kept = index.clone();
    in_background(move || collect_garbage(&versions, &kept)).await;
    Ok(index)
}

fn unpack_into(archive: &Path, destination: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|error| error.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    unpack(&mut archive, |path, contents| {
        let target = destination.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(contents, &mut std::fs::File::create(&target)?)?;
        Ok(())
    })
    .map_err(|refused| refused.to_string())
}

/// Removes what `index` does not name: older versions, and what a download
/// that was cut short by the end of the program has left.
fn collect_garbage(versions: &Path, index: &Index) {
    let Ok(entries) = std::fs::read_dir(versions) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == index.version.as_str() || index.previous.as_deref().is_some_and(|it| name == it)
        {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .is_some_and(|age| age > KEEP_UNREFERENCED);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "the tests talk to a server of their own, and not on Android"
)]
mod tests {
    use super::super::tests::archive_of;
    use super::*;
    use axum::http::HeaderMap;
    use axum::response::IntoResponse;
    use std::sync::Arc;

    /// What the server of a test answers with, and how it was asked.
    #[derive(Default)]
    struct Served {
        status: u16,
        body: Vec<u8>,
        sent: usize,
        unchanged: usize,
    }

    /// A server with one archive, whose ETag is the hash of its content.
    struct Server {
        served: Arc<Mutex<Served>>,
        task: tokio::task::JoinHandle<()>,
        download: Download,
    }

    impl Server {
        async fn start(names: &[&str]) -> Server {
            let served = Arc::new(Mutex::new(Served {
                status: 200,
                body: archive_of(names),
                ..Default::default()
            }));
            let shared = served.clone();
            let answer = move |headers: HeaderMap| async move {
                let mut served = shared.lock().unwrap();
                let etag = format!("\"{:x}\"", md5::compute(&served.body));
                if headers
                    .get(header::IF_NONE_MATCH)
                    .is_some_and(|it| it == &etag)
                {
                    served.unchanged += 1;
                    return StatusCode::NOT_MODIFIED.into_response();
                }
                served.sent += 1;
                let status = StatusCode::from_u16(served.status).unwrap();
                (status, [(header::ETAG, etag)], served.body.clone()).into_response()
            };
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/songs.zip", listener.local_addr().unwrap());
            let router = axum::Router::new().route("/songs.zip", axum::routing::get(answer));
            let task = tokio::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });
            let download = Download {
                key: format!("web-zip://{url}"),
                url,
                token: None,
            };
            Server {
                served,
                task,
                download,
            }
        }

        fn serve(&self, status: u16, body: Vec<u8>) {
            let mut served = self.served.lock().unwrap();
            served.status = status;
            served.body = body;
        }

        /// How often the archive was sent, and how often it was not needed.
        fn asked(&self) -> (usize, usize) {
            let served = self.served.lock().unwrap();
            (served.sent, served.unchanged)
        }

        /// The names of the files in the repository after another start of the
        /// program.
        async fn names_after_restart(&self, dir: &Path) -> Vec<String> {
            set_up_to_date(dir, false);
            names_in(dir, &self.download).await
        }
    }

    async fn names_in(dir: &Path, download: &Download) -> Vec<String> {
        let mut names: Vec<String> = files_in(dir, download, &Progress::default())
            .await
            .into_iter()
            .filter_map(|file| file.relative_path)
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn a_repository_is_there_without_a_network() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start(&["songs-1/a.song", "songs-1/Lieder/b.song"]).await;
        let names = ["Lieder/b.song", "a.song"];
        assert_eq!(names_in(dir.path(), &server.download).await, names);

        server.task.abort();
        let _ = tokio::time::timeout(Duration::from_secs(5), async {
            while reqwest::get(&server.download.url).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert_eq!(server.names_after_restart(dir.path()).await, names);
        assert!(!is_up_to_date(dir.path()), "the next look asks again");
    }

    #[tokio::test]
    async fn an_archive_is_fetched_only_when_it_has_changed() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start(&["songs-1/a.song"]).await;
        assert_eq!(names_in(dir.path(), &server.download).await, ["a.song"]);
        assert_eq!(names_in(dir.path(), &server.download).await, ["a.song"]);
        assert_eq!(server.asked(), (1, 0), "one start asks once");

        assert_eq!(server.names_after_restart(dir.path()).await, ["a.song"]);
        assert_eq!(server.asked(), (1, 1));

        server.serve(200, archive_of(&["songs-2/b.song"]));
        assert_eq!(server.names_after_restart(dir.path()).await, ["b.song"]);
        assert_eq!(server.asked(), (2, 1));
    }

    #[tokio::test]
    async fn an_answer_that_is_no_archive_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let server = Server::start(&["songs-1/a.song"]).await;
        assert_eq!(names_in(dir.path(), &server.download).await, ["a.song"]);

        for status in [200, 403, 404, 500] {
            server.serve(status, b"<html>Please log in to the guest network".to_vec());
            assert_eq!(server.names_after_restart(dir.path()).await, ["a.song"]);
        }
        let left = std::fs::read_dir(dir.path().join("files")).unwrap().count();
        assert_eq!(left, 1, "nothing is left of what was refused");
    }

    #[test]
    fn versions_nothing_names_are_removed_once_they_are_old() {
        let versions = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - 2 * KEEP_UNREFERENCED;
        for name in ["current", "previous", "older", "unpacking"] {
            let dir = versions.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            // A directory can be opened like this on Unix only.
            #[cfg(unix)]
            if name != "unpacking" {
                std::fs::File::open(&dir)
                    .and_then(|dir| dir.set_modified(old))
                    .unwrap();
            }
        }
        let _ = old;
        let index = Index {
            version: "current".to_string(),
            previous: Some("previous".to_string()),
            etag: None,
        };
        collect_garbage(versions.path(), &index);
        let there = |name: &str| versions.path().join(name).exists();
        assert!(there("current") && there("previous") && there("unpacking"));
        assert_eq!(there("older"), !cfg!(unix));
    }
}
