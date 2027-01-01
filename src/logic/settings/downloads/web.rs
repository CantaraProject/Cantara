//! The archives of downloaded repositories, kept by the browser.
//!
//! A ZIP or a GitHub repository was downloaded again with every visit, which
//! GitHub allows sixty times an hour to everybody behind one address — a whole
//! congregation on one network — and which no visit without a network can do.
//!
//! So the archive is kept, and used at once by the next visit. If it is older
//! than [`FRESH`], a newer one is fetched on the side, for the visit after
//! that: a library that is there straight away is worth more than one that is
//! up to the minute.
//!
//! GitHub's own archives are out of a page's reach. What is kept of a GitHub
//! repository is put together here, see [`github`](super::github).

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use futures_channel::oneshot;
use reqwest::Client;
use zip::ZipArchive;

use super::github::{FetchError, Source};
use super::{Download, unpack};
use crate::logic::library_progress::Progress;
use crate::logic::settings::WEB_FILES;
use crate::logic::sourcefiles::SourceFile;
use crate::logic::web_database;

/// How long an archive is used without looking for a newer one.
const FRESH: Duration = Duration::from_secs(60 * 60);

/// Under which key an archive is kept, and the one saying when it was fetched.
fn keys(key: &str) -> (String, String) {
    (format!("archive/{key}"), format!("archive-time/{key}"))
}

thread_local! {
    /// The repositories that are just being fetched, each with those who wait
    /// for it.
    static FETCHING: RefCell<HashMap<String, Vec<oneshot::Sender<()>>>> =
        RefCell::new(HashMap::new());
}

/// Says that a repository is being fetched, for as long as it is held.
///
/// The library and the settings page ask for the same repository at the same
/// time, and that is hundreds of requests for one from GitHub.
struct Turn(String);

impl Turn {
    /// The turn to fetch a repository, or what to wait for if somebody else
    /// has it.
    fn take(key: &str) -> Result<Turn, oneshot::Receiver<()>> {
        FETCHING.with(|fetching| {
            let mut fetching = fetching.borrow_mut();
            if let Some(waiting) = fetching.get_mut(key) {
                let (sender, receiver) = oneshot::channel();
                waiting.push(sender);
                return Err(receiver);
            }
            fetching.insert(key.to_string(), Vec::new());
            Ok(Turn(key.to_string()))
        })
    }

    fn end(&self) -> Vec<oneshot::Sender<()>> {
        FETCHING
            .with(|fetching| fetching.borrow_mut().remove(&self.0))
            .unwrap_or_default()
    }

    /// Tells those who wait that the outcome is there, good or bad.
    fn done(self) {
        for waiting in self.end() {
            let _ = waiting.send(());
        }
    }
}

impl Drop for Turn {
    /// Without [`done`](Turn::done) the page that fetched was left before it
    /// was through. Those who wait learn that too, and one of them takes over.
    fn drop(&mut self) {
        self.end();
    }
}

/// The files of a downloaded repository, unpacked into the VFS.
pub async fn files_of(download: &Download, _progress: &Progress) -> Vec<SourceFile> {
    loop {
        let held = held_files(&download.key);
        if !held.is_empty() {
            return held;
        }
        match Turn::take(&download.key) {
            Ok(turn) => {
                if let Some(archive) = archive(download).await {
                    extract(&archive, &download.key);
                }
                turn.done();
                return held_files(&download.key);
            }
            Err(outcome) => {
                if outcome.await.is_ok() {
                    return held_files(&download.key);
                }
            }
        }
    }
}

/// The files of a repository that lie in the VFS.
fn held_files(key: &str) -> Vec<SourceFile> {
    // With the slash: `owner/songs` is not to find the files of
    // `owner/songs-of-old`.
    let inside = format!("{key}/");
    WEB_FILES.with(|files| {
        files
            .borrow()
            .iter()
            .filter(|(path, _)| path.starts_with(&inside))
            .filter_map(|(path, content)| {
                let mut file = SourceFile::from_web_path(path, key)?;
                file.md5_hash = Some(format!("{:x}", md5::compute(content)));
                Some(file)
            })
            .collect()
    })
}

/// Unpacks an archive into the VFS, under `key`.
fn extract(archive: &[u8], key: &str) {
    let mut archive = match ZipArchive::new(std::io::Cursor::new(archive)) {
        Ok(archive) => archive,
        Err(error) => {
            log::error!("Failed to parse ZIP archive: {error}");
            return;
        }
    };
    // Collected first, published afterwards: unpacking stops at the first
    // thing it refuses, on the principle that half an archive is not a
    // repository. Written into `WEB_FILES` as they arrive, the entries before
    // a hostile one would be there all the same, and read back as a working
    // repository. Staging costs one copy of an archive already bounded to
    // `total_bytes`.
    let mut staged: Vec<(String, Vec<u8>)> = Vec::new();
    let unpacked = unpack(&mut archive, |path, contents| {
        let mut content = Vec::new();
        contents.read_to_end(&mut content)?;
        staged.push((format!("{key}/{}", path.to_string_lossy()), content));
        Ok(())
    });
    match unpacked {
        Ok(()) => WEB_FILES.with(|files| files.borrow_mut().extend(staged)),
        Err(refused) => log::error!("{refused}"),
    }
}

/// The archive of a repository: the one that is kept, or else the network's.
async fn archive(download: &Download) -> Option<Vec<u8>> {
    let (key, time_key) = keys(&download.key);
    let Some(kept) = web_database::get(&key).await else {
        return fetch_and_keep(download).await;
    };

    let fetched = web_database::get(&time_key)
        .await
        .and_then(|bytes| String::from_utf8(bytes).ok()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    if js_sys::Date::now() - fetched > FRESH.as_millis() as f64 {
        let download = download.clone();
        dioxus::dioxus_vdom::spawn_forever(async move {
            fetch_and_keep(&download).await;
        });
    }
    Some(kept)
}

/// Forgets the archive of a repository that is no longer one of the user's.
pub async fn forget(download: &Download) {
    let (key, time_key) = keys(&download.key);
    web_database::forget(&key).await;
    web_database::forget(&time_key).await;
}

/// Fetches the archive once more and puts its files in the place of those that
/// are there. They stay where the network cannot be reached.
pub async fn look_again(download: &Download) {
    let Some(archive) = fetch_and_keep(download).await else {
        return;
    };
    if ZipArchive::new(std::io::Cursor::new(&archive)).is_err() {
        return;
    }
    let inside = format!("{}/", download.key);
    WEB_FILES.with(|files| {
        files
            .borrow_mut()
            .retain(|path, _| !path.starts_with(&inside));
    });
    extract(&archive, &download.key);
}

async fn fetch_and_keep(download: &Download) -> Option<Vec<u8>> {
    let archive = match fetch(download).await {
        Ok(archive) => archive,
        Err(error) => {
            log::error!("{}: {error}", download.key);
            return None;
        }
    };
    // Not kept if it cannot be opened: an error page would then stand in for
    // the library until somebody cleared the browser.
    if ZipArchive::new(std::io::Cursor::new(&archive)).is_ok() {
        let (key, time_key) = keys(&download.key);
        web_database::put(&key, &archive).await;
        let now = js_sys::Date::now().to_string();
        web_database::put(&time_key, now.as_bytes()).await;
    }
    Some(archive)
}

async fn fetch(download: &Download) -> Result<Vec<u8>, FetchError> {
    #[allow(
        clippy::disallowed_methods,
        reason = "in a browser the client is the browser's own"
    )]
    let client = Client::new();
    if let Some(repository) = Source::of(download) {
        let kept = web_database::get(&keys(&download.key).0).await;
        return repository.archive(&client, kept).await;
    }
    let response = download.request(&client).send().await?;
    Ok(response.error_for_status()?.bytes().await?.to_vec())
}
