//! Repositories that are an archive somewhere on the network: a ZIP at a URL,
//! or a GitHub repository.
//!
//! Like a server's libraries they are kept on this device and work without a
//! network, and like there it depends on the platform where: in a folder on
//! the disk ([`cache`]) or in the browser's database ([`web`]). Both offer the
//! same functions, which are what [`RepositoryType`](super::RepositoryType)
//! calls.

use std::path::Path;

use zip::ZipArchive;

use crate::logic::archive::{Limits, Refused, read_entries};

#[cfg(not(target_arch = "wasm32"))]
mod cache;
// The other builds fetch the archive GitHub makes. They compile this for its
// tests, which need a server to fetch from.
#[cfg(any(target_arch = "wasm32", test))]
mod github;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
pub(super) use cache::{count, files_of, forget, look_again};
#[cfg(target_arch = "wasm32")]
pub(super) use web::{files_of, forget, look_again};

/// An archive on the network that is a repository.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Download {
    /// What the archive is kept under. In the browser also what the paths of
    /// its files begin with.
    pub key: String,
    /// Where it is fetched from.
    pub url: String,
    /// What a private GitHub repository asks for.
    pub token: Option<String>,
}

impl Download {
    /// The request that fetches the archive.
    fn request(&self, client: &reqwest::Client) -> reqwest::RequestBuilder {
        let request = client.get(&self.url);
        // GitHub answers no program that does not say who it is. A browser
        // says so itself, and asks a server for permission first where a page
        // wants to say something else, which not every server grants.
        #[cfg(not(target_arch = "wasm32"))]
        let request = request.header("User-Agent", "Cantara");
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }
}

/// Hands every file of an archive to `keep`, with its path in the repository.
///
/// Through [`read_entries`], which bounds how much of this device an archive
/// gets and sees to it that every path stays inside the repository.
///
/// A zipball from GitHub wraps the whole repository in a single directory whose
/// name carries the commit it was built from — `cantara-songrepo-4f2ab9c`. That
/// name changes with every update of the repository, so it must not end up in a
/// file's [`relative_path`](crate::logic::sourcefiles::SourceFile::relative_path):
/// the identifiers the detail view puts into its URLs are derived from that,
/// and they are supposed to outlive the update. So it is left out.
fn unpack<R: std::io::Read + std::io::Seek>(
    archive: &mut ZipArchive<R>,
    mut keep: impl FnMut(&Path, &mut dyn std::io::Read) -> std::io::Result<()>,
) -> Result<(), Refused> {
    let wrapper = wrapper_directory(archive);
    read_entries(archive, Limits::default(), |path, contents| {
        let path = wrapper
            .as_ref()
            .and_then(|wrapper| path.strip_prefix(wrapper).ok())
            .unwrap_or(path);
        keep(path, contents)
    })
}

/// The single directory every entry of the archive lies in, if there is one.
fn wrapper_directory<R: std::io::Read + std::io::Seek>(archive: &ZipArchive<R>) -> Option<String> {
    let mut names = archive
        .file_names()
        .filter_map(|name| name.ok())
        .filter(|name| !name.is_empty())
        .peekable();
    let wrapper = names.peek()?.split('/').next()?.to_string();
    let inside = format!("{wrapper}/");

    names
        .all(|name| name.starts_with(&inside))
        .then_some(wrapper)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// An archive of files that each contain their own name.
    pub(super) fn archive_of(names: &[&str]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("the entry can be started");
            writer
                .write_all(name.as_bytes())
                .expect("the entry can be written");
        }
        writer
            .finish()
            .expect("the archive is finished")
            .into_inner()
    }

    fn unpacked(names: &[&str]) -> Vec<String> {
        let mut archive =
            ZipArchive::new(Cursor::new(archive_of(names))).expect("the archive can be read");
        let mut paths = Vec::new();
        unpack(&mut archive, |path, contents| {
            std::io::copy(contents, &mut std::io::sink())?;
            paths.push(path.to_string_lossy().replace('\\', "/"));
            Ok(())
        })
        .expect("the archive is unpacked");
        paths
    }

    #[test]
    fn the_directory_github_wraps_a_repository_in_is_left_out() {
        assert_eq!(
            unpacked(&["songs-4f2ab9c/a.song", "songs-4f2ab9c/Lieder/b.song"]),
            ["a.song", "Lieder/b.song"]
        );
    }

    #[test]
    fn an_archive_without_such_a_directory_is_taken_as_it_is() {
        assert_eq!(
            unpacked(&["Lieder/a.song", "b.song"]),
            ["Lieder/a.song", "b.song"]
        );
        assert_eq!(unpacked(&["a.song"]), ["a.song"]);
    }
}
