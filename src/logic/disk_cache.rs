//! What this computer keeps of the libraries that lie elsewhere.
//!
//! A server's libraries ([`crate::logic::server::cache`]) and downloaded
//! repositories ([`crate::logic::settings`]) are both kept in the folder
//! [`root`] names, each as an index and the files of the versions it speaks
//! of. What the two have in common is here. The browser build has a database
//! instead, see `web_database`.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

/// The folder everything is kept in.
pub fn root() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        crate::logic::settings::get_settings_folder().map(|dir| dir.join("cache"))
    }
    #[cfg(not(target_os = "android"))]
    {
        #[cfg(all(feature = "test-harness", not(target_arch = "wasm32")))]
        if std::env::var_os(crate::logic::settings::TEST_FOLDER).is_some() {
            return crate::logic::settings::get_settings_folder().map(|dir| dir.join("cache"));
        }
        dirs::cache_dir()
            .map(|dir| dir.join("cantara"))
            .or_else(|| crate::logic::settings::get_settings_folder().map(|dir| dir.join("cache")))
    }
}

/// The index in `dir`, if there is one that can be read.
pub fn read_index<T: DeserializeOwned>(dir: &Path) -> Option<T> {
    let text = std::fs::read_to_string(dir.join("index.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Replaces the index in `dir`. Failing means only that the next start knows
/// less, so it is logged rather than returned.
pub fn write_index<T: Serialize>(dir: &Path, index: &T) {
    let written = std::fs::create_dir_all(dir).and_then(|()| {
        let text = serde_json::to_string(index).map_err(std::io::Error::other)?;
        crate::logic::atomic_file::write(&dir.join("index.json"), text)
    });
    if let Err(error) = written {
        log::warn!("{} cannot be kept: {error}", dir.display());
    }
}

/// Writes what a server answers into `target` and returns its SHA-256.
///
/// A piece at a time, so that it never lies in memory whole, and no further
/// than `limit` bytes: how much a server sends is up to that server.
pub async fn save_response(
    mut response: reqwest::Response,
    target: &Path,
    limit: Option<u64>,
) -> Result<String, String> {
    let mut file = std::fs::File::create(target).map_err(|error| error.to_string())?;
    let mut hash = Sha256::new();
    let mut arrived: u64 = 0;
    while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
        arrived = arrived.saturating_add(chunk.len() as u64);
        if let Some(limit) = limit.filter(|limit| arrived > *limit) {
            return Err(format!(
                "the download is larger than {} MB, which is more than a song \
                 repository should be",
                limit / (1024 * 1024)
            ));
        }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|error| error.to_string())?;
    }
    file.flush().map_err(|error| error.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}
