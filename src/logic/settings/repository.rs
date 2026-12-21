//! Where the songs and other elements come from: local folders, archives on
//! the web, GitHub repositories and libraries on a Cantara server.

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
    /// Cleans up any temporary resources associated with this repository
    pub fn cleanup(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        match &self.repository_type {
            RepositoryType::RemoteZip(url) => {
                RepositoryType::cleanup_temp_dir(url);
            }
            RepositoryType::GitHub { owner, repo, .. } => {
                RepositoryType::cleanup_temp_dir(&RepositoryType::github_cache_key(owner, repo));
            }
            _ => {}
        }
    }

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
        let name = format!("{}/{}", owner, repo);
        Repository {
            name,
            removable: true,
            writing_permissions: false, // GitHub repositories are read-only
            repository_type: RepositoryType::GitHub { owner, repo, token },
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

    /// A repository that is a remote ZIP file which is downloaded and extracted temporarily.
    /// The String contains the URL to the ZIP file.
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
    /// The zipball of the default branch (main/master) is downloaded and extracted.
    GitHub {
        /// The owner of the GitHub repository (user or organization)
        owner: String,
        /// The name of the GitHub repository
        repo: String,
        /// An optional personal access token for authenticating with private repositories
        token: Option<String>,
    },
}

// On non-WASM platforms, extracted ZIPs are stored in TempDir instances on the filesystem.
#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static TEMP_DIRS: std::cell::RefCell<std::collections::HashMap<String, TempDir>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

// On WASM, extracted ZIP contents are stored in memory (virtual filesystem).
#[cfg(target_arch = "wasm32")]
thread_local! {
    pub(super) static WEB_FILES: std::cell::RefCell<std::collections::HashMap<String, Vec<u8>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Strips a `refs/heads/` or `refs/tags/` prefix from a git ref string,
/// returning just the branch or tag name.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn normalize_git_ref(ref_part: &str) -> &str {
    ref_part
        .strip_prefix("refs/heads/")
        .or_else(|| ref_part.strip_prefix("refs/tags/"))
        .unwrap_or(ref_part)
}

/// On WASM, transforms GitHub archive URLs to GitHub API zipball URLs
/// which support CORS headers required by browser fetch.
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
    /// Cleans up the temporary directory for a specific URL (desktop only).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn cleanup_temp_dir(url: &str) {
        TEMP_DIRS.with(|temp_dirs| {
            let mut temp_dirs = temp_dirs.borrow_mut();
            if temp_dirs.remove(url).is_some() {
                log::info!("Cleaned up temporary directory for URL: {}", url);
            }
        });
    }

    /// Returns the GitHub API zipball URL for a given owner and repo.
    /// This URL fetches the default branch's latest commit as a ZIP archive.
    pub fn github_zipball_url(owner: &str, repo: &str) -> String {
        format!("https://api.github.com/repos/{}/{}/zipball", owner, repo)
    }

    #[cfg(not(target_arch = "wasm32"))]
    /// Returns a cache key for a GitHub repository, used for temporary directory management.
    pub fn github_cache_key(owner: &str, repo: &str) -> String {
        format!("github://{}/{}", owner, repo)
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
    pub async fn get_files_async(&self) -> Vec<SourceFile> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self {
                RepositoryType::LocaleFilePath(path_string) => {
                    get_source_files(Path::new(&path_string))
                }
                RepositoryType::RemoteZip(url) => {
                    let mut files = vec![];
                    TEMP_DIRS.with(|temp_dirs| {
                        let temp_dirs = temp_dirs.borrow_mut();
                        if let Some(temp_dir) = temp_dirs.get(url) {
                            log::info!("Using existing temporary directory for URL: {}", url);
                            files = get_source_files(&archive_content_root(temp_dir.path()));
                        }
                    });
                    if files.is_empty() {
                        log::info!("Downloading and extracting ZIP file from URL: {}", url);
                        match self.download_and_extract_zip_async(url, None).await {
                            Ok(temp_dir) => {
                                let path = temp_dir.path().to_path_buf();
                                log::info!("Extracted ZIP file to temporary directory: {:?}", path);
                                files = get_source_files(&archive_content_root(&path));
                                TEMP_DIRS.with(|temp_dirs| {
                                    let mut temp_dirs = temp_dirs.borrow_mut();
                                    temp_dirs.insert(url.clone(), temp_dir);
                                });
                            }
                            Err(e) => {
                                log::error!("Failed to download or extract ZIP file: {}", e);
                            }
                        }
                    }
                    files
                }
                RepositoryType::GitHub { owner, repo, token } => {
                    let cache_key = Self::github_cache_key(owner, repo);
                    let url = Self::github_zipball_url(owner, repo);
                    let mut files = vec![];
                    TEMP_DIRS.with(|temp_dirs| {
                        let temp_dirs = temp_dirs.borrow_mut();
                        if let Some(temp_dir) = temp_dirs.get(&cache_key) {
                            log::info!(
                                "Using existing temporary directory for GitHub repo: {}/{}",
                                owner,
                                repo
                            );
                            files = get_source_files(&archive_content_root(temp_dir.path()));
                        }
                    });
                    if files.is_empty() {
                        log::info!("Downloading GitHub repository: {}/{}", owner, repo);
                        match self
                            .download_and_extract_zip_async(&url, token.as_deref())
                            .await
                        {
                            Ok(temp_dir) => {
                                let path = temp_dir.path().to_path_buf();
                                log::info!(
                                    "Extracted GitHub repo to temporary directory: {:?}",
                                    path
                                );
                                files = get_source_files(&archive_content_root(&path));
                                TEMP_DIRS.with(|temp_dirs| {
                                    let mut temp_dirs = temp_dirs.borrow_mut();
                                    temp_dirs.insert(cache_key, temp_dir);
                                });
                            }
                            Err(e) => {
                                log::error!("Failed to download GitHub repository: {}", e);
                            }
                        }
                    }
                    files
                }
                RepositoryType::Server {
                    instance,
                    tenant,
                    library,
                    offline,
                } => {
                    crate::logic::server::cache::files_of(*instance, *tenant, *library, *offline)
                        .await
                }
                _ => vec![],
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            match self {
                RepositoryType::Server {
                    instance,
                    tenant,
                    library,
                    offline,
                } => {
                    crate::logic::server::web::files_of(*instance, *tenant, *library, *offline)
                        .await
                }
                RepositoryType::RemoteZip(url) => {
                    let prefix = format!("web-zip://{}", url);
                    // Return cached files if already downloaded
                    let cached: Vec<SourceFile> = WEB_FILES.with(|files| {
                        files
                            .borrow()
                            .keys()
                            .filter(|k| k.starts_with(&prefix))
                            .filter_map(|path| {
                                Self::source_file_from_web_path_with_md5(path, &prefix)
                            })
                            .collect()
                    });
                    if !cached.is_empty() {
                        return cached;
                    }
                    // Download and extract in memory
                    let download_url = cors_friendly_url(url);
                    log::info!("Downloading ZIP from URL (web): {}", download_url);
                    self.download_and_extract_zip_wasm(&download_url, &prefix, None)
                        .await
                }
                RepositoryType::GitHub { owner, repo, token } => {
                    let prefix = format!("web-github://{}/{}", owner, repo);
                    // Return cached files if already downloaded
                    let cached: Vec<SourceFile> = WEB_FILES.with(|files| {
                        files
                            .borrow()
                            .keys()
                            .filter(|k| k.starts_with(&prefix))
                            .filter_map(|path| {
                                Self::source_file_from_web_path_with_md5(path, &prefix)
                            })
                            .collect()
                    });
                    if !cached.is_empty() {
                        return cached;
                    }
                    // Download and extract in memory
                    let download_url = Self::github_zipball_url(owner, repo);
                    log::info!("Downloading GitHub repo (web): {}/{}", owner, repo);
                    self.download_and_extract_zip_wasm(&download_url, &prefix, token.as_deref())
                        .await
                }
                _ => vec![],
            }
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
                    return count_source_files(Path::new(&path_string));
                }
                RepositoryType::RemoteZip(url) => {
                    if let Some(count) = Self::count_in_temp_dir(url) {
                        return count;
                    }
                }
                RepositoryType::GitHub { owner, repo, .. } => {
                    let cache_key = Self::github_cache_key(owner, repo);
                    if let Some(count) = Self::count_in_temp_dir(&cache_key) {
                        return count;
                    }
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
                _ => return 0,
            }
        }

        self.get_files_async().await.len()
    }

    /// How many files the already-unpacked copy of `cache_key` holds, if there
    /// is one.
    #[cfg(not(target_arch = "wasm32"))]
    fn count_in_temp_dir(cache_key: &str) -> Option<usize> {
        TEMP_DIRS.with(|temp_dirs| {
            temp_dirs
                .borrow()
                .get(cache_key)
                .map(|temp_dir| count_source_files(&archive_content_root(temp_dir.path())))
        })
    }

    /// Downloads a ZIP file and extracts it to the WASM in-memory VFS.
    #[cfg(target_arch = "wasm32")]
    async fn download_and_extract_zip_wasm(
        &self,
        download_url: &str,
        prefix: &str,
        token: Option<&str>,
    ) -> Vec<SourceFile> {
        let mut request = AsyncClient::new()
            .get(download_url)
            .header("User-Agent", "Cantara");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {}", token));
        }
        match request.send().await {
            Ok(response) => match response.bytes().await {
                Ok(bytes) => {
                    let cursor = std::io::Cursor::new(bytes);
                    match ZipArchive::new(cursor) {
                        Ok(mut archive) => {
                            // The same wrapper directory the desktop strips
                            // after extracting — see `archive_content_root`.
                            let wrapper = archive_wrapper_directory(&archive);
                            // The same bounded reading the desktop uses. A
                            // browser has no disk to fill, so a bomb fills the
                            // tab's memory instead and takes the service down
                            // that way rather than the other.
                            // Collected first, published afterwards.
                            //
                            // `read_entries` stops at the first thing it
                            // refuses, on the principle that half an archive is
                            // not a repository. Writing each file into
                            // `WEB_FILES` as it arrived quietly broke that: a
                            // ZIP whose *tenth* entry was a bomb or a hostile
                            // name still left nine files in the global map, and
                            // the code below then read them back and reported a
                            // working repository. The refusal was logged and
                            // otherwise had no effect.
                            //
                            // Staging costs one copy of an archive already
                            // bounded to `total_bytes`, which is the price of
                            // the contract actually holding.
                            let mut staged: Vec<(String, Vec<u8>)> = Vec::new();
                            let refused = crate::logic::archive::read_entries(
                                &mut archive,
                                crate::logic::archive::Limits::default(),
                                |path, entry| {
                                    let name = path.to_string_lossy().into_owned();
                                    let name = match &wrapper {
                                        Some(wrapper) => name
                                            .strip_prefix(wrapper.as_str())
                                            .unwrap_or(&name)
                                            .to_string(),
                                        None => name,
                                    };
                                    let mut content = Vec::new();
                                    std::io::Read::read_to_end(entry, &mut content)?;
                                    staged.push((format!("{}/{}", prefix, name), content));
                                    Ok(())
                                },
                            );
                            match refused {
                                Ok(()) => WEB_FILES.with(|files| {
                                    let mut files = files.borrow_mut();
                                    for (path, content) in staged {
                                        files.insert(path, content);
                                    }
                                }),
                                Err(refused) => log::error!("{refused}"),
                            }
                        }
                        Err(e) => log::error!("Failed to parse ZIP archive: {}", e),
                    }
                }
                Err(e) => log::error!("Failed to read response bytes: {}", e),
            },
            Err(e) => log::error!("Failed to download ZIP: {}", e),
        }
        WEB_FILES.with(|files| {
            files
                .borrow()
                .keys()
                .filter(|k| k.starts_with(prefix))
                .filter_map(|path| Self::source_file_from_web_path_with_md5(path, prefix))
                .collect()
        })
    }

    /// Reads a file from the web VFS by its virtual path.
    #[cfg(target_arch = "wasm32")]
    pub fn web_read_file(path: &str) -> Option<Vec<u8>> {
        WEB_FILES.with(|files| files.borrow().get(path).cloned())
    }

    /// Stores a file in the web VFS. Used for temporarily adding dropped files on WASM targets.
    #[cfg(target_arch = "wasm32")]
    pub fn store_web_file(path: &str, content: Vec<u8>) {
        WEB_FILES.with(|files| {
            files.borrow_mut().insert(path.to_string(), content);
        });
    }

    /// Creates a [SourceFile] from a web VFS path and computes its MD5 hash from the stored content.
    /// This is the preferred way to create SourceFiles on WASM because it includes the MD5 hash.
    #[cfg(target_arch = "wasm32")]
    fn source_file_from_web_path_with_md5(
        path: &str,
        repository_prefix: &str,
    ) -> Option<SourceFile> {
        let mut sf = SourceFile::from_web_path(path, repository_prefix)?;
        sf.md5_hash = WEB_FILES.with(|files| {
            files
                .borrow()
                .get(path)
                .map(|content| format!("{:x}", md5::compute(content)))
        });
        Some(sf)
    }

    /// Downloads a ZIP file and extracts it to a temporary directory asynchronously (desktop only).
    /// Optionally includes an authorization token for authenticated requests (e.g. private GitHub repos).
    #[cfg(not(target_arch = "wasm32"))]
    async fn download_and_extract_zip_async(
        &self,
        url: &str,
        token: Option<&str>,
    ) -> Result<TempDir, String> {
        let temp_dir = create_temp_dir()?;
        let zip_path = temp_dir.path().join("download.zip");
        #[allow(unused_mut)]
        let mut builder = AsyncClient::builder().http1_only();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            builder = builder.use_preconfigured_tls(mobile_tls_config());
        }
        let client = builder
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {}", e))?;
        let mut request = client.get(url).header("User-Agent", "Cantara");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {}", token));
        }
        let response = request
            .send()
            .await
            .map_err(|e| format!("Failed to download ZIP file: {}", e))?;
        if !response.status().is_success() {
            return Err(format!(
                "Failed to download ZIP file: HTTP status {}",
                response.status()
            ));
        }
        // Streamed to the file a chunk at a time, with a running total.
        //
        // It was `response.bytes()`, which reads the **whole** body into
        // memory before anything looks at it — so the archive limits below,
        // and the comment claiming they bound "how much of this machine an
        // archive gets", were both applied after the damage could already have
        // been done. A server can serve a hundred gigabytes to a request for a
        // song repository, and nothing here would have objected until it was
        // over.
        //
        // Two properties now, where there were none: the body never sits in
        // memory whole, and it stops at `download_bytes`.
        let limits = crate::logic::archive::Limits::default();
        let mut file = fs::File::create(&zip_path)
            .map_err(|e| format!("Failed to create temporary file: {}", e))?;
        let mut downloaded: u64 = 0;
        let mut response = response;
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|e| format!("Failed to read response body: {}", e))?;
            let Some(chunk) = chunk else {
                break;
            };
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > limits.download_bytes {
                return Err(format!(
                    "the download is larger than {} MB, which is more than a song \
                     repository should be",
                    limits.download_bytes / (1024 * 1024)
                ));
            }
            file.write_all(&chunk)
                .map_err(|e| format!("Failed to write to temporary file: {}", e))?;
        }
        drop(file);

        let file = fs::File::open(&zip_path)
            .map_err(|e| format!("Failed to open downloaded ZIP file: {}", e))?;
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("Failed to parse ZIP file: {}", e))?;

        // Through `archive::read_entries` rather than over the entries
        // directly. What it adds is a bound on how much of this machine an
        // archive gets and a guarantee that every path it hands back stays
        // under `temp_dir` — see that module for what an archive at somebody
        // else's URL can otherwise do. The destination is the only part that
        // differs from the web build's unpacking, which goes through the same
        // function.
        let destination = temp_dir.path().to_path_buf();
        crate::logic::archive::read_entries(&mut archive, limits, |path, contents| {
            let outpath = destination.join(path);
            if let Some(parent) = outpath.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut outfile = fs::File::create(&outpath)?;
            io::copy(contents, &mut outfile)?;
            Ok(())
        })
        .map_err(|refused| refused.to_string())?;

        // The download itself must not be left lying among what came out of
        // it.
        //
        // `archive_content_root` strips a zipball's wrapper directory —
        // `cantara-songrepo-4f2ab9c` — only when it is the *sole* entry in the
        // folder, and the wrapper's name carries the commit it was built from.
        // `download.zip` sitting beside it makes two entries, so the wrapper
        // was never stripped, so every file's `relative_path` began with a name
        // that changes on every update. The identifiers the detail view puts
        // in its URLs are derived from that path, and they are meant to outlive
        // both the download and the update: a link to a song stopped resolving
        // as soon as the repository was refreshed.
        //
        // Removed rather than downloaded elsewhere, because "elsewhere" is a
        // second temporary directory to create, clean up and get wrong on
        // Android.
        if let Err(error) = fs::remove_file(&zip_path) {
            // Not fatal. The repository is extracted and usable; what suffers
            // is the stability of its identifiers, and refusing the whole
            // download over it would be the worse trade.
            log::warn!("the downloaded archive could not be removed: {error}");
        }

        Ok(temp_dir)
    }
}

/// The single directory every entry of the archive lies in, `"name/"`, if there
/// is one.
///
/// The web build never writes the archive to a file system, so it has to spot
/// the wrapper directory in the entry names rather than after unpacking; the
/// reason for stripping it is the same as in [`archive_content_root`].
#[cfg(target_arch = "wasm32")]
fn archive_wrapper_directory<R: std::io::Read + std::io::Seek>(
    archive: &ZipArchive<R>,
) -> Option<String> {
    let mut names = archive
        .file_names()
        .filter_map(|name| name.ok())
        .filter(|name| !name.is_empty());
    let first = names.next()?;
    let wrapper = format!("{}/", first.split('/').next()?);

    names
        .all(|name| name.starts_with(&wrapper))
        .then_some(wrapper)
}

/// Where the content of an extracted archive actually begins.
///
/// A zipball from GitHub wraps the whole repository in a single directory whose
/// name carries the commit it was built from — `cantara-songrepo-4f2ab9c`. That
/// name changes with every update of the repository, so it must not end up in a
/// file's [`relative_path`](SourceFile::relative_path): the identifiers the
/// detail view puts into its URLs are derived from that, and they are supposed
/// to outlive both the download and the update. Stripping it also makes them
/// agree with the web build, which unpacks the same repository without the
/// wrapper.
///
/// Anything that is not wrapped in exactly one directory is returned unchanged.
#[cfg(not(target_arch = "wasm32"))]
fn archive_content_root(dir: &Path) -> PathBuf {
    let mut entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries.flatten(),
        Err(_) => return dir.to_path_buf(),
    };

    match (entries.next(), entries.next()) {
        (Some(only), None) if only.path().is_dir() => only.path(),
        _ => dir.to_path_buf(),
    }
}
