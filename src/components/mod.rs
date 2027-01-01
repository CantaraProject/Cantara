//! # Components Module
//!
//! This module contains all the Dioxus UI components used in Cantara. The components are organized
//! into submodules based on their functionality and the part of the application they serve.
//!
//! ## Module Structure
//!
//! - [`selection_components`]: Components for selecting songs and other content for presentations
//!   - Internally split into domain-focused modules (search UI, source lists, selected list,
//!     sidebar filtering, and presentation options)
//! - [`presentation_components`]: Components for rendering and displaying presentations
//! - [`presentation_design_settings_components`]: Components for customizing presentation appearance
//! - [`settings_components`]: Components for application settings
//! - [`shared_components`]: Reusable components shared across different parts of the application
//! - [`icons`]: The icons, and the component that draws them
//! - [`wizard_components`]: Components for the first-time setup wizard
//! - [`route_transitions`]: The animated layout that transitions between the routes
//! - [`font_settings`]: Components for font configuration (private module)
//!
//! ## Important Usage Notes
//!
//! ### State Management
//!
//! All Dioxus state management primitives (Signals, Memos, and effects) must be created within
//! these component modules. Creating them in the [`crate::logic`] module will likely cause runtime
//! exceptions due to how Dioxus manages component lifecycles.
//!
//! ### Example
//!
//! ```rust
//! // Correct: Creating signals within a component
//! #[component]
//! fn MyComponent() -> Element {
//!     let counter = use_signal(|| 0);
//!     // ...
//! }
//!
//! // Incorrect: Creating signals in a logic module function
//! // This may cause runtime exceptions
//! fn initialize_state() -> Signal<i32> {
//!     use_signal(|| 0) // Don't do this!
//! }
//! ```
//!
//! ## Component Design Principles
//!
//! Components in Cantara follow these design principles:
//!
//! 1. **Single Responsibility**: Each component should have a clear, focused purpose
//! 2. **Composability**: Complex UIs are built by composing smaller, simpler components
//! 3. **Reusability**: Common UI patterns are extracted into reusable components
//! 4. **Separation of Concerns**: UI components are separated from business logic

pub mod selection_components;

/// The menu a right-click opens.
pub mod context_menu;

/// Choosing from the public song repositories.
pub mod public_repositories;

/// The bar between two columns whose widths can be changed.
pub mod splitter;

/// Choosing the key a song is shown in.
pub mod transposition;

// Making notes larger and smaller.
mod chord_lines;
pub mod note_size;

// A field for files that works where Dioxus has no file dialog.
pub mod file_input;

// Starting the web build without a network.
#[cfg(target_arch = "wasm32")]
pub mod offline_app;

// Folders of this computer, which a browser lends to the page.
#[cfg(target_arch = "wasm32")]
pub mod web_folders;
// Two versions of an element side by side.
pub mod compare_dialog;
pub mod detail_components;
// Asking before what is typed in the editor is lost.
pub mod unsaved_text;

// A list of places to jump to, beside a long view.
pub mod jump_sidebar;

// Carrying something with a mouse, a pen or a finger: the pointer mechanics
// every drag in Cantara shares.
pub mod drag;

// Putting a list in order by dragging it, the same way everywhere.
pub mod reorder;

// The rows of such a list, with their arrows and buttons.
pub mod reorder_list;

// The screens drawn as they are arranged, with the windows that go on them.
// A desktop build has screens to draw; a browser build has them only when the
// browser tests fabricate a set — see [`crate::logic::screens`].
#[cfg(feature = "screens")]
pub mod screen_map;

// Creating an element, and moving one between repositories.
pub mod element_creation;

pub mod presentation_components;
pub mod presentation_start;

// The screen the people making the service happen look at, as opposed to the
// one the congregation does.
pub mod monitor_view;

// Rendering a presentation to HTML for the network, out of the very same
// components the window draws.
//
// Gated with the thing it renders *for*: only a build with a network side
// serves a stream — [`crate::logic::network_host`] is what asks for this — so
// in a browser it would be a renderer with nothing to render for. It also
// reaches for [`crate::logic::video::path_of_video_url`], which is gated the
// same way.
#[cfg(feature = "network")]
pub mod stream_render;

// What every kind of slide, in every kind of design, comes out as.
//
// Tests only — see `docs/specs/0004-testing-playwright.md`. Gated with
// [`stream_render`], which is the renderer they go through.
#[cfg(all(test, feature = "desktop"))]
mod slide_markup;

pub mod presentation_design_settings_components;

pub mod settings_components;

/// Choosing a passage of the Bible, reading in it, and the translations.
pub mod bible_components;
// The servers this program is logged in to, as a section of the settings.
pub mod server_components;
// Presentations of other computers: offered everywhere, drawn in a window of
// this one on the desktop.
pub mod remote_offers;
#[cfg(feature = "desktop")]
pub mod remote_window;

// Sharing the presentation, in the local network and through a server.
pub mod sharing_components;
// Administering an organisation on a server.
pub mod admin_components;
pub mod session_permissions;

// What the program says about itself. Reached from the bottom of the settings.
pub mod about_components;

pub mod shared_components;

// Turning a page by swiping.
pub mod swipe;

pub mod icons;

pub mod wizard_components;

pub mod song_slide_settings_components;

pub mod presenter_console_components;
// The presentation for those who play and sing from it.
pub mod team_view;
// The presenter console as a browser on the network sees it. There is no
// server inside a browser, so the web build has no remote console.
#[cfg(not(target_arch = "wasm32"))]
pub mod remote_console;

pub mod directory_browser;

// Asking Android for access to the songs in shared storage.
pub mod storage_access;

// Asking the user something, in Cantara's own window rather than the web
// view's.
pub mod dialogs;

// Saying, once, that a Cantara 2 installation was taken over.
pub mod legacy_import_notice;

// Saying, once, that the settings could not be read as they were.
pub mod settings_notice;

// Serving video files to the window that plays them.
pub mod video_host;

// The windows of a running service, drawn from the main window's tree.
#[cfg(feature = "desktop")]
pub mod window_host;

pub mod route_transitions;

mod font_settings;
