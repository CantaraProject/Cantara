//! Where the songs and other elements come from: local folders, archives on
//! the web, GitHub repositories and libraries on a Cantara server.

use super::downloads::{self, Download};
use super::*;

/// This struct reprents a repository
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Repository {
    /// A user given name for the repository which makes it easier to identify it
    pub name: String,

    /// Whether the repository is removable
    pub removable: bool,

    /// Whether the user has writing permissions to the repository
    pub writing_permissions: bool,

    /// The type of the repository-linked to it are additional information
    pub repository_type: RepositoryType,
}

impl Repository {
    pub fn new_local_folder(name: String, path: String) -> Self {
        Repository {
            name,
            removable: true,
            writing_permissions: true,
            repository_type: RepositoryType::LocaleFilePath(path),
        }
    }

    /// Creates a new repository that downloads and extracts a remote ZIP file.
    ///
    /// # Arguments
    /// * `name` - A user-friendly name for the repository
    /// * `url` - The URL to the ZIP file
    ///
    /// # Returns
    /// A new `Repository` instance configured to use a remote ZIP file
    pub fn new_remote_zip(name: String, url: String) -> Self {
        Repository {
            name,
            removable: true,
            writing_permissions: false, // ZIP repositories are read-only
            repository_type: RepositoryType::RemoteZip(url),
        }
    }

    /// Creates a new repository backed by a GitHub repository via the GitHub API.
    ///
    /// # Arguments
    /// * `owner` - The owner of the GitHub repository (user or organization)
    /// * `repo` - The name of the GitHub repository
    /// * `token` - An optional personal access token for private repositories
    ///
    /// # Returns
    /// A new `Repository` instance configured to use a GitHub repository
    pub fn new_github(owner: String, repo: String, token: Option<String>) -> Self {
        let name = format!("{owner}/{repo}");
        Repository {
            name,
            removable: true,
            writing_permissions: false, // GitHub repositories are read-only
            repository_type: RepositoryType::GitHub { owner, repo, token },
        }
    }

    /// A folder of this computer that the browser lets this page read, see
    /// `logic::web_folder`.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn new_web_folder(folder: uuid::Uuid, name: String) -> Self {
        Repository {
            name: name.clone(),
            removable: true,
            writing_permissions: false,
            repository_type: RepositoryType::WebFolder { folder, name },
        }
    }

    /// How many files this repository holds, for the settings page to show.
    ///
    /// Deliberately *not* the length of [`RepositoryType::get_files_async`]:
    /// that reads and hashes every file of the library, which is seconds of
    /// work for a number next to a folder name — and the settings page asked
    /// for it once per repository every time it was drawn.
    pub async fn get_source_file_count_async(&self) -> usize {
        self.repository_type.get_file_count_async().await
    }
}

/// The enum represents the different types of repositories.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum RepositoryType {
    /// A repository that is a local folder represented by a file path.
    LocaleFilePath(String),

    /// A repository that is a remote URL.
    /// Hint: This is not implemented yet!
    Remote(String),

    /// A repository that is a remote ZIP file. The String contains the URL to
    /// the ZIP file. It is downloaded and kept on this device, so the
    /// repository stays usable without a network, see `downloads`.
    RemoteZip(String),

    /// A library on a Cantara server. The server is the instance of
    /// [`Settings::server_instances`] with that uuid; the files are kept in a
    /// cache on this computer by version, so the library stays usable without
    /// a network. See [`crate::logic::server`].
    Server {
        instance: uuid::Uuid,
        tenant: uuid::Uuid,
        library: uuid::Uuid,
        /// Whether pictures, PDFs and videos are kept on this computer as
        /// well, so that the whole library works without a network. Songs and
        /// Markdown always are; without this, the rest is fetched when it is
        /// first used and let go again after a week unused (Q13).
        #[serde(default = "crate::logic::server::offline_by_default")]
        offline: bool,
    },

    /// A repository that is a GitHub repository, accessed via the GitHub API.
    /// The zipball of the default branch (main/master) is downloaded and kept
    /// on this device, like a [`RemoteZip`](Self::RemoteZip). A browser gets
    /// no zipball from GitHub and fetches the files instead.
    GitHub {
        /// The owner of the GitHub repository (user or organization)
        owner: String,
        /// The name of the GitHub repository
        repo: String,
        /// An optional personal access token for authenticating with private repositories
        token: Option<String>,
    },

    /// A folder of this computer, in the browser build. A page is given no
    /// path, only a handle, which the browser's database keeps under `folder`.
    /// Anywhere else there is nothing behind it. See `logic::web_folder`.
    WebFolder {
        folder: uuid::Uuid,
        /// What the folder itself is called.
        name: String,
    },
}

// On WASM, extracted ZIP contents are stored in memory (virtual filesystem).
#[cfg(target_arch = "wasm32")]
thread_local! {
    pub(super) static WEB_FILES: std::cell::RefCell<std::collections::HashMap<String, Vec<u8>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Strips a `refs/heads/` or `refs/tags/` prefix from a git ref string,
/// returning just the branch or tag name.
#[cfg(any(target_arch = "wasm32", test))]
fn normalize_git_ref(ref_part: &str) -> &str {
    ref_part
        .strip_prefix("refs/heads/")
        .or_else(|| ref_part.strip_prefix("refs/tags/"))
        .unwrap_or(ref_part)
}

/// On WASM, transforms GitHub archive URLs to GitHub API zipball URLs, which
/// are the ones `downloads::github` recognises a GitHub repository by: a page
/// cannot read an archive from GitHub, only the files one by one.
/// Non-GitHub URLs are returned unchanged.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn cors_friendly_url(url: &str) -> String {
    // Transform https://github.com/{owner}/{repo}/archive/... to
    // https://api.github.com/repos/{owner}/{repo}/zipball/{ref}
    if let Some(rest) = url.strip_prefix("https://github.com/") {
        let parts: Vec<&str> = rest.splitn(3, '/').collect();
        if parts.len() == 3 {
            let owner = parts[0];
            let repo = parts[1];
            if let Some(archive_path) = parts[2].strip_prefix("archive/") {
                let ref_part = archive_path.strip_suffix(".zip").unwrap_or(archive_path);
                return format!(
                    "https://api.github.com/repos/{}/{}/zipball/{}",
                    owner,
                    repo,
                    normalize_git_ref(ref_part)
                );
            }
        }
    }
    // Transform https://codeload.github.com/{owner}/{repo}/legacy.zip/{ref} and
    // https://codeload.github.com/{owner}/{repo}/zip/{ref} to
    // https://api.github.com/repos/{owner}/{repo}/zipball/{ref}
    if let Some(rest) = url.strip_prefix("https://codeload.github.com/") {
        let parts: Vec<&str> = rest.splitn(3, '/').collect();
        if parts.len() == 3 {
            let owner = parts[0];
            let repo = parts[1];
            let ref_path = parts[2]
                .strip_prefix("legacy.zip/")
                .or_else(|| parts[2].strip_prefix("zip/"));
            if let Some(ref_part) = ref_path {
                return format!(
                    "https://api.github.com/repos/{}/{}/zipball/{}",
                    owner,
                    repo,
                    normalize_git_ref(ref_part)
                );
            }
        }
    }
    url.to_string()
}

impl RepositoryType {
    /// Returns the GitHub API zipball URL for a given owner and repo.
    /// This URL fetches the default branch's latest commit as a ZIP archive.
    pub fn github_zipball_url(owner: &str, repo: &str) -> String {
        format!("https://api.github.com/repos/{owner}/{repo}/zipball")
    }

    /// The archive on the network this repository is, if it is one.
    pub(super) fn download(&self) -> Option<Download> {
        match self {
            RepositoryType::RemoteZip(url) => Some(Download {
                key: format!("web-zip://{url}"),
                #[cfg(target_arch = "wasm32")]
                url: cors_friendly_url(url),
                #[cfg(not(target_arch = "wasm32"))]
                url: url.clone(),
                token: None,
            }),
            RepositoryType::GitHub { owner, repo, token } => Some(Download {
                key: format!("web-github://{owner}/{repo}"),
                url: Self::github_zipball_url(owner, repo),
                token: token.clone(),
            }),
            _ => None,
        }
    }

    /// Forgets what is kept on this device of a downloaded repository, or the
    /// way to a folder in the browser build.
    pub async fn forget_download(&self) {
        if let Some(download) = self.download() {
            downloads::forget(&download).await;
        }
        #[cfg(target_arch = "wasm32")]
        if let RepositoryType::WebFolder { folder, .. } = self {
            crate::logic::web_folder::forget(*folder).await;
        }
    }

    /// Has the next look at the files find what has changed on the network.
    ///
    /// A folder and a server are read anew every time anyway. A download is
    /// otherwise only asked for once in a run of the program.
    pub async fn look_again(&self) {
        if let Some(download) = self.download() {
            downloads::look_again(&download).await;
        }
    }

    /// Parses a GitHub repository identifier string (e.g. `owner/repo` or
    /// `https://github.com/owner/repo`)
    /// into (owner, repo) tuple. Returns None if the format is invalid.
    pub fn parse_github_repo(input: &str) -> Option<(String, String)> {
        let trimmed = input.trim().trim_end_matches('/');

        // Try to parse as a full GitHub URL
        if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }

        // Try to parse as "owner/repo"
        let parts: Vec<&str> = trimmed.splitn(2, '/').collect();
        if parts.len() == 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            return Some((parts[0].to_string(), parts[1].to_string()));
        }

        None
    }

    /// Parses a GitHub archive ZIP URL (e.g. from a github.com/archive or codeload.github.com
    /// download link) into an `(owner, repo)` tuple. Returns `None` for non-GitHub URLs.
    ///
    /// Handles:
    /// - `https://github.com/{owner}/{repo}/archive/...`
    /// - `https://codeload.github.com/{owner}/{repo}/legacy.zip/...`
    /// - `https://codeload.github.com/{owner}/{repo}/zip/...`
    pub fn parse_github_from_zip_url(url: &str) -> Option<(String, String)> {
        // https://github.com/{owner}/{repo}/archive/...
        if let Some(rest) = url.strip_prefix("https://github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() == 3
                && !parts[0].is_empty()
                && !parts[1].is_empty()
                && parts[2].starts_with("archive/")
            {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }
        // https://codeload.github.com/{owner}/{repo}/legacy.zip/... or /zip/...
        if let Some(rest) = url.strip_prefix("https://codeload.github.com/") {
            let parts: Vec<&str> = rest.splitn(3, '/').collect();
            if parts.len() == 3
                && !parts[0].is_empty()
                && !parts[1].is_empty()
                && (parts[2].starts_with("legacy.zip/") || parts[2].starts_with("zip/"))
            {
                return Some((parts[0].to_string(), parts[1].to_string()));
            }
        }
        None
    }

    /// Get files which are provided by the repository asynchronously.
    ///
    /// Whatever lies on the network is kept on this device as well, and read
    /// from there when the network cannot be reached.
    pub async fn get_files_async(&self, progress: &Progress) -> Vec<SourceFile> {
        #[cfg(not(target_arch = "wasm32"))]
        use crate::logic::server::cache as server_library;
        #[cfg(target_arch = "wasm32")]
        use crate::logic::server::web as server_library;

        match self {
            #[cfg(not(target_arch = "wasm32"))]
            RepositoryType::LocaleFilePath(path_string) => {
                get_source_files_in_background(PathBuf::from(path_string), progress).await
            }
            RepositoryType::Server {
                instance,
                tenant,
                library,
                offline,
            } => server_library::files_of(*instance, *tenant, *library, *offline, progress).await,
            #[cfg(target_arch = "wasm32")]
            RepositoryType::WebFolder { folder, .. } => {
                crate::logic::web_folder::files_of(*folder, progress).await
            }
            _ => match self.download() {
                Some(download) => downloads::files_of(&download, progress).await,
                None => vec![],
            },
        }
    }

    /// How many files this repository holds.
    ///
    /// Where the files are already there — a local folder, or an archive that
    /// has been unpacked once already — only their names are looked at. That
    /// is all a count needs, and it is what keeps the settings page from
    /// reading the whole library from disk every time it is drawn. A
    /// repository that has not been fetched yet still has to be fetched, and
    /// then the ordinary scan answers.
    pub async fn get_file_count_async(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self {
                RepositoryType::LocaleFilePath(path_string) => {
                    let folder = PathBuf::from(path_string);
                    return in_background(move || count_source_files(&folder))
                        .await
                        .unwrap_or(0);
                }
                RepositoryType::Server {
                    instance, library, ..
                } => {
                    if let Some(count) =
                        crate::logic::server::cache::cached_count(*instance, *library)
                    {
                        return count;
                    }
                }
                _ => {
                    let Some(download) = self.download() else {
                        return 0;
                    };
                    let count = in_background(move || downloads::count(&download)).await;
                    if let Some(count) = count.flatten() {
                        return count;
                    }
                }
            }
        }

        #[cfg(target_arch = "wasm32")]
        if let RepositoryType::WebFolder { folder, .. } = self {
            return crate::logic::web_folder::count(*folder).await;
        }

        self.get_files_async(&Progress::default()).await.len()
    }

    /// Reads a file from the web VFS by its virtual path.
    #[cfg(target_arch = "wasm32")]
    pub fn web_read_file(path: &str) -> Option<Vec<u8>> {
        WEB_FILES.with(|files| files.borrow().get(path).cloned())
    }

    /// How large a file in the web VFS is, without copying it.
    #[cfg(target_arch = "wasm32")]
    pub fn web_file_length(path: &str) -> Option<usize> {
        WEB_FILES.with(|files| files.borrow().get(path).map(Vec::len))
    }

    /// Stores a file in the web VFS. Used for temporarily adding dropped files on WASM targets.
    #[cfg(target_arch = "wasm32")]
    pub fn store_web_file(path: &str, content: Vec<u8>) {
        WEB_FILES.with(|files| {
            files.borrow_mut().insert(path.to_string(), content);
        });
    }

    /// Takes a file out of the web VFS.
    #[cfg(target_arch = "wasm32")]
    pub fn forget_web_file(path: &str) {
        WEB_FILES.with(|files| files.borrow_mut().remove(path));
    }

    /// An address the content of a file in the web VFS can be fetched from, by
    /// every tab of this browser and for as long as this one is open. Takes up
    /// memory until it is revoked.
    #[cfg(target_arch = "wasm32")]
    pub fn web_file_address(path: &str) -> Option<String> {
        let content = WEB_FILES.with(|files| {
            let files = files.borrow();
            Some(js_sys::Uint8Array::from(files.get(path)?.as_slice()))
        })?;
        let blob = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&content)).ok()?;
        web_sys::Url::create_object_url_with_blob(&blob).ok()
    }
}
