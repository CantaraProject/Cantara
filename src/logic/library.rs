//! The library as the user sees it: one entry per element, however many
//! repositories hold it.
//!
//! The same song often lies in more than one place — in a folder on this
//! computer and in a library on a server, say. Listing it once per place makes
//! the user choose between things that do not differ. So files with the same
//! name *and* the same content are one entry here, and the places they were
//! found in are kept beside it as its [`LibraryCopy`]s.
//!
//! Everything that shows the library or searches it works on the entries, a
//! plain `Vec<SourceFile>` in which each entry is represented by one of its
//! copies. Only what writes needs the others: a change made to an entry can go
//! to all of its copies or to some of them, and if it goes to some, the entry
//! falls apart into two, because the copies no longer have the same content.
//! See [`with_contents`] and [`group`].
//!
//! "The same content" leaves out one thing: the `uuid` tag a server writes into
//! a song that has none. A song in a folder and the same song on a server
//! differ by that line, and by nothing anybody ever put there. Each copy keeps
//! its own when a change goes to several — see [`content_for`].
//!
//! A classic `.song` that says nothing its `.song.yml` does not say as well is
//! one more copy of that one, in whichever repository either of them lies. It
//! is [`LibraryCopy::is_outdated`]: it never stands for the entry, and no
//! change is written to it. Where the two differ, they are two entries.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::library_progress::Progress;
#[cfg(not(target_arch = "wasm32"))]
use super::parallel::map_beside_the_window;
use super::settings::{Repository, RepositoryType};
use super::song_facts::{self, SongFacts};
use super::sourcefiles::{SourceFile, SourceFileType, read_source_file};
use cantara_api::song_identity;

/// Where a file was found.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Origin {
    /// The name the user gave the repository. Empty for a file that belongs to
    /// none, like one that was dropped onto the window.
    pub repository: String,

    /// What the repository *is*, as against what it is called: stays the same
    /// when it is renamed or unpacked somewhere else.
    pub key: String,

    /// Whether the repository lies somewhere on the network rather than in a
    /// folder of this device.
    pub cloud: bool,

    /// Whether a change can be written there to stay. A downloaded archive is
    /// replaced with every update, and would lose it.
    pub writable: bool,
}

impl Origin {
    pub fn of(repository: &Repository) -> Origin {
        let (key, cloud, writable) = match &repository.repository_type {
            RepositoryType::LocaleFilePath(path) => (
                format!("folder:{path}"),
                false,
                repository.writing_permissions,
            ),
            // Whether this account may change the library is the server's to
            // say, and it says so when the change arrives there.
            RepositoryType::Server {
                instance, library, ..
            } => (format!("server:{instance}/{library}"), true, true),
            RepositoryType::GitHub { owner, repo, .. } => {
                (format!("github:{owner}/{repo}"), true, false)
            }
            RepositoryType::RemoteZip(url) | RepositoryType::Remote(url) => {
                (format!("remote:{url}"), true, false)
            }
            RepositoryType::WebFolder { folder, .. } => {
                (format!("web-folder:{folder}"), false, false)
            }
        };
        Origin {
            repository: repository.name.clone(),
            key,
            cloud,
            writable,
        }
    }

    /// The origin of a file that was opened by itself, from no repository.
    fn single_file() -> Origin {
        Origin {
            writable: cfg!(not(target_arch = "wasm32")),
            ..Origin::default()
        }
    }
}

/// One file of one repository.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LibraryCopy {
    pub file: SourceFile,
    pub origin: Origin,
    /// What its content is compared by, `None` if it is not known. Filled in
    /// by [`identify`].
    pub content: Option<String>,
    /// Whether it is a song with notes. Filled in by [`identify`].
    pub has_notes: bool,
    /// The name and the content of the `.song.yml` that has made this classic
    /// `.song` redundant. Filled in by [`identify`].
    replaced_by: Option<(String, String)>,
}

impl LibraryCopy {
    pub fn new(file: SourceFile, origin: Origin) -> LibraryCopy {
        LibraryCopy {
            content: file.md5_hash.clone(),
            file,
            origin,
            has_notes: false,
            replaced_by: None,
        }
    }

    /// Whether it is a classic `.song` there is a `.song.yml` of that says the
    /// same.
    pub fn is_outdated(&self) -> bool {
        self.replaced_by.is_some()
    }

    /// Whether `other` is this copy at another time. Not decided by the path:
    /// a server's file gets a new one with every version, and so does an
    /// archive's with every update.
    pub fn is_same_place(&self, other: &LibraryCopy) -> bool {
        self.origin.key == other.origin.key
            && match (&self.file.relative_path, &other.file.relative_path) {
                (Some(one), Some(another)) => one == another,
                _ => self.file.path == other.file.path,
            }
    }
}

/// Where an entry of the library lies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Local,
    Cloud,
    Both,
}

/// The copies behind each entry of the library.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct CopyIndex {
    /// By the path of the copy that represents the entry.
    by_entry: HashMap<PathBuf, Vec<LibraryCopy>>,

    /// The entries that are called the same as another one, by the same path.
    namesakes: HashSet<PathBuf>,

    /// How many changes were made to the library here. A scan that was running
    /// during one has read files from before it — see
    /// [`crate::app_hooks::use_library_scan`].
    pub edits: u64,
}

impl CopyIndex {
    /// The copies of an entry, the one representing it first. An entry this
    /// knows nothing about is its own only copy.
    pub fn of(&self, entry: &SourceFile) -> Vec<LibraryCopy> {
        self.by_entry
            .get(&entry.path)
            .cloned()
            .unwrap_or_else(|| vec![LibraryCopy::new(entry.clone(), Origin::single_file())])
    }

    /// Whether an entry is a song with notes.
    pub fn has_notes(&self, entry: &SourceFile) -> bool {
        self.by_entry
            .get(&entry.path)
            .and_then(|copies| copies.first())
            .is_some_and(|copy| copy.has_notes)
    }

    /// Where an entry lies: on this device, in the cloud, or both.
    pub fn place_of(&self, entry: &SourceFile) -> Place {
        let copies = self.of(entry);
        let cloud = copies.iter().any(|copy| copy.origin.cloud);
        let local = copies.iter().any(|copy| !copy.origin.cloud);
        match (cloud, local) {
            (true, true) => Place::Both,
            (true, false) => Place::Cloud,
            _ => Place::Local,
        }
    }

    /// The other entries that are called the same as this one, and differ from
    /// it.
    pub fn namesakes_of(&self, entry: &SourceFile, entries: &[SourceFile]) -> Vec<SourceFile> {
        if !self.namesakes.contains(&entry.path) {
            return Vec::new();
        }
        entries
            .iter()
            .filter(|other| {
                other.path != entry.path
                    && other.file_type == entry.file_type
                    && other.file_name() == entry.file_name()
            })
            .cloned()
            .collect()
    }

    /// Every copy of every entry.
    pub fn all_of(&self, entries: &[SourceFile]) -> Vec<LibraryCopy> {
        entries.iter().flat_map(|entry| self.of(entry)).collect()
    }
}

/// Whether two files are the same element: called the same, and holding the
/// same.
///
/// A file whose content was not looked at — a long video — is only ever equal
/// to nothing: taking two different ones for the same would hide one of them.
pub fn is_same_element(one: &SourceFile, other: &SourceFile) -> bool {
    one.md5_hash.is_some()
        && one.md5_hash == other.md5_hash
        && one.file_type == other.file_type
        && one.file_name() == other.file_name()
}

/// Where `file` is in the library.
///
/// Something picked earlier may since have been grouped with another copy of
/// itself, which then stands for both; so what lies elsewhere but is the same
/// element counts as well.
pub fn position_of(entries: &[SourceFile], file: &SourceFile) -> Option<usize> {
    entries
        .iter()
        .position(|entry| entry.path == file.path)
        .or_else(|| {
            entries
                .iter()
                .position(|entry| is_same_element(entry, file))
        })
}

/// Works out what the content of each copy is to be compared by.
///
/// For most files that is the hash the scan has already made. A song is read
/// once more to leave its `uuid` tag out, but only if there is another file of
/// that name: there is nothing to compare the rest with.
pub fn identify(copies: &mut [LibraryCopy]) {
    identify_counted(copies, &Progress::default());
}

/// [`identify`], counting one step for each copy.
pub fn identify_counted(copies: &mut [LibraryCopy], progress: &Progress) {
    progress.expect_only(copies.len());
    let mut named: HashMap<String, usize> = HashMap::new();
    for copy in copies.iter() {
        *named.entry(copy.file.file_name().to_string()).or_default() += 1;
    }
    let content_of = |copy: &LibraryCopy| {
        let name = copy.file.file_name();
        let compared = named.get(name).is_some_and(|count| *count > 1);
        if compared
            && song_identity::can_carry(name)
            && let Ok(text) = read_source_file(&copy.file)
            && let Some((rest, _)) = song_identity::split(name, &text)
        {
            return Some(format!("{:x}", md5::compute(rest.as_bytes())));
        }
        copy.file.md5_hash.clone()
    };

    #[cfg(not(target_arch = "wasm32"))]
    let contents = map_beside_the_window(copies, content_of);
    #[cfg(target_arch = "wasm32")]
    let contents: Vec<Option<String>> = copies.iter().map(content_of).collect();

    for (copy, content) in copies.iter_mut().zip(contents) {
        copy.content = content;
    }
    identify_songs(copies, progress);
}

/// The two formats a song can lie side by side in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SongFormat {
    Classic,
    Yml,
}

fn song_format(file: &SourceFile) -> Option<SongFormat> {
    let name = file.file_name().to_lowercase();
    if name.ends_with(".song.yml") || name.ends_with(".song.yaml") {
        Some(SongFormat::Yml)
    } else if name.ends_with(".song") {
        Some(SongFormat::Classic)
    } else {
        None
    }
}

/// Finds out which songs have notes, and which classic ones a `.song.yml` of
/// the same name has made redundant.
fn identify_songs(copies: &mut [LibraryCopy], progress: &Progress) {
    let names_of_yml: HashSet<String> = copies
        .iter()
        .filter(|copy| song_format(&copy.file) == Some(SongFormat::Yml))
        .map(|copy| SourceFileType::display_name(copy.file.file_name()))
        .collect();
    // No other format can hold notes, so a classic song is only read where
    // there is something to compare it with.
    let compared_by = |copy: &LibraryCopy| match song_format(&copy.file)? {
        SongFormat::Yml => song_facts::of_file(&copy.file),
        SongFormat::Classic => names_of_yml
            .contains(&SourceFileType::display_name(copy.file.file_name()))
            .then(|| song_facts::of_file(&copy.file))
            .flatten(),
    };
    let facts_of = |copy: &LibraryCopy| {
        let facts = compared_by(copy);
        progress.step();
        facts
    };
    #[cfg(not(target_arch = "wasm32"))]
    let facts = map_beside_the_window(copies, facts_of);
    #[cfg(target_arch = "wasm32")]
    let facts: Vec<Option<Arc<SongFacts>>> = copies.iter().map(facts_of).collect();

    let mut newer: HashMap<String, Vec<(Arc<SongFacts>, String, String)>> = HashMap::new();
    for (copy, facts) in copies.iter_mut().zip(&facts) {
        if song_format(&copy.file) == Some(SongFormat::Yml)
            && let Some(facts) = facts
        {
            // Without a hash, as in a browser, it is known by its place: no
            // other file is the same one, but a classic song can still be
            // found to belong to it.
            let content = copy
                .content
                .get_or_insert_with(|| copy.file.path.to_string_lossy().to_string());
            let name = copy.file.file_name().to_string();
            newer
                .entry(SourceFileType::display_name(&name))
                .or_default()
                .push((facts.clone(), name, content.clone()));
        }
    }

    for (copy, facts) in copies.iter_mut().zip(facts) {
        copy.has_notes = facts.as_ref().is_some_and(|facts| facts.has_notes);
        copy.replaced_by = None;
        if song_format(&copy.file) != Some(SongFormat::Classic) {
            continue;
        }
        if let Some(facts) = facts
            && let Some(newer) = newer.get(&SourceFileType::display_name(copy.file.file_name()))
        {
            copy.replaced_by = newer
                .iter()
                .find(|(yml, _, _)| yml.covers(&facts))
                .map(|(_, name, content)| (name.clone(), content.clone()));
        }
    }
}

/// What to write to `copy` when the element, open as `open`, is to hold
/// `content`: the same, but that a song keeps the `uuid` tag it has there. Two
/// servers know the same song by two of them.
pub fn content_for(copy: &LibraryCopy, open: &SourceFile, content: &str) -> String {
    if copy.file.path == open.path {
        return content.to_string();
    }
    content_with_own_uuid(copy, content)
}

/// `content` with the `uuid` tag the song at `copy` has, if it has one.
pub fn content_with_own_uuid(copy: &LibraryCopy, content: &str) -> String {
    let name = copy.file.file_name();
    let Some((rest, _)) = song_identity::split(name, content) else {
        return content.to_string();
    };
    let own = read_source_file(&copy.file)
        .ok()
        .and_then(|text| song_identity::split(name, &text)?.1);
    own.and_then(|uuid| song_identity::insert(name, &rest, uuid))
        .unwrap_or(rest)
}

/// Puts copies of the same element together into entries, sorted as the list
/// shows them.
///
/// A copy on this device represents its entry if there is one: it is there
/// without a network. Otherwise the order of the repositories decides. A
/// classic song that is no longer needed never does.
pub fn group(copies: Vec<LibraryCopy>) -> (Vec<SourceFile>, CopyIndex) {
    let mut entries: Vec<Vec<LibraryCopy>> = Vec::new();
    let mut known: HashMap<(String, SourceFileType, String), usize> = HashMap::new();
    let mut seen = HashSet::new();

    for copy in copies {
        // A folder and one inside it can both be repositories. What lies in
        // both is still one file, not two copies.
        if !seen.insert(copy.file.path.clone()) {
            continue;
        }
        let own = copy
            .content
            .clone()
            .map(|content| (copy.file.file_name().to_string(), content));
        let Some((name, content)) = copy.replaced_by.clone().or(own) else {
            entries.push(vec![copy]);
            continue;
        };
        let element = (name, copy.file.file_type, content);
        match known.get(&element) {
            Some(&entry) => entries[entry].push(copy),
            None => {
                known.insert(element, entries.len());
                entries.push(vec![copy]);
            }
        }
    }

    let mut files = Vec::with_capacity(entries.len());
    let mut by_entry = HashMap::with_capacity(entries.len());
    for mut copies in entries {
        // Stable, so that the repositories keep their order otherwise.
        copies.sort_by_key(|copy| (copy.is_outdated(), copy.origin.cloud));
        let Some(first) = copies.first() else {
            continue;
        };
        files.push(first.file.clone());
        by_entry.insert(first.file.path.clone(), copies);
    }
    files.sort();

    let mut named: HashMap<&str, usize> = HashMap::new();
    for file in &files {
        *named.entry(file.file_name()).or_default() += 1;
    }
    let namesakes = files
        .iter()
        .filter(|file| named.get(file.file_name()).is_some_and(|count| *count > 1))
        .map(|file| file.path.clone())
        .collect();

    let index = CopyIndex {
        by_entry,
        namesakes,
        edits: 0,
    };
    (files, index)
}

/// What `copies` are once each of `written` has been written to its path.
pub fn with_contents(
    mut copies: Vec<LibraryCopy>,
    written: &[(PathBuf, String)],
) -> Vec<LibraryCopy> {
    for (path, content) in written {
        for copy in copies.iter_mut().filter(|copy| copy.file.path == *path) {
            copy.file.md5_hash = Some(format!("{:x}", md5::compute(content.as_bytes())));
        }
    }
    copies
}

/// What `copies` are once the file at `from` has been renamed to `to`, in the
/// same folder.
pub fn with_renamed(mut copies: Vec<LibraryCopy>, from: &Path, to: &Path) -> Vec<LibraryCopy> {
    let name = to
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    for copy in copies.iter_mut().filter(|copy| copy.file.path == from) {
        copy.file.path = to.to_path_buf();
        copy.file.name = SourceFileType::display_name(&name);
        copy.file.relative_path =
            copy.file
                .relative_path
                .as_deref()
                .map(|old| match old.rsplit_once('/') {
                    Some((folder, _)) => format!("{folder}/{name}"),
                    None => name.clone(),
                });
    }
    copies
}

/// What `copies` are once the files at `gone` have been deleted.
pub fn without(mut copies: Vec<LibraryCopy>, gone: &[PathBuf]) -> Vec<LibraryCopy> {
    copies.retain(|copy| !gone.contains(&copy.file.path));
    copies
}

/// Where in `entries` the element is that was open as `open` before the
/// library changed.
///
/// The place it was read from first: that is still the same element when its
/// content has changed. Failing that, wherever the same element is now — it
/// may have been moved to another repository.
pub fn find_again(entries: &[SourceFile], index: &CopyIndex, open: &LibraryCopy) -> Option<usize> {
    entries
        .iter()
        .position(|entry| index.of(entry).iter().any(|copy| copy.is_same_place(open)))
        .or_else(|| {
            entries
                .iter()
                .position(|entry| is_same_element(entry, &open.file))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(repository: &str, cloud: bool, relative_path: &str, content: &str) -> LibraryCopy {
        let file_name = relative_path.rsplit('/').next().unwrap();
        LibraryCopy::new(
            SourceFile {
                name: SourceFileType::display_name(file_name),
                path: PathBuf::from(format!("/{repository}/{relative_path}")),
                file_type: SourceFileType::of(file_name).unwrap(),
                md5_hash: Some(format!("{:x}", md5::compute(content))),
                relative_path: Some(relative_path.to_string()),
            },
            Origin {
                repository: repository.to_string(),
                key: repository.to_string(),
                cloud,
                writable: true,
            },
        )
    }

    /// A classic song and the same one as YAML count as one as long as the
    /// newer file says everything the older one does, wherever they lie.
    #[test]
    fn a_classic_song_goes_into_its_yml_until_they_differ() {
        let classic = "#title: Lob\n#author: Somebody\n\nLobe den Herren\n";
        let song = crate::logic::export::song_from_content("Lob.song", classic).unwrap();
        let yml = cantara_songlib::exporter::song_yml::song_yml_from_song(&song).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let on_disk = |repository: &str, name: &str, content: &str, cloud| {
            let path = folder.path().join(repository).join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            let mut copy = copy(repository, cloud, name, content);
            copy.file.path = path;
            copy
        };
        let entries_of = |mut copies: Vec<LibraryCopy>| {
            identify(&mut copies);
            group(copies)
        };

        let old = on_disk("local", "Lob.song", classic, false);
        let new = on_disk("cloud", "Lob.song.yml", &yml, true);
        let (files, index) = entries_of(vec![old.clone(), new.clone()]);
        assert_eq!(files, vec![new.file.clone()]);
        let copies = index.of(&new.file);
        assert_eq!(copies.len(), 2);
        assert!(!copies[0].is_outdated() && copies[1].is_outdated());

        // Alone it is an ordinary song.
        assert_eq!(entries_of(vec![old.clone()]).0, vec![old.file.clone()]);

        // In a browser there are no hashes.
        let mut unhashed = vec![old.clone(), new.clone()];
        unhashed
            .iter_mut()
            .for_each(|copy| copy.file.md5_hash = None);
        assert_eq!(entries_of(unhashed).0.len(), 1);

        let changed = on_disk(
            "other",
            "Lob.song",
            &classic.replace("Herren", "Herrn"),
            false,
        );
        let (files, _) = entries_of(vec![old, new, changed.clone()]);
        assert_eq!(files.len(), 2);
        assert!(files.contains(&changed.file));
    }

    /// Changes copies the way the editor does. The files are not there to be
    /// read, so they are compared by their hashes.
    fn write(copies: Vec<LibraryCopy>, paths: &[&Path], content: &str) -> Vec<LibraryCopy> {
        let written: Vec<_> = paths
            .iter()
            .map(|path| (path.to_path_buf(), content.to_string()))
            .collect();
        let mut copies = with_contents(copies, &written);
        identify(&mut copies);
        copies
    }

    #[test]
    fn a_picked_file_is_found_by_its_place_or_by_what_it_is() {
        let entries = [
            copy("folder", false, "A.song", "la").file,
            copy("folder", false, "B.song", "lo").file,
        ];
        // Changed since it was picked.
        let changed = copy("folder", false, "B.song", "le").file;
        assert_eq!(position_of(&entries, &changed), Some(1));
        // Picked where another copy stands for it now.
        let elsewhere = copy("cloud", true, "B.song", "lo").file;
        assert_eq!(position_of(&entries, &elsewhere), Some(1));

        let gone = copy("cloud", true, "C.song", "lo").file;
        assert_eq!(position_of(&entries, &gone), None);
    }

    #[test]
    fn the_same_file_in_two_repositories_is_one_entry() {
        let (entries, index) = group(vec![
            copy("cloud", true, "A.song", "la"),
            copy("folder", false, "Lieder/A.song", "la"),
        ]);

        assert_eq!(entries.len(), 1);
        // Represented by the copy that is there without a network.
        assert_eq!(entries[0].path, PathBuf::from("/folder/Lieder/A.song"));
        assert_eq!(index.of(&entries[0]).len(), 2);
        assert_eq!(index.place_of(&entries[0]), Place::Both);
    }

    #[test]
    fn name_and_content_both_have_to_agree() {
        let (entries, _) = group(vec![
            copy("folder", false, "A.song", "la"),
            copy("cloud", true, "A.song", "lala"),
            copy("cloud", true, "B.song", "la"),
            copy("cloud", true, "A.song.yml", "la"),
        ]);

        assert_eq!(entries.len(), 4);
    }

    #[test]
    fn two_folders_are_not_local_and_cloud() {
        let (entries, index) = group(vec![
            copy("one", false, "A.song", "la"),
            copy("two", false, "A.song", "la"),
        ]);

        assert_eq!(entries.len(), 1);
        assert_eq!(index.place_of(&entries[0]), Place::Local);
    }

    #[test]
    fn an_entry_without_a_namesake_says_where_it_lies_too() {
        let (entries, index) = group(vec![
            copy("cloud", true, "A.song", "la"),
            copy("folder", false, "B.song", "lo"),
        ]);

        let place = |name: &str| {
            let entry = entries.iter().find(|entry| entry.file_name() == name);
            index.place_of(entry.expect("the entry is there"))
        };
        assert_eq!(place("A.song"), Place::Cloud);
        assert_eq!(place("B.song"), Place::Local);

        // A file that was dropped onto the window is in no repository.
        let dropped = copy("nowhere", false, "C.song", "li").file;
        assert_eq!(index.place_of(&dropped), Place::Local);
    }

    /// Two long videos of the same name may be anything.
    #[test]
    fn files_that_were_not_read_stay_apart() {
        let mut one = copy("folder", false, "Clip.mp4", "");
        let mut two = copy("cloud", true, "Clip.mp4", "");
        one.content = None;
        two.content = None;

        assert_eq!(group(vec![one, two]).0.len(), 2);
    }

    /// A folder that is a repository inside another repository.
    #[test]
    fn one_file_found_twice_is_not_two_copies() {
        let mut inner = copy("folder", false, "Lieder/A.song", "la");
        inner.origin.key = "inner".to_string();
        inner.file.relative_path = Some("A.song".to_string());
        let (entries, index) = group(vec![copy("folder", false, "Lieder/A.song", "la"), inner]);

        assert_eq!(index.of(&entries[0]).len(), 1);
    }

    #[test]
    fn a_change_to_one_copy_splits_the_entry_and_to_all_does_not() {
        let copies = vec![
            copy("folder", false, "A.song", "la"),
            copy("cloud", true, "A.song", "la"),
        ];
        let folder = PathBuf::from("/folder/A.song");
        let cloud = PathBuf::from("/cloud/A.song");

        let everywhere = write(copies.clone(), &[&folder, &cloud], "lala");
        assert_eq!(group(everywhere).0.len(), 1);

        let one = write(copies.clone(), &[&cloud], "lala");
        let (entries, index) = group(one.clone());
        assert_eq!(entries.len(), 2);
        // Now that there are two of the name, each says where it is.
        let mut places: Vec<_> = entries.iter().map(|entry| index.place_of(entry)).collect();
        places.sort_by_key(|place| *place == Place::Local);
        assert_eq!(places, [Place::Cloud, Place::Local]);

        // The changed copy is what stays open, although the entry was
        // represented by the other.
        let open = find_again(&entries, &index, &copies[1]).unwrap();
        assert_eq!(entries[open].path, cloud);

        // And making them equal again makes them one again.
        let again = write(one, &[&cloud], "la");
        assert_eq!(group(again).0.len(), 1);
    }

    /// What a server does to a song that is put there: the same song, one line
    /// more.
    #[test]
    fn a_song_and_its_copy_on_a_server_are_one_entry() {
        let song = "#title: A\n\nLa la\n";
        let uuid = uuid::Uuid::from_u128(7);
        let tagged = song_identity::insert("A.song", song, uuid).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let stored = |folder: &str, cloud: bool, content: &str| {
            let path = directory.path().join(folder).join("A.song");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            let mut copy = copy(folder, cloud, "A.song", content);
            copy.file.path = path;
            copy
        };
        let mut copies = vec![
            stored("folder", false, song),
            stored("server", true, &tagged),
        ];
        assert_ne!(copies[0].file.md5_hash, copies[1].file.md5_hash);
        identify(&mut copies);
        assert_eq!(group(copies.clone()).0.len(), 1);

        // A change to both leaves each with the identity it had.
        let changed = "#title: A\n\nLa la la\n";
        assert_eq!(content_for(&copies[0], &copies[0].file, changed), changed);
        let to_server = content_for(&copies[1], &copies[0].file, changed);
        assert_eq!(
            song_identity::split("A.song", &to_server),
            Some((changed.to_string(), Some(uuid)))
        );
        // Also when the one that is open has the tag and the other has not.
        assert_eq!(
            content_for(&copies[0], &copies[1].file, &to_server),
            changed
        );
    }

    #[test]
    fn a_renamed_copy_keeps_its_folder() {
        let copies = with_renamed(
            vec![copy("folder", false, "Lieder/A.song.yml", "la")],
            Path::new("/folder/Lieder/A.song.yml"),
            Path::new("/folder/Lieder/B.song.yml"),
        );

        assert_eq!(copies[0].file.name, "B");
        assert_eq!(
            copies[0].file.relative_path.as_deref(),
            Some("Lieder/B.song.yml")
        );
    }

    /// A server's file is somewhere else after every change to it.
    #[test]
    fn an_open_element_is_found_again_after_a_new_version() {
        let before = copy("cloud", true, "A.song", "la");
        let mut after = copy("cloud", true, "A.song", "lala");
        after.file.path = PathBuf::from("/cloud/newer version/A.song");
        let (entries, index) = group(vec![copy("folder", false, "A.song", "la"), after]);

        let open = find_again(&entries, &index, &before).unwrap();
        assert_eq!(index.of(&entries[open])[0].origin.key, "cloud");
    }
}
