//! A GitHub repository, fetched the way a browser is allowed to.
//!
//! GitHub hands out a repository as one archive, but only to programs: the
//! server the archive comes from, `codeload.github.com`, does not let the
//! pages of other sites read its answers. What a page may read is
//!
//! * the **list of files** of a commit, from the API. It costs one of the
//!   sixty requests an hour everybody behind one address has together;
//! * the **files** themselves, one at a time, from
//!   `raw.githubusercontent.com`, which do not count towards those sixty.
//!
//! So the list is asked for, the files Cantara can show are fetched, and they
//! are put into an archive like the one GitHub would have sent. Everything
//! after that — keeping it, unpacking it — is the same as for any other.
//!
//! The list names every file by the hash of its content. A file the kept
//! archive already has is taken from there, so looking for something new costs
//! one request, and an update only what has changed.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{Client, RequestBuilder, StatusCode, Url, header};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

use super::Download;
use crate::logic::archive::{Limits, Refused, read_entries};
use crate::logic::sourcefiles::SourceFileType;

/// How many files are fetched at the same time.
const AT_ONCE: usize = 16;

/// How long to wait before a file is asked for again, for every time it is.
/// Among hundreds of requests one gets lost now and then, and without its file
/// the others would be of no use.
const PAUSES: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(2)];

/// Where GitHub answers.
struct Hosts {
    api: &'static str,
    raw: &'static str,
}

const GITHUB: Hosts = Hosts {
    api: "https://api.github.com",
    raw: "https://raw.githubusercontent.com",
};

/// Why a repository could not be fetched.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("the network failed: {0}")]
    Network(#[from] reqwest::Error),
    #[error("GitHub answered {status} for {what}")]
    Answer { status: StatusCode, what: String },
    /// GitHub leaves out what goes beyond a hundred thousand files.
    #[error("the repository has more files than GitHub lists")]
    ListCutShort,
    #[error("{0} did not arrive as it is in the repository")]
    Damaged(String),
    #[error("{0} is no address")]
    Address(String),
    #[error(transparent)]
    Refused(#[from] Refused),
    #[error("the archive could not be written: {0}")]
    Archive(#[from] zip::result::ZipError),
    #[error("the archive could not be written: {0}")]
    Write(#[from] std::io::Error),
}

impl FetchError {
    /// Whether the same request may well succeed a moment later.
    fn may_pass(&self) -> bool {
        match self {
            FetchError::Network(_) | FetchError::Damaged(_) => true,
            FetchError::Answer { status, .. } => {
                status.is_server_error() || *status == StatusCode::TOO_MANY_REQUESTS
            }
            _ => false,
        }
    }
}

/// The files of a commit, as the API lists them.
#[derive(Deserialize)]
struct Tree {
    /// The commit. The files are asked for by it rather than by the branch,
    /// which may move on while they are being fetched.
    sha: String,
    tree: Vec<Entry>,
    truncated: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Entry {
    path: String,
    /// What it is, in the numbers of Git: `100644` and `100755` are files.
    mode: String,
    /// The hash of the content.
    sha: String,
    #[serde(default)]
    size: u64,
}

impl Entry {
    /// Whether this is a file Cantara can show. A folder, a symbolic link and
    /// a submodule are not files, whatever they are called.
    fn is_wanted(&self) -> bool {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path);
        self.mode.starts_with("100") && SourceFileType::of(name).is_some()
    }
}

/// A GitHub repository at a branch, a tag or a commit.
#[derive(Debug, PartialEq)]
pub struct Source<'a> {
    owner: &'a str,
    repo: &'a str,
    reference: &'a str,
    token: Option<&'a str>,
}

impl<'a> Source<'a> {
    /// The repository a download is the archive of, if GitHub is where it
    /// comes from.
    pub fn of(download: &'a Download) -> Option<Self> {
        let path = download
            .url
            .strip_prefix(GITHUB.api)?
            .strip_prefix("/repos/")?;
        let mut parts = path.splitn(4, '/');
        let (owner, repo) = (parts.next()?, parts.next()?);
        if parts.next()? != "zipball" {
            return None;
        }
        Some(Source {
            owner,
            repo,
            // The newest commit of the default branch, whatever it is called.
            reference: parts.next().filter(|it| !it.is_empty()).unwrap_or("HEAD"),
            token: download.token.as_deref(),
        })
    }

    /// The repository as an archive. What `kept`, the archive fetched last
    /// time, has already is not fetched again.
    #[cfg(target_arch = "wasm32")]
    pub async fn archive(
        &self,
        client: &Client,
        kept: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, FetchError> {
        self.archive_from(&GITHUB, client, kept).await
    }

    async fn archive_from(
        &self,
        hosts: &Hosts,
        client: &Client,
        kept: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, FetchError> {
        let tree = self.tree(hosts, client).await?;
        let wanted = wanted(tree.tree, tree.truncated, Limits::default())?;
        let kept = kept.map(contents_by_hash).unwrap_or_default();

        let (commit, kept) = (tree.sha.as_str(), &kept);
        let files: Vec<(String, Vec<u8>)> = stream::iter(wanted)
            .map(|entry| async move {
                let content = match kept.get(&entry.sha) {
                    Some(content) => content.clone(),
                    None => self.file(hosts, client, commit, &entry).await?,
                };
                Ok::<_, FetchError>((entry.path, content))
            })
            .buffered(AT_ONCE)
            .try_collect()
            .await?;
        archive_of(self.repo, &files)
    }

    async fn tree(&self, hosts: &Hosts, client: &Client) -> Result<Tree, FetchError> {
        let what = format!("the files of {}/{}", self.owner, self.repo);
        let mut url = address(
            hosts.api,
            &["repos", self.owner, self.repo, "git", "trees"],
            self.reference,
        )?;
        url.set_query(Some("recursive=1"));
        let answer = self.authorized(client.get(url)).send().await?;
        Ok(succeeded(answer, &what)?.json().await?)
    }

    /// A file, asked for again where that may help.
    async fn file(
        &self,
        hosts: &Hosts,
        client: &Client,
        commit: &str,
        entry: &Entry,
    ) -> Result<Vec<u8>, FetchError> {
        for pause in PAUSES {
            match self.file_once(hosts, client, commit, entry).await {
                Err(error) if error.may_pass() => {
                    log::warn!("{error}; asking once more");
                    sleep(pause).await;
                }
                outcome => return outcome,
            }
        }
        self.file_once(hosts, client, commit, entry).await
    }

    async fn file_once(
        &self,
        hosts: &Hosts,
        client: &Client,
        commit: &str,
        entry: &Entry,
    ) -> Result<Vec<u8>, FetchError> {
        let request = if self.token.is_some() {
            // The server for the files refuses the question a browser asks
            // before it sends a token along. The API does not, and with a
            // token it answers thousands of requests an hour.
            let blobs = ["repos", self.owner, self.repo, "git", "blobs"];
            self.authorized(client.get(address(hosts.api, &blobs, &entry.sha)?))
                .header(header::ACCEPT, "application/vnd.github.raw+json")
        } else {
            // Without any header of our own, for the same reason.
            client.get(address(
                hosts.raw,
                &[self.owner, self.repo, commit],
                &entry.path,
            )?)
        };
        let content = succeeded(request.send().await?, &entry.path)?
            .bytes()
            .await?
            .to_vec();
        if hash_of(&content) != entry.sha {
            return Err(FetchError::Damaged(entry.path.clone()));
        }
        Ok(content)
    }

    fn authorized(&self, request: RequestBuilder) -> RequestBuilder {
        match self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }
}

/// An address below `host`. `path` may have several parts; every one is
/// escaped, as songs are called things like `Wohin soll ich gehn?`.
fn address(host: &str, parts: &[&str], path: &str) -> Result<Url, FetchError> {
    let mut url = Url::parse(host).map_err(|_| FetchError::Address(host.to_string()))?;
    url.path_segments_mut()
        .map_err(|()| FetchError::Address(host.to_string()))?
        .pop_if_empty()
        .extend(parts)
        .extend(path.split('/'));
    Ok(url)
}

fn succeeded(answer: reqwest::Response, what: &str) -> Result<reqwest::Response, FetchError> {
    let status = answer.status();
    if status.is_success() {
        Ok(answer)
    } else {
        Err(FetchError::Answer {
            status,
            what: what.to_string(),
        })
    }
}

/// The files to fetch. Refused before the first of them is, if they are more
/// than what may be unpacked afterwards.
fn wanted(entries: Vec<Entry>, cut_short: bool, limits: Limits) -> Result<Vec<Entry>, FetchError> {
    if cut_short {
        return Err(FetchError::ListCutShort);
    }
    let wanted: Vec<Entry> = entries.into_iter().filter(Entry::is_wanted).collect();
    if wanted.len() > limits.entries {
        return Err(Refused::TooManyEntries {
            found: wanted.len(),
            allowed: limits.entries,
        }
        .into());
    }
    if let Some(large) = wanted.iter().find(|entry| entry.size > limits.entry_bytes) {
        return Err(Refused::EntryTooLarge {
            name: large.path.clone(),
            declared: large.size,
            allowed: limits.entry_bytes,
        }
        .into());
    }
    let total = wanted
        .iter()
        .fold(0u64, |total, entry| total.saturating_add(entry.size));
    if total > limits.total_bytes {
        return Err(Refused::TooLarge {
            allowed: limits.total_bytes,
        }
        .into());
    }
    Ok(wanted)
}

/// What Git calls a file with this content.
fn hash_of(content: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", content.len()));
    hash.update(content);
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The files of an archive by the hashes of their contents. None if it cannot
/// be read: then everything is fetched.
fn contents_by_hash(archive: Vec<u8>) -> HashMap<String, Vec<u8>> {
    let mut contents = HashMap::new();
    let Ok(mut archive) = ZipArchive::new(Cursor::new(archive)) else {
        return contents;
    };
    let read = read_entries(&mut archive, Limits::default(), |_, reader| {
        let mut content = Vec::new();
        reader.read_to_end(&mut content)?;
        contents.insert(hash_of(&content), content);
        Ok(())
    });
    if let Err(refused) = read {
        log::warn!("{refused}; fetching the files anew");
    }
    contents
}

/// An archive of the files, in a folder named after the repository.
///
/// The folder is what GitHub's own archives have, and what is taken off when
/// they are unpacked. Without it, that would happen to the folder of a
/// repository that keeps all its songs in one.
fn archive_of(repo: &str, files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, FetchError> {
    // Not compressed: it goes into the browser's database, not over a network.
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (path, content) in files {
        writer.start_file(format!("{repo}/{path}"), options)?;
        writer.write_all(content)?;
    }
    Ok(writer.finish()?.into_inner())
}

#[cfg(target_arch = "wasm32")]
use gloo_timers::future::sleep;
#[cfg(not(target_arch = "wasm32"))]
use tokio::time::sleep;

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "the tests talk to a server of their own, and not on Android"
)]
mod tests {
    use super::*;
    use axum::extract::{Request, State};
    use axum::response::IntoResponse;
    use std::sync::{Arc, Mutex};

    const COMMIT: &str = "8ba4c5468ec5a7031a838d22d386685a9b05c902";

    fn download(url: &str) -> Download {
        Download {
            key: "web-github://church/songs".to_string(),
            url: url.to_string(),
            token: None,
        }
    }

    fn entry(path: &str, mode: &str, size: u64) -> Entry {
        Entry {
            path: path.to_string(),
            mode: mode.to_string(),
            sha: String::new(),
            size,
        }
    }

    fn songs(token: Option<&str>) -> Source<'_> {
        Source {
            owner: "church",
            repo: "songs",
            reference: "HEAD",
            token,
        }
    }

    /// The files in an archive, by the paths they have in the repository.
    fn unpacked(archive: Vec<u8>) -> Vec<(String, String)> {
        let mut files = Vec::new();
        let mut archive = ZipArchive::new(Cursor::new(archive)).unwrap();
        super::super::unpack(&mut archive, |path, reader| {
            let mut content = String::new();
            reader.read_to_string(&mut content)?;
            files.push((path.to_string_lossy().replace('\\', "/"), content));
            Ok(())
        })
        .unwrap();
        files
    }

    /// A GitHub with one repository. Every request it gets is written down.
    #[derive(Clone, Default)]
    struct FakeGitHub {
        files: Arc<Mutex<Vec<(String, String)>>>,
        /// With what the next requests for a file are answered instead.
        failures: Arc<Mutex<Vec<(u16, &'static str)>>>,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl FakeGitHub {
        async fn start(files: &[(&str, &str)]) -> (FakeGitHub, Hosts) {
            let github = FakeGitHub::default();
            github.serve(files);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let host = format!("http://{}", listener.local_addr().unwrap());
            let router = axum::Router::new()
                .fallback(Self::answer)
                .with_state(github.clone());
            tokio::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });
            let api: &'static str = format!("{host}/api").leak();
            let raw: &'static str = format!("{host}/raw").leak();
            (github, Hosts { api, raw })
        }

        fn serve(&self, files: &[(&str, &str)]) {
            *self.files.lock().unwrap() = files
                .iter()
                .map(|(path, content)| (path.to_string(), content.to_string()))
                .collect();
        }

        fn fail(&self, failures: &[(u16, &'static str)]) {
            *self.failures.lock().unwrap() = failures.to_vec();
        }

        /// What was asked for since the last time this was called.
        fn asked(&self) -> Vec<String> {
            let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
            asked.sort();
            asked
        }

        async fn answer(State(github): State<FakeGitHub>, request: Request) -> impl IntoResponse {
            let path = request.uri().path().to_string();
            let token = request
                .headers()
                .get(header::AUTHORIZATION)
                .map(|it| format!(" {}", it.to_str().unwrap()))
                .unwrap_or_default();
            github.asked.lock().unwrap().push(format!("{path}{token}"));

            let files = github.files.lock().unwrap().clone();
            if path == "/api/repos/church/songs/git/trees/HEAD" {
                let tree: Vec<_> = files
                    .iter()
                    .map(|(path, content)| {
                        serde_json::json!({
                            "path": path, "mode": "100644", "type": "blob",
                            "sha": hash_of(content.as_bytes()), "size": content.len(),
                        })
                    })
                    .collect();
                let body = serde_json::json!({"sha": COMMIT, "tree": tree, "truncated": false});
                return (StatusCode::OK, body.to_string());
            }
            if let Some((status, body)) = github.failures.lock().unwrap().pop() {
                return (StatusCode::from_u16(status).unwrap(), body.to_string());
            }
            files
                .into_iter()
                .find(|(name, content)| {
                    let raw = address("http://host/raw/church/songs", &[COMMIT], name).unwrap();
                    let blob = hash_of(content.as_bytes());
                    path == raw.path()
                        || path == format!("/api/repos/church/songs/git/blobs/{blob}")
                })
                .map_or((StatusCode::NOT_FOUND, String::new()), |(_, content)| {
                    (StatusCode::OK, content)
                })
        }
    }

    #[test]
    fn the_archive_addresses_of_github_are_recognised() {
        let newest = download("https://api.github.com/repos/church/songs/zipball");
        assert_eq!(Source::of(&newest), Some(songs(None)));

        let branch = download("https://api.github.com/repos/church/songs/zipball/feature/new");
        assert_eq!(Source::of(&branch).unwrap().reference, "feature/new");

        for other in [
            "https://songs.example/songs.zip",
            "https://api.github.com/repos/church/songs",
            "https://api.github.com/repos/church/songs/tarball",
            "https://api.github.com.example/repos/church/songs/zipball",
        ] {
            assert_eq!(Source::of(&download(other)), None, "{other}");
        }
    }

    #[test]
    fn a_name_is_escaped_in_an_address() {
        let url = address(
            GITHUB.raw,
            &["church", "songs", COMMIT],
            "Lieder/Wohin? #1 100%.song",
        );
        assert_eq!(
            url.unwrap().as_str(),
            format!(
                "https://raw.githubusercontent.com/church/songs/{COMMIT}/Lieder/Wohin%3F%20%231%20100%25.song"
            )
        );
    }

    #[test]
    fn a_content_has_the_hash_git_gives_it() {
        // What `git hash-object` says.
        assert_eq!(hash_of(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
        assert_eq!(
            hash_of(b"hello\n"),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
    }

    #[test]
    fn only_files_cantara_can_show_are_wanted() {
        let entries = vec![
            entry("Lieder", "040000", 0),
            entry("Lieder/a.song.yml", "100644", 1),
            entry("b.song", "100755", 1),
            entry("link.song", "120000", 1),
            entry("module.song", "160000", 0),
            entry("config.yml", "100644", 1),
        ];
        let wanted = wanted(entries, false, Limits::default()).unwrap();
        let paths: Vec<_> = wanted.iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(paths, ["Lieder/a.song.yml", "b.song"]);
    }

    #[test]
    fn what_could_not_be_unpacked_is_not_fetched() {
        let limits = Limits {
            total_bytes: 10,
            entry_bytes: 6,
            entries: 2,
            ..Limits::default()
        };
        let sizes = |sizes: &[u64], cut_short| {
            let entries = sizes
                .iter()
                .map(|size| entry("a.song", "100644", *size))
                .collect();
            wanted(entries, cut_short, limits)
        };
        assert!(sizes(&[5, 5], false).is_ok());
        assert!(matches!(
            sizes(&[6, 5], false),
            Err(FetchError::Refused(Refused::TooLarge { .. }))
        ));
        assert!(matches!(
            sizes(&[7], false),
            Err(FetchError::Refused(Refused::EntryTooLarge { .. }))
        ));
        assert!(matches!(
            sizes(&[1, 1, 1], false),
            Err(FetchError::Refused(Refused::TooManyEntries { .. }))
        ));
        assert!(matches!(sizes(&[1], true), Err(FetchError::ListCutShort)));
    }

    #[tokio::test]
    async fn a_repository_becomes_an_archive_with_its_folders() {
        let files = [
            ("Lieder/Wohin? #1.song", "one"),
            ("Lieder/Größe.song", "two"),
        ];
        let (github, hosts) = FakeGitHub::start(&files).await;
        let archive = songs(None).archive_from(&hosts, &Client::new(), None).await;
        let expected = files.map(|(path, content)| {
            // No file can have that in its name there.
            let path = if cfg!(windows) {
                path.replace('?', "？")
            } else {
                path.to_string()
            };
            (path, content.to_string())
        });
        assert_eq!(unpacked(archive.unwrap()), expected);
        assert_eq!(github.asked().len(), 3);
    }

    #[tokio::test]
    async fn only_what_has_changed_is_fetched_again() {
        let (github, hosts) = FakeGitHub::start(&[("a.song", "one"), ("b.song", "two")]).await;
        let (source, client) = (songs(None), Client::new());
        let first = source.archive_from(&hosts, &client, None).await.unwrap();
        github.asked();

        let again = source
            .archive_from(&hosts, &client, Some(first.clone()))
            .await;
        assert_eq!(again.unwrap(), first);
        let list = "/api/repos/church/songs/git/trees/HEAD".to_string();
        assert_eq!(github.asked(), std::slice::from_ref(&list));

        // One is new, one has another name, one is gone.
        github.serve(&[("c.song", "three"), ("d.song", "two")]);
        let changed = source.archive_from(&hosts, &client, Some(first)).await;
        assert_eq!(
            unpacked(changed.unwrap()),
            [("c.song", "three"), ("d.song", "two")].map(|(a, b)| (a.to_string(), b.to_string()))
        );
        let new = format!("/raw/church/songs/{COMMIT}/c.song");
        assert_eq!(github.asked(), [list, new]);
    }

    #[tokio::test]
    async fn a_kept_archive_that_cannot_be_read_does_no_harm() {
        let (_github, hosts) = FakeGitHub::start(&[("a.song", "one")]).await;
        let archive = songs(None)
            .archive_from(&hosts, &Client::new(), Some(b"<html>".to_vec()))
            .await;
        assert_eq!(unpacked(archive.unwrap()).len(), 1);
    }

    #[tokio::test]
    async fn a_private_repository_is_asked_for_with_its_token_from_the_api_alone() {
        let (github, hosts) = FakeGitHub::start(&[("a.song", "one")]).await;
        let archive = songs(Some("secret"))
            .archive_from(&hosts, &Client::new(), None)
            .await;
        assert_eq!(unpacked(archive.unwrap()).len(), 1);
        for request in github.asked() {
            assert!(request.starts_with("/api/"), "{request}");
            assert!(request.ends_with(" Bearer secret"), "{request}");
        }
    }

    #[tokio::test]
    async fn a_file_that_got_lost_is_asked_for_again() {
        let (github, hosts) = FakeGitHub::start(&[("a.song", "one")]).await;
        // Answered from the last to the first: cut short, then an error.
        github.fail(&[(503, ""), (200, "on")]);
        let archive = songs(None).archive_from(&hosts, &Client::new(), None).await;
        assert_eq!(unpacked(archive.unwrap())[0].1, "one");
        assert_eq!(github.asked().len(), 4);
    }

    #[tokio::test]
    async fn without_one_of_its_files_there_is_no_repository() {
        let (github, hosts) = FakeGitHub::start(&[("a.song", "one"), ("b.song", "two")]).await;
        github.fail(&[(404, "")]);
        let outcome = songs(None).archive_from(&hosts, &Client::new(), None).await;
        assert!(matches!(outcome, Err(FetchError::Answer { status, .. }) if status == 404));

        let nowhere = Source {
            repo: "other",
            ..songs(None)
        };
        let outcome = nowhere.archive_from(&hosts, &Client::new(), None).await;
        assert!(matches!(outcome, Err(FetchError::Answer { status, .. }) if status == 404));
    }
}
