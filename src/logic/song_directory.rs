//! The public song repositories, and the hymnals songs refer to.
//!
//! Both are lists kept in a repository of their own,
//! <https://github.com/CantaraProject/song-repository-directory>, so that they
//! can grow without a new Cantara. Three copies are known, the first that is
//! there and can be read is used:
//!
//! 1. what the network has, asked for once when the program starts,
//! 2. what it had the last time, kept on this device,
//! 3. what it had when this Cantara was built. `assets/song-directory/` is
//!    brought up to date by `packaging/scripts/fetch-song-directory.mjs`
//!    before every build in CI.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Where the current lists are. Answers a browser on another site as well.
const UPSTREAM: &str =
    "https://raw.githubusercontent.com/CantaraProject/song-repository-directory/master";

const REPOSITORIES_FILE: &str = "repositories.yml";
const HYMNARIES_FILE: &str = "hymnaries.yml";

const SHIPPED_REPOSITORIES: &str = include_str!("../../assets/song-directory/repositories.yml");
const SHIPPED_HYMNARIES: &str = include_str!("../../assets/song-directory/hymnaries.yml");

/// More than either list will ever need.
const MAX_BYTES: usize = 4 * 1024 * 1024;

/// A song repository anybody may use.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PublicRepository {
    pub name: String,
    /// The languages of what is in it, as codes such as `de`.
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub description: String,
    pub url: String,
}

impl PublicRepository {
    /// Owner and name on GitHub, which is the only place a public repository
    /// can be loaded from.
    pub fn github(&self) -> Option<(String, String)> {
        let path = self
            .url
            .trim()
            .strip_prefix("https://github.com/")?
            .trim_end_matches('/');
        let (owner, repo) = path.split_once('/')?;
        let repo = repo.strip_suffix(".git").unwrap_or(repo);
        // Both become part of an address that is asked for.
        let is_name = |part: &str| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        (is_name(owner) && is_name(repo)).then(|| (owner.to_string(), repo.to_string()))
    }

    fn is_in(&self, language: &str) -> bool {
        self.languages
            .iter()
            .any(|code| code.eq_ignore_ascii_case(language))
    }
}

/// A hymnal songs give their number in, see [`crate::logic::hymnals`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Hymnary {
    /// What a song's tag names it by: `de-eg` in `reference.de-eg`.
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub abbreviations: Vec<String>,
    #[serde(default)]
    pub description: String,
    pub year: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongDirectory {
    pub repositories: Vec<PublicRepository>,
    pub hymnaries: Vec<Hymnary>,
}

/// Why a list is not used.
#[derive(Debug, thiserror::Error)]
enum DirectoryError {
    #[error("it could not be fetched: {0}")]
    Network(#[from] reqwest::Error),
    #[error("it is larger than {MAX_BYTES} bytes")]
    TooLarge,
    #[error("it is not a list: {0}")]
    Malformed(#[from] serde_yaml::Error),
    #[error("there is nothing usable in it")]
    Empty,
}

/// Reads one of the lists.
///
/// An entry this version cannot read is left out rather than taking the whole
/// list with it. A list without a single usable entry is refused: whatever it
/// is, it must not replace one that works.
fn parse<T: DeserializeOwned>(
    text: &str,
    usable: impl Fn(&T) -> bool,
) -> Result<Vec<T>, DirectoryError> {
    let entries: Vec<serde_yaml::Value> = serde_yaml::from_str(text)?;
    let read: Vec<T> = entries
        .into_iter()
        .filter_map(|entry| match serde_yaml::from_value(entry) {
            Ok(entry) => Some(entry).filter(&usable),
            Err(error) => {
                log::warn!("an entry of the song directory is left out: {error}");
                None
            }
        })
        .collect();
    if read.is_empty() {
        return Err(DirectoryError::Empty);
    }
    Ok(read)
}

fn parse_repositories(text: &str) -> Result<Vec<PublicRepository>, DirectoryError> {
    parse(text, |repository: &PublicRepository| {
        repository.github().is_some()
    })
}

fn parse_hymnaries(text: &str) -> Result<Vec<Hymnary>, DirectoryError> {
    parse(text, |hymnary: &Hymnary| !hymnary.key.trim().is_empty())
}

/// Where the lists are kept for the time without a network.
trait Store {
    fn read(&self, file: &str) -> Option<String>;
    fn write(&self, file: &str, text: &str);
}

/// The place on this device.
struct Device;

#[cfg(not(target_arch = "wasm32"))]
impl Store for std::path::PathBuf {
    fn read(&self, file: &str) -> Option<String> {
        std::fs::read_to_string(self.join(file)).ok()
    }

    fn write(&self, file: &str, text: &str) {
        let written = std::fs::create_dir_all(self)
            .and_then(|()| crate::logic::atomic_file::write(&self.join(file), text));
        if let Err(error) = written {
            log::warn!("{file} cannot be kept in {}: {error}", self.display());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Device {
    fn folder() -> Option<std::path::PathBuf> {
        Some(crate::logic::disk_cache::root()?.join("song-directory"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Store for Device {
    fn read(&self, file: &str) -> Option<String> {
        Self::folder()?.read(file)
    }

    fn write(&self, file: &str, text: &str) {
        if let Some(folder) = Self::folder() {
            folder.write(file, text);
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Store for Device {
    fn read(&self, file: &str) -> Option<String> {
        crate::logic::web_storage::text(&format!("cantara-song-directory/{file}"))
    }

    fn write(&self, file: &str, text: &str) {
        crate::logic::web_storage::write_text(&format!("cantara-song-directory/{file}"), text);
    }
}

/// What is known without the network.
fn load(store: &impl Store) -> SongDirectory {
    fn first_usable<T>(
        kept: Option<String>,
        shipped: &str,
        parse: impl Fn(&str) -> Result<Vec<T>, DirectoryError>,
    ) -> Vec<T> {
        kept.and_then(|text| parse(&text).ok())
            .or_else(|| parse(shipped).ok())
            .unwrap_or_default()
    }
    SongDirectory {
        repositories: first_usable(
            store.read(REPOSITORIES_FILE),
            SHIPPED_REPOSITORIES,
            parse_repositories,
        ),
        hymnaries: first_usable(
            store.read(HYMNARIES_FILE),
            SHIPPED_HYMNARIES,
            parse_hymnaries,
        ),
    }
}

/// What the program works with, once it has been asked for.
static CURRENT: RwLock<Option<Arc<SongDirectory>>> = RwLock::new(None);

/// Whether the network has answered since the program was started.
static UP_TO_DATE: AtomicBool = AtomicBool::new(false);

/// The lists as they are known right now. Never waits for the network.
pub fn current() -> Arc<SongDirectory> {
    // A test must see neither what is kept on this computer nor what the
    // lists happen to say today.
    #[cfg(test)]
    return Arc::new(tests::directory());

    #[cfg(not(test))]
    {
        if let Ok(current) = CURRENT.read()
            && let Some(directory) = current.as_ref()
        {
            return directory.clone();
        }
        let directory = Arc::new(load(&Device));
        match CURRENT.write() {
            // The network may have been faster.
            Ok(mut current) => current.get_or_insert(directory).clone(),
            Err(_) => directory,
        }
    }
}

/// Asks the network for the current lists, unless it has already answered in
/// this run of the program, and keeps them for the time without one.
pub async fn refresh() {
    if UP_TO_DATE.load(Ordering::Relaxed) {
        return;
    }
    let (directory, complete) = fetch_all(UPSTREAM, &Device).await;
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(Arc::new(directory));
    }
    UP_TO_DATE.store(complete, Ordering::Relaxed);
}

/// The lists below `address`, each replaced by what `store` or this build has
/// where it cannot be had. Also says whether both could.
async fn fetch_all(address: &str, store: &impl Store) -> (SongDirectory, bool) {
    let mut directory = load(store);
    let repositories = fetch(address, REPOSITORIES_FILE, store, parse_repositories).await;
    let hymnaries = fetch(address, HYMNARIES_FILE, store, parse_hymnaries).await;
    let complete = repositories.is_some() && hymnaries.is_some();
    if let Some(repositories) = repositories {
        directory.repositories = repositories;
    }
    if let Some(hymnaries) = hymnaries {
        directory.hymnaries = hymnaries;
    }
    (directory, complete)
}

async fn fetch<T>(
    address: &str,
    file: &str,
    store: &impl Store,
    parse: impl Fn(&str) -> Result<Vec<T>, DirectoryError>,
) -> Option<Vec<T>> {
    let fetched = match download(&format!("{address}/{file}")).await {
        Ok(text) => parse(&text).map(|entries| (text, entries)),
        Err(error) => Err(error),
    };
    match fetched {
        Ok((text, entries)) => {
            // Only what could be read: a login page in place of the list must
            // not be what is there the next time.
            if store.read(file).as_deref() != Some(text.as_str()) {
                store.write(file, &text);
            }
            Some(entries)
        }
        Err(error) => {
            log::warn!("{file} of the song directory: {error}; using what is known");
            None
        }
    }
}

async fn download(url: &str) -> Result<String, DirectoryError> {
    #[cfg(not(target_arch = "wasm32"))]
    let client = crate::logic::settings::http_client_builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    #[cfg(target_arch = "wasm32")]
    #[allow(
        clippy::disallowed_methods,
        reason = "in a browser the client is the browser's own"
    )]
    let client = reqwest::Client::new();

    let response = client.get(url).send().await?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BYTES as u64)
    {
        return Err(DirectoryError::TooLarge);
    }
    let text = response.text().await?;
    if text.len() > MAX_BYTES {
        return Err(DirectoryError::TooLarge);
    }
    Ok(text)
}

/// The repositories in `language`, if one is given, that have every word of
/// `query` somewhere in their name, description, address or languages.
pub fn find<'a>(
    repositories: &'a [PublicRepository],
    query: &str,
    language: Option<&str>,
) -> Vec<&'a PublicRepository> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    repositories
        .iter()
        .filter(|repository| language.is_none_or(|language| repository.is_in(language)))
        .filter(|repository| {
            if words.is_empty() {
                return true;
            }
            let mut text = format!(
                "{} {} {}",
                repository.name, repository.description, repository.url
            );
            for code in &repository.languages {
                text.push(' ');
                text.push_str(code);
                for name in crate::logic::language::names_of(code) {
                    text.push(' ');
                    text.push_str(&name);
                }
            }
            let text = text.to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect()
}

/// Every language there is a repository in, with how many there are, sorted by
/// the name the user reads.
pub fn languages_of(repositories: &[PublicRepository]) -> Vec<(String, usize)> {
    let mut counted: std::collections::BTreeMap<String, usize> = Default::default();
    for repository in repositories {
        let codes: std::collections::BTreeSet<String> = repository
            .languages
            .iter()
            .map(|code| code.to_lowercase())
            .collect();
        for code in codes {
            *counted.entry(code).or_default() += 1;
        }
    }
    let mut languages: Vec<(String, usize)> = counted.into_iter().collect();
    languages.sort_by_key(|(code, _)| crate::logic::language::name_of(code).to_lowercase());
    languages
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    const REPOSITORIES: &str = "\
- name: Geistliches Liedgut
  languages: [de]
  description: Gemeinfreie Lieder
  url: https://github.com/example/hymns-de
- name: Hymns
  languages: [en, cy]
  description: Public domain
  url: https://github.com/example/hymns-en
";

    const HYMNARIES: &str = "\
- key: de-eg
  name: Evangelisches Gesangbuch
  abbreviations: [EG]
  description: Ohne Regionalteile
  year: 1993
  languages: [de]
- key: de-gl
  name: Glaubenslieder I
  abbreviations: [GL, GL I]
";

    /// The lists every test of the program sees as the current ones.
    pub(crate) fn directory() -> SongDirectory {
        SongDirectory {
            repositories: parse_repositories(REPOSITORIES).unwrap(),
            hymnaries: parse_hymnaries(HYMNARIES).unwrap(),
        }
    }

    fn repository(url: &str) -> PublicRepository {
        PublicRepository {
            name: String::new(),
            languages: Vec::new(),
            description: String::new(),
            url: url.to_string(),
        }
    }

    fn names(found: &[&PublicRepository]) -> Vec<String> {
        found.iter().map(|it| it.name.clone()).collect()
    }

    /// Serves the two files, each with a status, and gives the address.
    async fn serve(repositories: (u16, &'static str), hymnaries: (u16, &'static str)) -> String {
        use axum::{Router, http::StatusCode, routing::get};
        let answer = |(status, body): (u16, &'static str)| {
            get(move || async move { (StatusCode::from_u16(status).unwrap(), body) })
        };
        let router = Router::new()
            .route("/repositories.yml", answer(repositories))
            .route("/hymnaries.yml", answer(hymnaries));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    }

    /// Nothing listens here.
    const OFFLINE: &str = "http://127.0.0.1:1";

    /// What CI puts there before a build has to be usable without a network.
    #[test]
    fn the_lists_in_this_build_can_be_read() {
        assert!(!parse_repositories(SHIPPED_REPOSITORIES).unwrap().is_empty());
        assert!(!parse_hymnaries(SHIPPED_HYMNARIES).unwrap().is_empty());
    }

    #[test]
    fn an_entry_that_cannot_be_read_does_not_cost_the_others() {
        let text = format!(
            "- name: No address\n- just a text\n- name: Elsewhere\n  url: https://example.org/a/b\n{REPOSITORIES}"
        );
        assert_eq!(parse_repositories(&text).unwrap().len(), 2);
    }

    #[test]
    fn what_a_later_version_adds_is_ignored() {
        let text = "- key: x\n  name: X\n  publisher: somebody\n";
        assert_eq!(parse_hymnaries(text).unwrap()[0].name, "X");
    }

    #[test]
    fn something_that_is_no_list_is_refused() {
        for text in ["", "[]", "<html><body>Log in</body></html>", "a: b"] {
            assert!(parse_repositories(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn only_a_repository_on_github_can_be_added() {
        let expected = Some(("CantaraProject".to_string(), "hymns-de".to_string()));
        for url in [
            "https://github.com/CantaraProject/hymns-de",
            "https://github.com/CantaraProject/hymns-de/",
            "https://github.com/CantaraProject/hymns-de.git",
        ] {
            assert_eq!(repository(url).github(), expected, "{url}");
        }
        for url in [
            "",
            "https://github.com/CantaraProject",
            "https://gitlab.com/CantaraProject/hymns-de",
            "https://github.com/CantaraProject/hymns-de/tree/master",
            "https://github.com/CantaraProject/..",
            "https://github.com/CantaraProject/hymns?x=1",
        ] {
            assert_eq!(repository(url).github(), None, "{url}");
        }
    }

    #[tokio::test]
    async fn what_was_fetched_is_there_without_a_network() {
        let folder = tempfile::tempdir().unwrap();
        let store = folder.path().join("song-directory");

        let address = serve((200, REPOSITORIES), (200, HYMNARIES)).await;
        assert_eq!(fetch_all(&address, &store).await, (directory(), true));

        assert_eq!(fetch_all(OFFLINE, &store).await, (directory(), false));
        assert_eq!(load(&store), directory());
    }

    #[tokio::test]
    async fn without_a_network_from_the_start_the_shipped_lists_are_used() {
        let folder = tempfile::tempdir().unwrap();
        let store: PathBuf = folder.path().to_path_buf();
        let (offline, complete) = fetch_all(OFFLINE, &store).await;
        assert!(!complete);
        assert_eq!(
            offline.repositories,
            parse_repositories(SHIPPED_REPOSITORIES).unwrap()
        );
        assert_eq!(
            offline.hymnaries,
            parse_hymnaries(SHIPPED_HYMNARIES).unwrap()
        );
    }

    /// A captive portal answers everything with its login page, and with 200.
    #[tokio::test]
    async fn an_answer_that_is_no_list_replaces_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let store: PathBuf = folder.path().to_path_buf();
        store.write(REPOSITORIES_FILE, REPOSITORIES);
        store.write(HYMNARIES_FILE, HYMNARIES);

        let address = serve((200, "<html>Log in</html>"), (500, "")).await;
        assert_eq!(fetch_all(&address, &store).await, (directory(), false));
        assert_eq!(store.read(REPOSITORIES_FILE).as_deref(), Some(REPOSITORIES));
        assert_eq!(store.read(HYMNARIES_FILE).as_deref(), Some(HYMNARIES));
    }

    #[tokio::test]
    async fn one_list_is_renewed_although_the_other_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        let store: PathBuf = folder.path().to_path_buf();
        let address = serve((404, ""), (200, HYMNARIES)).await;
        let (fetched, complete) = fetch_all(&address, &store).await;
        assert!(!complete);
        assert_eq!(fetched.hymnaries, directory().hymnaries);
        assert_eq!(store.read(REPOSITORIES_FILE), None);
    }

    #[test]
    fn a_damaged_copy_on_this_device_is_passed_over() {
        let folder = tempfile::tempdir().unwrap();
        let store: PathBuf = folder.path().to_path_buf();
        store.write(REPOSITORIES_FILE, "- name: [");
        assert!(!load(&store).repositories.is_empty());
    }

    #[test]
    fn a_repository_is_found_by_its_text_and_by_its_language() {
        let all = directory().repositories;
        assert_eq!(find(&all, "", None).len(), 2);
        assert_eq!(
            names(&find(&all, "GEISTLICH", None)),
            ["Geistliches Liedgut"]
        );
        assert_eq!(names(&find(&all, "domain public", None)), ["Hymns"]);
        // The language in either language the program speaks.
        assert_eq!(names(&find(&all, "welsh", None)), ["Hymns"]);
        assert_eq!(names(&find(&all, "walisisch", None)), ["Hymns"]);
        assert!(find(&all, "hymns xylophon", None).is_empty());
    }

    #[test]
    fn the_language_narrows_what_the_search_finds() {
        let all = directory().repositories;
        assert_eq!(names(&find(&all, "", Some("EN"))), ["Hymns"]);
        assert!(find(&all, "geistlich", Some("en")).is_empty());
    }

    #[test]
    fn every_language_is_offered_once_with_its_count() {
        let mut all = directory().repositories;
        all.push(all[0].clone());
        let mut languages = languages_of(&all);
        languages.sort();
        let expected = [("cy", 1), ("de", 2), ("en", 1)];
        assert_eq!(
            languages,
            expected.map(|(code, count)| (code.to_string(), count))
        );
    }
}
