//! # Logic Module
//!
//! This module implements the core business logic of the Cantara application, separating it from
//! the UI components. It handles all the non-UI functionality, including:
//!
//! - Managing application settings and configuration
//! - Handling source files (songs, images, etc.)
//! - Running presentations
//! - Managing application state
//! - Performing conversions and transformations
//! - Implementing search functionality
//!
//! ## Module Structure
//!
//! - [`settings`]: Manages persistent application settings, repositories, and configuration I/O
//! - [`states`]: Handles in-memory runtime state for selections and running presentations
//! - [`sourcefiles`]: Manages source files (songs, images, etc.) and repositories
//! - [`presentation`]: Controls presentation creation and management
//! - [`conversions`]: Provides utilities for data conversion and transformation
//! - [`css`]: Handles CSS generation and styling
//! - [`search`]: Implements search functionality for finding songs and other content
//! - [`images`]: Gets a picture from the file system into a web view
//! - [`pdf`]: Talks to the PDF viewer that lives in the page
//! - [`stream`]: Offers the running presentation to browsers on the network
//! - [`parallel`]: Spreads the per-file work of a library scan over the cores
//!
//! ## Separation of Concerns
//!
//! The logic module is deliberately separated from the UI components to:
//!
//! 1. **Improve Testability**: Logic can be tested independently of the UI
//! 2. **Enhance Maintainability**: Changes to the UI don't affect the core business logic
//! 3. **Enable Reusability**: The same logic can be used with different UI implementations
//! 4. **Simplify Reasoning**: Easier to understand and reason about the application's behavior
//!
//! ## Usage Guidelines
//!
//! When working with the logic module:
//!
//! - Do not create Dioxus state primitives (Signals, Memos, effects) in logic functions
//! - Use pure functions where possible, avoiding side effects
//! - Handle errors explicitly rather than using `unwrap()` or `expect()`
//! - Prefer returning `Result` or `Option` types over throwing exceptions
//! - Document public functions and types thoroughly
//!
//! ## Example
//!
//! ```rust
//! // Using the settings module to load application settings
//! use crate::logic::settings::Settings;
//!
//! // Load settings from storage or create default settings
//! let settings = Settings::load();
//!
//! // Read the library of every configured repository
//! let progress = library_progress::Progress::default();
//! let copies = Settings::library_of_async(&settings.repositories, &progress).await;
//! let (source_files, _) = library::group(copies);
//! ```

pub mod settings;
// Bible passages in the running order, and the translations they are from.
pub mod bible;
// Replacing a file in one step, so that an interrupted write cannot leave the
// settings half written. A browser keeps them in local storage instead.
#[cfg(not(target_arch = "wasm32"))]
pub mod atomic_file;
// Where the libraries that lie on the network are kept for the time without
// one. The browser has its database for that.
#[cfg(not(target_arch = "wasm32"))]
pub mod disk_cache;
// Cantara as a client of a Cantara server: logging in, libraries on a server
// as repositories, and sharing a presentation through one. See
// `docs/specs/0008-server-version.md`.
pub mod server;

// The public song repositories and the hymnals Cantara knows, and what a
// song says about the hymnals it is in.
pub mod hymnals;
pub mod song_directory;

// What wry leaves behind of a closed window.
#[cfg(all(feature = "desktop", target_os = "linux"))]
pub mod web_view_release;

// The copies of the running presentation, and what goes from one to another.
pub mod in_step;

pub mod states;
// The signals the whole program shares, each under a type of its own.
pub mod contexts;
// Two versions of a text side by side, and one made out of both.
pub mod compare;
// The notes of a song as digits, which is how they are read in China.
pub mod jianpu;
// Which language the text on a slide is in, and where its words divide.
pub mod language;
// The chords of a song over its words.
pub mod chord_text;
pub mod translations;
// What has been typed into the editor and not saved.
pub mod unsaved;

pub mod sourcefiles;

// Only the web build has a use for the repositories that were embedded at
// build time: it is the one without a file system to read them from.
#[cfg(target_arch = "wasm32")]
pub mod bundled_repos;

pub mod detail;
// Reading one source's tag names as another's, without changing a file.
pub mod tag_mapping;
// Showing a song in another key than the one it is written in.
pub mod transposition;
#[cfg(not(target_arch = "wasm32"))]
pub mod typst_pdf;
// Making a song out of text somebody pasted in.
pub mod song_notation;
// Which part of a song each of its slides shows.
pub mod song_text;

pub mod song_facts;
pub mod sung_parts;
// Several staves on a slide, each in a language of its own.
pub mod staves;
// What went wrong, in a file that can be sent to somebody.
#[cfg(not(target_arch = "wasm32"))]
pub mod logbook;
// Where a file can be put, on this computer and on a server.
pub mod library_target;
// Putting a file into a repository, and moving it between them. A browser has
// no folders to move anything between, and keeps only what a new file is.
pub mod repository_files;
// Where the translations live, and what keeps every one of them findable.
pub mod localisation;
// The second reading of the same service: what the network stream shows.
pub mod element_id;
// Writing and renaming the files behind the elements of the library.
pub mod element_files;
// Which files of the repositories are the same element, and where it lies.
pub mod images;
pub mod library;
pub mod library_progress;
pub mod pdf;

// The paper they are made for.
pub mod paper;
// Files that leave Cantara, and where each platform puts them.
pub mod outgoing_files;

// Asking for a file or a folder to open, where there is a dialog to ask with.
pub mod file_dialogs;
pub mod stream_view;
// Presentations made with PowerPoint or LibreOffice, and what happens on them.
pub mod office;
// Which pages of a PDF belong in the presentation.
pub mod pdf_pages;
// Which verses and languages of a song are shown, and whether as notes.
pub mod song_options;
// A PDF rearranged so that a page of it can be fetched without the rest.
pub mod pdf_repack;

// Offering the running presentation to browsers on the local network.
//
// Only a build with a network side — the desktop and the phone. There is no
// server in a browser; [`network_host`] and [`network_server`], which are the
// only things that put one up, are gated the same way.
pub mod export;
// One element as a PDF, as text or as the file it is.
pub mod fonts;
pub mod song_export;
#[cfg(feature = "network")]
pub mod stream;
// Writing the running order to a file and reading one back — Cantara 3's own
// archive and the two formats Cantara 2 wrote.
pub mod selection_io;
// Handing a single design or slide division to somebody else.
pub mod settings_io;
// Taking a Cantara 2 installation over, the first time Cantara 3 starts.
//
// A browser can reach neither the old configuration file nor the song folder
// it points at, so there is nothing there to take over.
#[cfg(not(target_arch = "wasm32"))]
pub mod legacy_import;
// Saying in words what a slide division does.
pub mod pptx;
pub mod presentation;
pub mod slide_summary;

pub mod conversions;
pub mod css;
pub mod search;

// What the program says about itself, on the about page.
pub mod about;

// Waiting a moment, on the platform's clock rather than the page's.
// What the view for the team shows, and where in the presentation it is.
pub mod team_view;
pub mod timer;
// What a later Cantara wrote and this one does not know: kept, not dropped.
pub mod unknown;

// Whether the files of a phone's shared storage may be read, and asking for
// it. Only Android says no; see the module. A browser has no files to ask
// about.
#[cfg(not(target_arch = "wasm32"))]
pub mod storage_access;

// Calling into Java on Android, and what is asked there: whether the system
// is in dark mode, which the web view does not reliably say.
#[cfg(target_os = "android")]
pub mod android_jni;
#[cfg(target_os = "android")]
pub mod system_theme;
// Handing an exported file to the share sheet, which is what a phone has
// instead of a file dialog.
#[cfg(target_os = "android")]
pub mod android_share;
#[cfg(target_os = "android")]
pub mod sharing_service;

// Where a dragged item lands, and what moving it does to a list.
pub mod reorder;

// A file dropped on the window must never take the page away.
pub mod file_drop;

// Unpacking a ZIP somebody else made, without letting it decide how much of
// this machine it gets.
pub mod archive;

// Services to test against, in one place rather than in every test module.
//
// Also in the `test-harness` build, which serves these same services to a
// browser — see [`harness`]. See `docs/specs/0004-testing-playwright.md`.
#[cfg(any(test, feature = "test-harness"))]
pub mod fixtures;

// Starting Cantara in a shape a browser test can drive.
//
// Behind a feature that a release build does not turn on: it opens a port and
// takes instructions on it, which is precisely what the rest of this program
// is careful not to do.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod harness;

// How a presentation window comes to fill a screen.
#[cfg(feature = "desktop")]
pub mod whole_screen;

// The port the tests talk to the program on.
#[cfg(all(feature = "network", feature = "test-harness"))]
pub mod control_port;

// Checking the projection window itself, which no browser can reach.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod measure;

// Checking, in a real window, that the page reads a PDF from its address.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod pdf_check;

// Checking, in a real window, that presentations are drawn and animated.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod office_check;

// Checking, in a real window, that the surfaces of a service keep in step.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod sync_check;

// Checking that a window nobody can see does not hold up the others.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod hidden_window_check;

// Checking, in the whole program, that a presentation starts.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod start_check;

// Checking, in the whole program, that it shows and controls the presentation
// of another one.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod remote_check;

// Checking, in the whole program, what the detail view does to the files.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod library_check;

// Checking, in the whole program, that the window answers while a large library
// is read and searched.
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub mod responsive_check;

// The whole program under the control of the long-running test in
// `tests/stress/`.
#[cfg(all(feature = "network", feature = "test-harness"))]
pub mod stress;

// Reading a settings file written by an older Cantara — the one thing this
// program does that cannot be undone.
#[cfg(test)]
mod settings_migration;
// The files and messages 3.0 promised, and that they stay readable.
#[cfg(test)]
mod compatibility;

// Getting a video file into the page that plays it.
pub mod video;

// Handing a video to a web view that will not take one any other way.
//
// Only the WebKitGTK platforms need it — Windows and macOS play a video
// straight off the asset handler — and only a desktop build has a web view
// of its own to feed. See the module's own documentation for what WebKitGTK
// refuses and why the answer is a socket.
#[cfg(all(
    feature = "desktop",
    not(any(target_os = "windows", target_os = "macos"))
))]
pub mod video_server;

// Reading a library is thousands of independent file reads, and only the
// native builds have threads to spread them over. In the browser the same
// calls do the work one after the other.
pub mod parallel;

// Only the web build has tabs to keep in step; the tests run everywhere.
#[cfg(any(target_arch = "wasm32", test))]
pub mod sync;

// What the address the web build is opened with asks of it.
#[cfg(any(target_arch = "wasm32", test))]
pub mod web_address;

// Where a presenter console is being shown, which a handful of its
// behaviours depend on.
pub mod console_host;

// Putting an address on the clipboard of whoever is looking at the page.
pub mod clipboard;

// The bridge to a presenter console running in a browser on the network.
// There is no server inside a browser, so the web build has no bridge.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    not(feature = "desktop"),
    allow(
        dead_code,
        reason = "a phone has no helper process to wait for commands in"
    )
)]
pub mod remote_console;

// Lets the shared console and the app's window live in one process, which on a
// phone they have to.
#[cfg(all(feature = "network", not(feature = "desktop")))]
pub mod console_events;

// Cantara's network side: a helper that serves the presenter console *and*
// the stream to viewers from one socket, and the half of Cantara that starts
// it, tells it what to offer, and feeds it. A process of its own on the
// desktop, a thread on a phone — see `network_host`.
#[cfg(feature = "network")]
pub mod network_host;
#[cfg(feature = "network")]
pub mod network_server;
// The same for another Cantara, which draws the presentation itself.
#[cfg(feature = "network")]
mod network_session;

// Presentations that run on another computer or on a server, found by their
// address and shown here.
pub mod remote;

// The browser's local storage. Only the web build has one.
#[cfg(target_arch = "wasm32")]
pub mod web_storage;
// The browser's database, which keeps the library between two visits.
#[cfg(target_arch = "wasm32")]
pub mod web_database;
// Folders of this computer, where the browser lets a page read them.
#[cfg(target_arch = "wasm32")]
pub mod web_folder;

#[cfg(feature = "screens")]
pub mod screens;

// Where each screen is drawn on the map of them, and what the pointer is over.
// Gated with [`screens`], whose `MonitorInfo` it lays out.
#[cfg(feature = "screens")]
pub mod screen_map;

// The windows a running service has open, and moving them to another screen.
#[cfg(feature = "screens")]
pub mod live_windows;

// What has to be true of the environment before a window is opened.
#[cfg(feature = "desktop")]
pub mod window_platform;

// Keeping a window that cannot be seen from holding up the others.
#[cfg(feature = "desktop")]
pub mod window_edits;

// Remembering the main window's size between sessions. Only the desktop has
// a window whose size is the user's to choose.
#[cfg(feature = "desktop")]
pub mod window_state;
