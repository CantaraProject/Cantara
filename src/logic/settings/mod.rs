//! This module contains the logic and structures for managing, loading and saving the program's settings.

use crate::logic::css::{CssFontFamily, CssString};
use crate::logic::library::{LibraryCopy, Origin};
use crate::logic::library_progress::Progress;
use crate::logic::parallel::in_background;
use crate::logic::reorder;
use crate::logic::sourcefiles::{ImageSourceFile, SourceFile, SourceFileType, read_source_file};
use crate::logic::tag_mapping::TagMapping;
use std::collections::{BTreeMap, HashSet};
// The directory scan and the paths it works on exist on the desktop only; the
// web build reads its repositories from an in-memory VFS instead.
#[cfg(not(target_arch = "wasm32"))]
use crate::logic::sourcefiles::{count_source_files, get_source_files_in_background};
// `Path` goes with the directory scan above and so is desktop-only; `PathBuf`
// is not — `repository_folder` hands one back on every target.
use dioxus::prelude::*;
use rgb::*;
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::{fs, io};
use uuid::Uuid;

mod css_values;
mod design;
mod division;
mod downloads;
mod font;
mod monitor;
#[cfg(not(target_arch = "wasm32"))]
mod platform;
mod presenter;
mod repository;
pub mod safety;
mod shipped_designs;
mod stream;

pub use css_values::*;
pub use design::*;
pub use division::*;
pub use font::*;
pub use monitor::*;
#[cfg(not(target_arch = "wasm32"))]
pub use platform::*;
pub use presenter::*;
pub use repository::*;
pub use stream::*;

/// Why the settings could not be saved.
///
/// The messages name what could not be written, for the dialog that says so.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("the settings could not be encoded: {0}")]
    Encode(serde_json::Error),
    #[cfg(target_arch = "wasm32")]
    #[error("this browser offers no local storage")]
    NoBrowserStorage,
    #[cfg(target_arch = "wasm32")]
    #[error("the browser refused to store the settings")]
    BrowserRefused,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("no settings file location could be determined")]
    NoLocation,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{} could not be created: {source}", folder.display())]
    CreateFolder { folder: PathBuf, source: io::Error },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{} could not be written: {source}", file.display())]
    Write { file: PathBuf, source: io::Error },
}

/// The settings as a context: the program's signal, under a type of its own so
/// that no other `Signal<Settings>` can be taken for it. See
/// [`crate::logic::contexts`] for why.
#[derive(Clone, Copy)]
pub struct SettingsContext(pub Signal<Settings>);

/// Returns the settings of the program
///
/// # Panics
/// When the settings are not available -> if you call this function before they are set in the main function.
pub fn use_settings() -> Signal<Settings> {
    use_context::<SettingsContext>().0
}

/// The settings, if something above the component provides them.
///
/// For the places where missing settings are not a reason to fail — a
/// presentation window drawn without the main window around it.
pub fn try_settings() -> Option<Signal<Settings>> {
    try_consume_context::<SettingsContext>().map(|context| context.0)
}

/// The struct representing Cantara's settings.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Settings {
    /// A vector with the repositories which Cantara uses
    /// This should at least contain one element.
    pub repositories: Vec<Repository>,

    /// A boolean variable which is set to true when the initial wizard has been completed once.
    /// It can't be changed from the user interface.
    pub wizard_completed: bool,

    /// The configured presentation designs in Cantara.
    /// There is a default added when none is found.
    #[serde(default = "default_presentation_design_vec")]
    pub presentation_designs: Vec<PresentationDesign>,

    /// The configured song slide settings in Cantara
    /// There is a default added when none is found.
    #[serde(default = "default_song_slide_vec")]
    pub song_slide_settings: Vec<SongSlideSettings>,

    /// Which of the [`presentation_designs`](Self::presentation_designs) an
    /// element is shown with when it does not name one of its own.
    ///
    /// Kept as a position in the list rather than as a copy of the design, so
    /// that editing that design reaches every presentation built from it.
    /// Zero — the first design — is what a settings file written before this
    /// existed reads as, which is the behaviour it had.
    #[serde(default)]
    pub default_design_index: usize,

    /// The kinds of element that are shown with a design other than the
    /// [general one](Self::default_design_index) unless they name one
    /// themselves: positions in the same list. A kind that is not in here
    /// follows the general choice.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub design_by_type: BTreeMap<SourceFileType, usize>,

    /// Which of the [`song_slide_settings`](Self::song_slide_settings) an
    /// element is divided into slides by when it does not name its own. See
    /// [`default_design_index`](Self::default_design_index).
    #[serde(default)]
    pub default_slide_settings_index: usize,

    /// Which repository an imported selection puts songs into that the
    /// library does not have yet.
    ///
    /// Only a local folder can be written to, so a position naming any other
    /// kind of repository is read as "the first local one" — see
    /// [`Self::import_repository_index`].
    #[serde(default)]
    pub import_repository_index: usize,

    /// A boolean variable which determines if presentations should start in fullscreen mode by default.
    #[serde(default = "default_always_start_fullscreen")]
    pub always_start_fullscreen: bool,

    /// What the projection's screen *was*, before views existed.
    ///
    /// Not a setting any more, however much it looks like one: the only thing
    /// that reads it is [`ensure_views`](Self::ensure_views), which runs once,
    /// on a settings file written before views arrived, and seeds the
    /// projection's view from it. Everything since then asks the view.
    ///
    /// Kept so that an old file still migrates. The screen settings write the
    /// reference view instead — see decision D1 of
    /// `docs/specs/0007-screen-map.md`, which is also where the story of this
    /// field being a control that did nothing is told.
    #[serde(default)]
    pub presentation_screen: Option<String>,

    /// The name of the monitor to use for the presenter console. None means automatic (prefer primary).
    #[serde(default)]
    pub presenter_screen: Option<String>,

    /// Whether to show the presenter console when starting a presentation.
    #[serde(default = "default_show_presenter_console")]
    pub show_presenter_console: bool,

    /// Whether to show the presenter console in the main window instead of a separate window.
    #[serde(default = "default_presenter_console_in_main_window")]
    pub presenter_console_in_main_window: bool,

    /// Which view mode to use for the presenter console left panel.
    #[serde(default)]
    pub presenter_console_view: PresenterConsoleView,

    /// The thumbnail column width (in pixels) for the presenter console grid view.
    #[serde(default = "default_presenter_console_grid_size")]
    pub presenter_console_grid_size: u32,

    /// Whether the text view of the presenter console shows the notes of a
    /// song that has some.
    #[serde(default)]
    pub presenter_console_notes: bool,

    /// Whether it shows the chords of a song over the words, whatever the
    /// slides show.
    #[serde(default)]
    pub presenter_console_chords: bool,

    /// How much of the text view the words take beside the preview, in
    /// percent. On a narrow screen, above it.
    #[serde(default = "default_presenter_console_text_percent")]
    pub presenter_console_text_percent: f64,

    /// The order of the source-type filter buttons in the selection sidebar.
    /// When `None` or empty, the default order (Songs → Pictures → PDFs) is used.
    #[serde(default)]
    pub sidebar_order: Vec<SelectionSidebarType>,

    /// Whether the live preview is docked into the presentation design editor
    /// on narrow screens. Wide screens always show it beside the settings, so
    /// this only records the choice made where space is tight.
    #[serde(default = "default_show_design_preview")]
    pub show_design_preview: bool,

    /// How much of the detail view the list of elements takes, in percent.
    /// The bar between the two columns sets it.
    #[serde(default = "default_detail_list_percent")]
    pub detail_list_percent: f64,

    /// How large notes are shown in the detail view, in percent.
    #[serde(default = "default_notation_size")]
    pub notation_size: u16,

    /// How large the words of a song are shown there, in percent.
    #[serde(default = "default_notation_size")]
    pub song_text_size: u16,

    /// How Bible passages are shown and read.
    #[serde(default)]
    pub bible: crate::logic::bible::BibleSettings,

    /// Whether notes are shown as digits (jianpu) rather than as a staff
    /// wherever they are not on a slide. What the slides show is decided by
    /// [`SlideSettings::jianpu`].
    #[serde(default)]
    pub jianpu: bool,

    /// Whether the title of a song stands above its notes in the detail view.
    #[serde(default)]
    pub notation_title: bool,

    /// Whether the notes in the detail view are compact or written out as they
    /// are sung.
    #[serde(default)]
    pub notation_layout: crate::logic::song_notation::NotesLayout,

    /// The paper of the last export, offered again for the next one.
    #[serde(default)]
    pub print: crate::logic::paper::PrintSettings,

    /// How a running presentation is offered to browsers on the network.
    ///
    /// Whether it *is* offered is not kept here: streaming is switched on for
    /// the presentation at hand, next to the rest of its options, and is not
    /// something the program should quietly start doing again next time it
    /// opens. These are the settings that describe *how*, and they are worth
    /// keeping.
    #[serde(default)]
    pub stream: StreamSettings,

    /// Tag names this installation reads as other tag names.
    ///
    /// A library grown from several collections calls the same thing by
    /// several names, and a meta line asking for `{{composer}}` stays empty
    /// for the files that say `author`. These rules close that gap at the
    /// moment the slides are built — no file is touched, and a rule removed
    /// here leaves everything exactly as it was. See
    /// [`crate::logic::tag_mapping`].
    #[serde(default)]
    pub tag_mappings: Vec<TagMapping>,

    /// The songs that are always shown in another key, and by how many
    /// semitones they are moved. See [`crate::logic::transposition`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub transpositions: BTreeMap<String, i8>,

    /// Every surface a running presentation is shown on.
    ///
    /// Empty in a settings file written before views existed, and filled in
    /// from the old fields when one is read — see [`Settings::ensure_views`].
    /// It is never left empty afterwards: a Cantara with no views has nowhere
    /// to put a presentation.
    #[serde(default)]
    pub views: Vec<View>,

    /// Which of [`views`](Self::views) is the reference.
    ///
    /// Slide numbers, the presenter console's counting and the whole-multiple
    /// rule on slide divisions all need one authoritative sequence of slides,
    /// and this names the view whose sequence that is. It is the projection,
    /// in every configuration that has one.
    ///
    /// A position rather than a flag on the view itself, because exactly one
    /// view has to be it: two views both claiming to be the reference, or none
    /// claiming it, are states a flag makes representable and this does not.
    /// Out of range is read as the first view — see
    /// [`Settings::reference_view`].
    #[serde(default)]
    pub reference_view_index: usize,

    /// The Cantara servers this program is logged in to. A library on one of
    /// them is a repository of the kind [`RepositoryType::Server`], naming the
    /// instance by its uuid. See [`crate::logic::server`].
    #[serde(default)]
    pub server_instances: Vec<crate::logic::server::ServerInstance>,

    /// The code of the language the user interface speaks, or `None` for that
    /// of the system. See [`crate::logic::translations`].
    #[serde(default)]
    pub language: Option<String>,

    /// The view the program opens with.
    #[serde(default)]
    pub start_view: StartView,

    /// What a later Cantara has to say here. See [`crate::logic::unknown`].
    #[serde(flatten)]
    pub unknown: crate::logic::unknown::Unknown,
}

/// The design preview starts docked: seeing the effect of a setting is the
/// point of the editor, and it can be folded away when space is tight.
fn default_show_design_preview() -> bool {
    true
}

/// Both columns of the detail view are equally wide to begin with.
fn default_detail_list_percent() -> f64 {
    50.0
}

fn default_presenter_console_text_percent() -> f64 {
    50.0
}

fn default_notation_size() -> u16 {
    crate::logic::paper::NORMAL
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            repositories: vec![],
            wizard_completed: false,
            presentation_designs: default_presentation_design_vec(),
            song_slide_settings: default_song_slide_vec(),
            default_design_index: 0,
            design_by_type: BTreeMap::new(),
            default_slide_settings_index: 0,
            import_repository_index: 0,
            always_start_fullscreen: default_always_start_fullscreen(),
            presentation_screen: None,
            presenter_screen: None,
            show_presenter_console: default_show_presenter_console(),
            presenter_console_in_main_window: default_presenter_console_in_main_window(),
            presenter_console_view: PresenterConsoleView::default(),
            stream: StreamSettings::default(),
            presenter_console_grid_size: default_presenter_console_grid_size(),
            presenter_console_notes: false,
            presenter_console_chords: false,
            presenter_console_text_percent: default_presenter_console_text_percent(),
            sidebar_order: default_sidebar_order(),
            show_design_preview: default_show_design_preview(),
            detail_list_percent: default_detail_list_percent(),
            notation_size: default_notation_size(),
            song_text_size: default_notation_size(),
            bible: Default::default(),
            jianpu: false,
            notation_title: false,
            notation_layout: Default::default(),
            print: Default::default(),
            tag_mappings: Vec::new(),
            transpositions: BTreeMap::new(),
            views: Vec::new(),
            reference_view_index: 0,
            server_instances: Vec::new(),
            language: None,
            start_view: StartView::default(),
            unknown: Default::default(),
        }
    }
}

fn default_presenter_console_grid_size() -> u32 {
    250
}

/// This creates the default presentation designs
fn default_presentation_design_vec() -> Vec<PresentationDesign> {
    vec![PresentationDesign::default()]
}

/// This creates the default slide settings
fn default_song_slide_vec() -> Vec<SongSlideSettings> {
    vec![SongSlideSettings::default()]
}

/// This returns the default value for always_start_fullscreen
fn default_always_start_fullscreen() -> bool {
    false
}

/// This returns the default value for show_presenter_console
fn default_show_presenter_console() -> bool {
    true
}

/// This returns the default value for presenter_console_in_main_window
fn default_presenter_console_in_main_window() -> bool {
    true
}

/// Bring a stored settings document up to the current shape.
///
/// Cantara 0.3 and earlier wrote `show_meta_information` as one of the strings
/// `"None"`, `"FirstSlide"`, `"LastSlide"` or `"FirstSlideAndLastSlide"`,
/// because the song library modelled it as an enum. Version 0.2 of the library
/// replaced that with a struct of three independent flags so that the title
/// slide became selectable on its own.
///
/// Without this step the settings file would fail to parse, and the user would
/// be told about damage where there is only age.
fn migrate_settings_json(json: &str) -> String {
    let Ok(mut document) = serde_json::from_str::<serde_json::Value>(json) else {
        // Not valid JSON at all; leave it to the caller's error handling.
        return json.to_string();
    };

    fn upgrade(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                // `SlideSettings::show_chords` came with a newer song library
                // and has no serde default there, so a file written before it
                // would not parse at all. Chords were shown before, so `true`.
                if map.contains_key("show_spoiler") && !map.contains_key("show_chords") {
                    map.insert("show_chords".to_string(), serde_json::Value::Bool(true));
                }
                if let Some(meta) = map.get("show_meta_information")
                    && let Some(name) = meta.as_str()
                {
                    let (title_slide, first_slide, last_slide) = match name {
                        "FirstSlide" => (false, true, false),
                        "LastSlide" => (false, false, true),
                        "FirstSlideAndLastSlide" => (false, true, true),
                        // "None" and anything unrecognised mean "nowhere".
                        _ => (false, false, false),
                    };
                    map.insert(
                        "show_meta_information".to_string(),
                        serde_json::json!({
                            "title_slide": title_slide,
                            "first_slide": first_slide,
                            "last_slide": last_slide,
                        }),
                    );
                }
                for nested in map.values_mut() {
                    upgrade(nested);
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(upgrade),
            _ => {}
        }
    }

    upgrade(&mut document);
    serde_json::to_string(&document).unwrap_or_else(|_| json.to_string())
}

/// Moves a chosen position along after the entry at `removed` has been deleted.
///
/// The chosen entry itself becoming "no choice" is deliberate: the thing that
/// was picked is gone, and the alternative — leaving the position and letting
/// it point past the end — comes back to life the moment the list grows again,
/// silently choosing something the user never picked.
fn forget_choice(chosen: &mut Option<usize>, removed: usize) {
    match *chosen {
        Some(index) if index == removed => *chosen = None,
        Some(index) if index > removed => *chosen = Some(index - 1),
        _ => {}
    }
}

/// The same, for a choice that has no "none" to fall back to and so falls back
/// to the first.
fn shift_default(chosen: &mut usize, removed: usize) {
    if *chosen == removed {
        *chosen = 0;
    } else if *chosen > removed {
        *chosen -= 1;
    }
}

/// Renumbers a stored choice after the entry at `from` was moved to `landed`.
/// A choice of nothing stays a choice of nothing.
fn follow_choice(chosen: &mut Option<usize>, from: usize, landed: usize) {
    if let Some(index) = *chosen {
        *chosen = Some(reorder::index_after_move(index, from, landed));
    }
}

/// Where the settings live in the browser's local storage. The desktop keeps
/// them in a file instead, whose location `get_settings_file` decides.
#[cfg(target_arch = "wasm32")]
const SETTINGS_KEY: &str = "cantara-settings";

impl Settings {
    /// Load settings from storage or creates a new default settings if
    /// the program is run for the first time.
    pub fn load() -> Self {
        shipped_designs::provide_pictures();

        #[cfg(target_arch = "wasm32")]
        {
            let mut settings = safety::load(SETTINGS_KEY);
            settings.ensure_bundled_repos();
            // The web build a server serves is set up by that server: its
            // libraries are the repositories, and there is nothing for the
            // first-start wizard to ask.
            #[cfg(feature = "server-client")]
            {
                settings.wizard_completed = true;
            }
            crate::logic::server::register(&settings.server_instances);
            settings
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let (mut settings, first_start) = safety::load(get_settings_file().as_deref());

            // Nobody starts with an empty program if they have been using
            // Cantara 2: their library, design and metadata line are on this
            // machine already. See [`crate::logic::legacy_import`].
            if first_start
                && let Some(report) =
                    crate::logic::legacy_import::import_from_cantara_2(&mut settings)
            {
                crate::logic::legacy_import::leave_notice(report);
            }

            // Where the libraries on servers are to be fetched from, and with
            // which token — the repositories only name the instance.
            crate::logic::server::register(&settings.server_instances);

            settings
        }
    }

    /// The settings a stored document describes, brought up to the current
    /// shape.
    ///
    /// The whole of reading a settings file that is not the reading: migrate
    /// the document, parse it, then run every fixup. Both places that load —
    /// the desktop from a file, the browser from local storage — did these
    /// three steps in a row with nothing shared but the habit, which is
    /// exactly the arrangement [`bring_up_to_date`](Self::bring_up_to_date)
    /// was written to end and only got half of.
    ///
    /// `None` when any of the document cannot be understood. What becomes of
    /// it then is the business of [`safety`]. That is separate from a file that
    /// is simply not there, which is a first start and means something else
    /// entirely.
    ///
    /// This is also the only way the migration can be tested as the one thing
    /// it is. Testing the steps separately says nothing about the order they
    /// run in, and the order is where a migration goes wrong.
    pub fn from_stored(json: &str) -> Option<Self> {
        let mut settings: Settings = serde_json::from_str(&migrate_settings_json(json)).ok()?;
        settings.bring_up_to_date();
        Some(settings)
    }

    /// The configuration somebody starting with no settings gets.
    ///
    /// The defaults *plus the fixups* — not the bare defaults. A default
    /// `Settings` has no views in it at all, so a first start that skipped
    /// this would come up with nothing to project onto.
    ///
    /// The designs Cantara ships with are added here and otherwise only when
    /// the user asks for them, so that a deleted one stays deleted.
    pub(crate) fn started_fresh() -> Self {
        let mut settings = Self::default();
        settings.add_missing_shipped_designs();
        settings.choose_shipped_design_for_presentations();
        settings.bring_up_to_date();
        settings
    }

    /// Save the current settings to storage.
    ///
    /// A failure is written to the log and otherwise passed over: most of the
    /// places that save do so as a side effect of an edit, and a dialog there
    /// would interrupt what the user is doing for something they can do
    /// nothing about. Where losing the settings is the point — leaving the
    /// settings page — [`Settings::try_save`] says what went wrong instead.
    pub fn save(&self) {
        if let Err(error) = self.try_save() {
            dioxus::logger::tracing::error!("the settings could not be saved: {error}");
        }
    }

    /// Save the current settings to storage, and say why if that did not work.
    ///
    /// The error is meant to be shown: it names the file or the storage that
    /// could not be written, so that a settings directory that is read-only or
    /// full is something the user can act on rather than guess at.
    pub fn try_save(&self) -> Result<(), SaveError> {
        let json = serde_json::to_string_pretty(self).map_err(SaveError::Encode)?;

        #[cfg(target_arch = "wasm32")]
        {
            let storage =
                crate::logic::web_storage::storage().ok_or(SaveError::NoBrowserStorage)?;
            storage
                .set_item(SETTINGS_KEY, &json)
                .map_err(|_| SaveError::BrowserRefused)?;
            Ok(())
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = get_settings_file().ok_or(SaveError::NoLocation)?;

            if let Some(folder) = get_settings_folder() {
                fs::create_dir_all(&folder).map_err(|source| SaveError::CreateFolder {
                    folder: folder.clone(),
                    source,
                })?;
            }

            safety::make_way(&file).map_err(|source| SaveError::Write {
                file: file.clone(),
                source,
            })?;

            // Not `std::fs::write`: that empties the file before it writes,
            // and a save cut short would lose every setting there is.
            crate::logic::atomic_file::write(&file, json)
                .map_err(|source| SaveError::Write { file, source })
        }
    }

    /// Add a new repository folder given as String to the settings if the repository is not already present (avoiding duplicates).
    pub fn add_repository_folder(&mut self, folder: String) {
        let name: &str = get_last_dir(&folder).unwrap_or(&folder);

        self.repositories
            .push(Repository::new_local_folder(name.into(), folder));
    }

    /// Add a new remote ZIP repository given as URL to the settings.
    /// The name will be derived from the URL if possible.
    ///
    /// **Platform-specific behaviour on WASM:** if `url` is a GitHub archive URL
    /// (e.g. `https://github.com/owner/repo/archive/refs/heads/main.zip` or a
    /// `codeload.github.com` download link), the repository is stored as
    /// [`RepositoryType::GitHub`] instead of [`RepositoryType::RemoteZip`]. This
    /// avoids CORS failures caused by GitHub's redirect chain to `codeload.github.com`,
    /// and always resolves to the default branch via the GitHub API.
    ///
    /// # Arguments
    /// * `url` - The URL to the ZIP file
    pub fn add_remote_zip_repository_url(&mut self, url: String) {
        // GitHub archive URLs should be stored as GitHub-type repositories:
        // - On WASM this avoids CORS issues caused by GitHub's redirect chain
        // - On mobile/desktop this ensures a consistent download path via the GitHub API
        if let Some((owner, repo)) = RepositoryType::parse_github_from_zip_url(&url) {
            self.add_github_repository(owner, repo, None);
            return;
        }

        // Extract a name from the URL (last part of the path before the extension)
        let name = url
            .split('/')
            .next_back()
            .unwrap_or(&url)
            .split('.')
            .next()
            .unwrap_or(&url)
            .to_string();

        self.repositories
            .push(Repository::new_remote_zip(name, url));
    }

    /// Add a new GitHub repository to the settings.
    ///
    /// # Arguments
    /// * `owner` - The GitHub repository owner (user or organization)
    /// * `repo` - The GitHub repository name
    /// * `token` - An optional personal access token for private repositories
    pub fn add_github_repository(&mut self, owner: String, repo: String, token: Option<String>) {
        self.repositories
            .push(Repository::new_github(owner, repo, token));
    }

    /// Whether this GitHub repository is one of the user's. GitHub does not
    /// tell capitals from small letters.
    pub fn has_github_repository(&self, owner: &str, repo: &str) -> bool {
        self.repositories.iter().any(|repository| {
            matches!(&repository.repository_type, RepositoryType::GitHub { owner: o, repo: r, .. }
                if o.eq_ignore_ascii_case(owner) && r.eq_ignore_ascii_case(repo))
        })
    }

    /// Adds public song repositories, under the names they go by. One that is
    /// there already is not added again.
    pub fn add_public_repositories(
        &mut self,
        chosen: &[crate::logic::song_directory::PublicRepository],
    ) {
        for public in chosen {
            if let Some((owner, repo)) = public.github()
                && !self.has_github_repository(&owner, &repo)
            {
                let mut repository = Repository::new_github(owner, repo, None);
                repository.name = public.name.clone();
                self.repositories.push(repository);
            }
        }
    }

    /// The files of the given repositories, each with where it is from. What
    /// is the same element in several of them is put together by
    /// [`crate::logic::library::group`].
    ///
    /// Taking the repositories rather than the whole settings lets a caller
    /// depend on just those: the scan reads every file to fingerprint it and
    /// parses every PDF for the search cache, so it must not be triggered by an
    /// unrelated setting.
    ///
    /// The reading itself happens on other threads: this is awaited by the
    /// window, which has to go on answering. `progress` is told how far it is.
    pub async fn library_of_async(
        repositories: &[Repository],
        progress: &Progress,
    ) -> Vec<LibraryCopy> {
        let mut found: Vec<(Origin, Vec<SourceFile>)> = vec![];
        for repository in repositories {
            let files = repository.repository_type.get_files_async(progress).await;
            found.push((Origin::of(repository), files));
        }
        // The translations of the Bible that belong to no repository.
        let own_bibles = crate::logic::bible::own::copies().await;

        let progress = progress.clone();
        let copies = in_background(move || {
            let mut copies: Vec<LibraryCopy> = vec![];
            for (origin, mut files) in found {
                // In a fixed order: the web build keeps its files in a hash map.
                files.sort();
                copies.extend(files.into_iter().map(|mut file| {
                    // The index of a server says what the server has. A change
                    // that has not arrived there yet makes the file here differ
                    // from that.
                    let path = file.path.to_string_lossy();
                    if crate::logic::server::pending::state_of(&path).is_some()
                        && let Ok(content) = read_source_file(&file)
                    {
                        file.md5_hash = Some(format!("{:x}", md5::compute(content.as_bytes())));
                    }
                    LibraryCopy::new(file, origin.clone())
                }));
            }
            copies.extend(own_bibles);
            crate::logic::library::identify_counted(&mut copies, &progress);
            copies
        })
        .await;

        copies.unwrap_or_else(|| {
            log::error!("the files of the library could not be compared");
            vec![]
        })
    }

    /// Ensures that at least one presentation design exists.
    /// If there are no presentation designs, a default one is created.
    pub fn ensure_default_presentation_design(&mut self) {
        if self.presentation_designs.is_empty() {
            self.presentation_designs
                .push(PresentationDesign::default());
        }
    }

    /// The designs Cantara ships with that are not in the list.
    ///
    /// One the user has changed is recognised by its name and one they have
    /// renamed by its look, so neither is offered a second time.
    pub fn missing_shipped_designs(&self) -> Vec<PresentationDesign> {
        let mut missing = shipped_designs::shipped_designs();
        missing.retain(|shipped| {
            !self.presentation_designs.iter().any(|design| {
                design.name == shipped.name
                    || design.presentation_design_settings == shipped.presentation_design_settings
            })
        });
        missing
    }

    /// Adds the [missing](Self::missing_shipped_designs) designs at the end of
    /// the list, where they change neither the order nor the chosen design.
    pub fn add_missing_shipped_designs(&mut self) {
        let missing = self.missing_shipped_designs();
        self.presentation_designs.extend(missing);
    }

    /// The design an element is shown with when it does not name one itself.
    ///
    /// A position that no longer has a design behind it — the chosen one was
    /// deleted since — falls back to the first rather than leaving the
    /// presentation without a design in the middle of a service.
    pub fn default_presentation_design(&self) -> PresentationDesign {
        self.presentation_designs
            .get(self.default_design_index)
            .or_else(|| self.presentation_designs.first())
            .cloned()
            .unwrap_or_default()
    }

    /// The design elements of this kind are shown with when they do not name
    /// one themselves, where that is not the general one.
    pub fn design_of_type(&self, kind: SourceFileType) -> Option<PresentationDesign> {
        let index = *self.design_by_type.get(&kind)?;
        self.presentation_designs.get(index).cloned()
    }

    /// Chooses the design for elements of this kind. `None` follows the
    /// general choice.
    pub fn set_design_of_type(&mut self, kind: SourceFileType, index: Option<usize>) {
        match index {
            Some(index) => self.design_by_type.insert(kind, index),
            None => self.design_by_type.remove(&kind),
        };
    }

    /// What the settings show as the design of a list of the library. The
    /// types of file in it can have been given different ones, before they
    /// were in one list.
    pub fn design_choice(&self, list: SelectionSidebarType) -> DesignChoice {
        let mut chosen = list
            .file_types()
            .iter()
            .map(|kind| self.design_by_type.get(kind).copied());
        let first = chosen.next().flatten();
        if chosen.all(|other| other == first) {
            DesignChoice::Same(first)
        } else {
            DesignChoice::Mixed
        }
    }

    /// Chooses the design for everything in a list of the library.
    pub fn set_design_of_list(&mut self, list: SelectionSidebarType, index: Option<usize>) {
        for kind in list.file_types() {
            self.set_design_of_type(*kind, index);
        }
    }

    /// A finished slide brings its own background and margins, so a frame of
    /// the song design around it is only in the way. That is true of a page of
    /// a PDF as well.
    fn choose_shipped_design_for_presentations(&mut self) {
        let design = shipped_designs::for_presentations();
        let index = self
            .presentation_designs
            .iter()
            .position(|known| *known == design);
        self.set_design_of_list(SelectionSidebarType::Presentations, index);
    }

    /// Puts a design at the front of the list. Every stored choice stays with
    /// the design it was made for.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn insert_first_presentation_design(&mut self, design: PresentationDesign) {
        self.presentation_designs.push(design);
        self.move_presentation_design(self.presentation_designs.len() - 1, 0);
    }

    /// The slide division an element is given when it does not name one
    /// itself. Falls back like [`Self::default_presentation_design`].
    pub fn default_song_slide_settings(&self) -> SlideSettings {
        self.song_slide_settings
            .get(self.default_slide_settings_index)
            .or_else(|| self.song_slide_settings.first())
            .map(|named| named.settings.clone())
            .unwrap_or_default()
    }

    /// Which repositories an import could be written into.
    ///
    /// A downloaded one is a copy of somebody else's library that every update
    /// replaces, so writing a song into it would lose the song.
    /// Only a folder on this computer is offered.
    pub fn writable_repositories(&self) -> Vec<(usize, &Repository)> {
        self.repositories
            .iter()
            .enumerate()
            .filter(|(_, repository)| {
                matches!(
                    repository.repository_type,
                    RepositoryType::LocaleFilePath(_)
                ) && repository.writing_permissions
            })
            .collect()
    }

    /// The folder a repository is, where it is one on this computer.
    ///
    /// `None` for a downloaded repository, which every update replaces — a song
    /// written into one would be gone after the next.
    pub fn repository_folder(&self, index: usize) -> Option<PathBuf> {
        match self
            .repositories
            .get(index)
            .map(|repository| &repository.repository_type)
        {
            Some(RepositoryType::LocaleFilePath(path)) => Some(PathBuf::from(path)),
            _ => None,
        }
    }

    /// Deletes the design at `index`, and moves every stored choice along with
    /// it.
    ///
    /// The choices — the general default, what the streamed view is set to,
    /// what each view is set to — are kept as positions in this list, and
    /// `Vec::remove` shifts everything after the hole down by one. Deleting a
    /// design therefore silently re-pointed every choice that sat after it at
    /// its neighbour: a service set up to project design 3 would quietly start
    /// projecting what used to be design 4. Nothing catches this later,
    /// because the position is perfectly valid — it simply means something
    /// else now.
    ///
    /// Doing the deletion here rather than at the button is the point. The
    /// bookkeeping belongs with the list it is about, where it cannot be left
    /// out of a second caller.
    ///
    /// The last design is never deleted: a presentation cannot be shown
    /// without one. And the slide divisions are left alone — the two lists
    /// used to be deleted in step, position for position, which stopped
    /// meaning anything once either could be put in order on its own. See
    /// `docs/specs/0006-reorder-designs-and-slide-settings.md`, question 2.
    pub fn delete_presentation_design(&mut self, index: usize) {
        if index >= self.presentation_designs.len() || self.presentation_designs.len() <= 1 {
            return;
        }

        self.presentation_designs.remove(index);
        forget_choice(&mut self.stream.design_index, index);
        shift_default(&mut self.default_design_index, index);
        // A kind whose design is gone follows the general choice again.
        self.design_by_type.retain(|_, chosen| *chosen != index);
        for chosen in self.design_by_type.values_mut() {
            shift_default(chosen, index);
        }
        // Every view holds the same kind of position into the same list, so
        // every view moves by the same rule. A view whose design was the one
        // deleted falls back to the reference view's, which is what `None`
        // has always meant.
        for view in &mut self.views {
            forget_choice(&mut view.design_index, index);
        }
    }

    /// Deletes the slide division at `index`, by the same rules as
    /// [`Self::delete_presentation_design`]: every stored choice moves with
    /// the list, and the last division is never deleted.
    ///
    /// The settings page used to do this itself, with a plain `Vec::remove`
    /// on a copy of the list — which re-pointed the default and every view at
    /// the neighbour of the division that was deleted.
    pub fn delete_song_slide_settings(&mut self, index: usize) {
        if index >= self.song_slide_settings.len() || self.song_slide_settings.len() <= 1 {
            return;
        }

        self.song_slide_settings.remove(index);
        forget_choice(&mut self.stream.slide_settings_index, index);
        shift_default(&mut self.default_slide_settings_index, index);
        for view in &mut self.views {
            forget_choice(&mut view.slide_settings_index, index);
        }
    }

    /// Moves the design at `from` into the gap `to` — see
    /// [`crate::logic::reorder`] for how gaps are counted — and says where it
    /// landed. `None`, and nothing changed, when that is no move.
    ///
    /// Every stored choice is a position in this list, so every one is
    /// renumbered with the move. Without that, dragging the default design to
    /// the end of the list would make whatever slid into its place the
    /// default: the same defect deleting used to have, and harder to notice,
    /// because the list is exactly as long as before.
    pub fn move_presentation_design(&mut self, from: usize, to: usize) -> Option<usize> {
        let landed = reorder::move_into_gap(&mut self.presentation_designs, from, to)?;

        follow_choice(&mut self.stream.design_index, from, landed);
        self.default_design_index =
            reorder::index_after_move(self.default_design_index, from, landed);
        for chosen in self.design_by_type.values_mut() {
            *chosen = reorder::index_after_move(*chosen, from, landed);
        }
        for view in &mut self.views {
            follow_choice(&mut view.design_index, from, landed);
        }
        Some(landed)
    }

    /// The same, for the slide divisions.
    ///
    /// An unnamed division is called by its position, and keeps being called
    /// by its position after the move — so its name changes with it. That is
    /// what was decided in `0006`, question 3.
    pub fn move_song_slide_settings(&mut self, from: usize, to: usize) -> Option<usize> {
        let landed = reorder::move_into_gap(&mut self.song_slide_settings, from, to)?;

        follow_choice(&mut self.stream.slide_settings_index, from, landed);
        self.default_slide_settings_index =
            reorder::index_after_move(self.default_slide_settings_index, from, landed);
        for view in &mut self.views {
            follow_choice(&mut view.slide_settings_index, from, landed);
        }
        Some(landed)
    }

    /// Ensures that at least one slide division exists, as
    /// [`Self::ensure_default_presentation_design`] does for designs.
    ///
    /// This used to keep at least as many divisions as designs, a leftover
    /// from when the two lists were treated as pairs. They are not: each is
    /// its own list, put in order on its own, and all either needs is not to
    /// be empty.
    pub fn ensure_default_song_slide_settings(&mut self) {
        if self.song_slide_settings.is_empty() {
            self.song_slide_settings.push(SongSlideSettings::default());
        }
    }

    /// Puts any sidebar entry the saved order does not mention at the end of
    /// it.
    ///
    /// The order is the user's arrangement and is kept as they left it. But it
    /// was written out when Cantara had fewer kinds of source than it has now,
    /// and an entry that is in no saved order is an icon that never appears —
    /// which is how adding videos would have hidden them from everybody who had
    /// ever touched the sidebar.
    ///
    /// Appended rather than inserted in the default position: the point of a
    /// saved order is that things stay where they were put, and the new one has
    /// nowhere it has to be.
    pub fn ensure_sidebar_order(&mut self) {
        if self.sidebar_order.is_empty() {
            self.sidebar_order = default_sidebar_order();
            return;
        }

        // Two entries that have become one leave it in the order twice, and it
        // stays where the first of them was.
        let mut seen = HashSet::new();
        self.sidebar_order.retain(|entry| seen.insert(*entry));

        for entry in default_sidebar_order() {
            if !self.sidebar_order.contains(&entry) {
                self.sidebar_order.push(entry);
            }
        }
    }

    /// Everything a freshly read configuration needs before it is used.
    ///
    /// The desktop and the web build read their settings from different
    /// places, and both then had the same list of fixups written out after it.
    /// The two lists drifted the moment one of them gained a step — so there
    /// is one list, here, and the two callers differ only in where the JSON
    /// came from.
    ///
    /// Every step is safe to run on settings that need none of it: that is
    /// what makes it callable on the default configuration and on one read
    /// from a file of any age.
    fn bring_up_to_date(&mut self) {
        self.ensure_default_presentation_design();
        self.ensure_default_song_slide_settings();
        self.ensure_sidebar_order();
        self.ensure_views();
        self.migrate_github_zip_repos();
    }

    /// Builds the view list from the two outputs Cantara used to have, for a
    /// settings file written before views existed.
    ///
    /// Both are always created, and the result behaves exactly as the old
    /// fields did:
    ///
    /// * The projection, enabled, with no design of its own — which is what
    ///   "the design this service uses" has always meant for the wall, and
    ///   which keeps following [`Self::default_design_index`] when the user
    ///   changes it. It is the reference view.
    /// * The stream, *disabled*, carrying whatever design and division the
    ///   user had chosen for it. Disabled because whether streaming is on has
    ///   deliberately never been remembered between sessions — see
    ///   [`Self::stream`] — so an enabled stream view would start putting the
    ///   service on the network for people who had never asked it to.
    ///
    /// The stream view is created even for somebody who has never streamed,
    /// because the alternative is guessing from settings that look untouched,
    /// and a disabled view costs nothing but the line it takes up.
    ///
    /// Does nothing once there are views: this is a migration, not a repair,
    /// and a user who has deleted a view is not to have it put back on the
    /// next start.
    pub fn ensure_views(&mut self) {
        if !self.views.is_empty() {
            return;
        }

        self.views = vec![
            View {
                id: Uuid::new_v4(),
                name: t!("settings.view_projection").to_string(),
                design_index: None,
                slide_settings_index: None,
                output: ViewOutput::Screen {
                    monitor_name: self.presentation_screen.clone(),
                },
                enabled: true,
                focus: ViewFocus::Follow,
                unknown: Default::default(),
            },
            View {
                id: Uuid::new_v4(),
                name: t!("settings.view_stream").to_string(),
                design_index: self.stream.design_index,
                slide_settings_index: self.stream.slide_settings_index,
                output: ViewOutput::Network {
                    path: "/".to_string(),
                },
                enabled: false,
                focus: ViewFocus::Follow,
                unknown: Default::default(),
            },
        ];
        self.reference_view_index = 0;
    }

    /// The addresses the helper should serve, and which view is at each.
    ///
    /// One list, built here, because it was built in two places: once when the
    /// stream switch is thrown and once on every change to the presentation.
    /// The two had drifted into filtering differently — harmlessly, as it
    /// happened, but the next difference would not have been — and neither of
    /// them checked the path at all.
    ///
    /// # Why the path is checked again here
    ///
    /// The editor already refuses an address that
    /// [`check_network_path`] does not like, and that is the right place for
    /// it: the person typing gets told why. But **a field is not the only way
    /// a value gets in.** The settings are a file. It can be edited by hand,
    /// written by a version of Cantara that allowed something this one does
    /// not, or copied from another installation.
    ///
    /// A bad address that reaches the helper does not fail loudly. A path with
    /// characters the router cannot match simply never answers; a *reserved*
    /// one — `/console`, `/media`, `/state` — is quietly shadowed by the real
    /// route that owns it, so the view exists, the switch says the stream is
    /// on, and the address shows somebody else's page. Dropping it here means
    /// the view is unreachable, which is the same outcome, arrived at without
    /// the router being asked to arbitrate.
    #[cfg(feature = "network")]
    pub fn served_views(&self) -> Vec<crate::logic::network_server::ServedView> {
        self.network_views()
            .into_iter()
            .map(|(view, path)| crate::logic::network_server::ServedView {
                path: path.to_string(),
                id: view.id,
                name: view.name.clone(),
            })
            .collect()
    }

    /// The views other devices are shown, each with its address.
    ///
    /// The same ones in the local network and through a Cantara server.
    pub fn network_views(&self) -> Vec<(&View, &str)> {
        // Addresses already given out, so that a second view claiming one is
        // caught here rather than downstream.
        //
        // The helper keeps a map from path to view. Two views at `/stage`
        // means one entry, so the second view simply *is not served* — the
        // list in the settings shows it, the switch says the stream is on, and
        // whoever opens that address is shown the other view's design. Nothing
        // anywhere reports it. That is the same shape as the reserved-path
        // problem below and needs the same treatment.
        //
        // Compared without regard to case, because a browser will not
        // distinguish `/Stage` from `/stage` either — see `check_network_path`,
        // which reserves its own paths the same way.
        let mut taken: Vec<String> = Vec::new();

        self.views
            .iter()
            .filter_map(|view| match &view.output {
                ViewOutput::Network { path } => Some((view, path.as_str())),
                ViewOutput::Screen { .. } => None,
            })
            .filter(|(_, path)| match check_network_path(path) {
                Ok(()) => true,
                Err(problem) => {
                    log::error!("the view at {path} is not served: {problem:?}");
                    false
                }
            })
            .filter(|(_, path)| {
                // The first view to claim an address keeps it. Which of the two
                // that is hardly matters — both readings are arbitrary — but
                // *saying* one of them is not served does.
                if taken.iter().any(|other| other.eq_ignore_ascii_case(path)) {
                    log::error!("two views are set to {path}; only the first is served");
                    return false;
                }
                taken.push(path.to_string());
                true
            })
            .collect()
    }

    /// Makes sure there is something to show on other devices, and says
    /// whether a view had to be added for that.
    ///
    /// Sharing without a view for the network used to show nothing in the
    /// local network and the projection through a server. A view at the bare
    /// address that shows what the projection shows is what is meant by
    /// switching it on, so it is added without asking.
    pub fn ensure_network_view(&mut self) -> bool {
        if !self.network_views().is_empty() {
            return false;
        }
        self.views.push(View {
            id: Uuid::new_v4(),
            name: t!("settings.view_stream").to_string(),
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Network {
                path: "/".to_string(),
            },
            enabled: false,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        });
        true
    }

    /// Adds a view, and answers where it went.
    ///
    /// A new view starts as a screen view that names no screen, no design and
    /// no division: "another window, showing what the projection shows". That
    /// is the least surprising thing a freshly added entry can do, and every
    /// part of it is one choice away from what the user actually wants.
    ///
    /// It starts *enabled*, because somebody who has just pressed "add view"
    /// wants it. `place_screen_views` will give it a screen no other view has
    /// taken.
    pub fn add_view(&mut self, name: String) -> usize {
        self.views.push(View {
            id: Uuid::new_v4(),
            name,
            design_index: None,
            slide_settings_index: None,
            output: ViewOutput::Screen { monitor_name: None },
            enabled: true,
            focus: ViewFocus::Follow,
            unknown: Default::default(),
        });
        self.views.len() - 1
    }

    /// Removes the view at `index`, and moves the reference along with it.
    ///
    /// Refuses to remove the reference view: slide numbers, the console's
    /// counting and every other view's "same as the reference" are described
    /// against it, and a configuration without one is not a configuration.
    /// The editor does not offer the button; this is what makes it true rather
    /// than merely unoffered.
    ///
    /// Answers whether anything was removed, so a caller can say why not.
    pub fn delete_view(&mut self, index: usize) -> bool {
        if index >= self.views.len() || index == self.reference_view_index {
            return false;
        }

        self.views.remove(index);

        // `Vec::remove` shifts everything after the hole down by one, so a
        // reference sitting after it now names its neighbour. The same
        // bookkeeping as `delete_presentation_design`, and here for the same
        // reason: it belongs with the list it is about.
        if self.reference_view_index > index {
            self.reference_view_index -= 1;
        }

        true
    }

    /// The view everything else is described against.
    ///
    /// Falls back to the first view when the stored position names one that is
    /// no longer there, for the reason every other index in this file does: a
    /// service is not the place to discover that a number is out of date.
    /// `None` only when there are no views at all, which
    /// [`ensure_views`](Self::ensure_views) makes sure does not happen to a
    /// loaded configuration.
    #[cfg_attr(
        not(any(test, feature = "desktop")),
        allow(dead_code, reason = "only a desktop build opens a window per view")
    )]
    pub fn reference_view(&self) -> Option<&View> {
        self.views
            .get(self.reference_view_index)
            .or_else(|| self.views.first())
    }

    /// Where [`reference_view`](Self::reference_view) is in the list.
    ///
    /// The same answer, as a position rather than a borrow, for an editor that
    /// has to *write* to that view — the projection's screen is set that way,
    /// through the view rather than through a field of its own. Carries the
    /// same fallback, so the two cannot disagree about which view is meant.
    #[cfg_attr(
        not(any(test, feature = "desktop")),
        allow(dead_code, reason = "only a desktop build chooses a screen")
    )]
    pub fn reference_view_position(&self) -> Option<usize> {
        if self.views.get(self.reference_view_index).is_some() {
            return Some(self.reference_view_index);
        }
        (!self.views.is_empty()).then_some(0)
    }

    /// The design a view is shown in, or `None` for "the same as the
    /// reference view".
    ///
    /// The one place that reads a view's design choice, so that the rule for
    /// an index left pointing past the end of the list — read as no choice,
    /// rather than panicking or silently showing the wrong design — is stated
    /// once. Same rule as [`crate::logic::stream_view::ViewDefaults`],
    /// which this eventually replaces.
    pub fn design_of_view(&self, view: &View) -> Option<PresentationDesign> {
        view.design_index
            .and_then(|index| self.presentation_designs.get(index).cloned())
    }

    /// The monitor design the view at `index` is shown in, if it is shown in
    /// one.
    ///
    /// `None` for a view that does not exist, one that names no design of its
    /// own, and one whose design is an audience design — all three mean "draw
    /// this the way Cantara has always drawn a presentation", which is what a
    /// window with no answer here does.
    ///
    /// Looked up rather than carried into the window, so that editing a design
    /// during a service reaches the window showing it. That is the same reason
    /// views hold positions into the design list rather than copies of a
    /// design.
    pub fn monitor_design_of_view(&self, index: usize) -> Option<MonitorDesign> {
        let view = self.views.get(index)?;
        self.design_of_view(view)?
            .presentation_design_settings
            .monitor()
            .cloned()
    }

    /// The slide division a view uses, or `None` for the reference view's.
    /// See [`design_of_view`](Self::design_of_view).
    pub fn slide_settings_of_view(&self, view: &View) -> Option<SlideSettings> {
        view.slide_settings_index.and_then(|index| {
            self.song_slide_settings
                .get(index)
                .map(|named| named.settings.clone())
        })
    }

    /// Migrates any `RemoteZip` repositories whose URLs are GitHub archive URLs
    /// (github.com/.../archive/... or codeload.github.com/...) to `GitHub` type repositories.
    ///
    /// This avoids CORS issues on WASM caused by GitHub's redirect chain, and on mobile
    /// it ensures a consistent download path via the GitHub API which always fetches the
    /// default branch, avoiding failures from stale branch references.
    pub fn migrate_github_zip_repos(&mut self) {
        for repo in &mut self.repositories {
            if let RepositoryType::RemoteZip(url) = &repo.repository_type
                && let Some((owner, repo_name)) = RepositoryType::parse_github_from_zip_url(url)
            {
                repo.repository_type = RepositoryType::GitHub {
                    owner,
                    repo: repo_name,
                    token: None,
                };
            }
        }
    }

    /// On WASM, ensures that all build-time bundled repositories are present in the
    /// settings and their embedded file data is loaded into the in-memory VFS.
    ///
    /// Bundled repositories are configured via the `CANTARA_BUNDLED_REPOS` environment
    /// variable at build time (set in CI/CD). They are:
    /// - Added as `GitHub`-type repositories with `removable: false`
    /// - Not modifiable or deletable by the user in WebAssembly
    /// - Automatically skip the welcome wizard when present
    ///
    /// This method is a no-op when no repositories were bundled at build time.
    #[cfg(target_arch = "wasm32")]
    pub fn ensure_bundled_repos(&mut self) {
        use crate::logic::bundled_repos;

        let bundled = bundled_repos::get_bundled_repos();
        if bundled.is_empty() {
            return;
        }

        // Always populate WEB_FILES with embedded data (in-memory, lost on page reload)
        let files = bundled_repos::get_bundled_files();
        if !files.is_empty() {
            WEB_FILES.with(|web_files| {
                let mut web_files = web_files.borrow_mut();
                for (path, data) in files {
                    web_files
                        .entry(path.to_string())
                        .or_insert_with(|| data.to_vec());
                }
            });
        }

        let mut changed = false;

        // Add bundled repos to settings if not already present
        for &(owner, repo) in bundled {
            let already_exists = self.repositories.iter().any(|r| {
                matches!(
                    &r.repository_type,
                    RepositoryType::GitHub { owner: o, repo: r, .. }
                    if o == owner && r == repo
                )
            });
            if !already_exists {
                let mut new_repo =
                    Repository::new_github(owner.to_string(), repo.to_string(), None);
                new_repo.removable = false;
                self.repositories.push(new_repo);
                changed = true;
            }
        }

        // Ensure bundled repos are always non-removable (even if loaded from storage)
        for r in &mut self.repositories {
            if let RepositoryType::GitHub {
                owner, repo: rname, ..
            } = &r.repository_type
                && bundled
                    .iter()
                    .any(|&(o, n)| o == owner.as_str() && n == rname.as_str())
                && r.removable
            {
                r.removable = false;
                changed = true;
            }
        }

        // Skip the wizard when bundled repos are present
        if !self.wizard_completed {
            self.wizard_completed = true;
            changed = true;
        }

        if changed {
            self.save();
        }
    }
}

/// Gets the last dir from a given path as String
fn get_last_dir(path: &str) -> Option<&str> {
    path.trim_end_matches(['\\', '/']) // Remove trailing separators
        .rsplit(['\\', '/']) // Split by either separator
        .next() // Get the last segment
        .filter(|s| !s.is_empty()) // Ensure it's not empty
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod design_block_tests;
