//! Folders of this computer as repositories of the browser build.
//!
//! A page is given no path to a folder. The user picks one, and the browser
//! hands the page an object that stands for it (the File System Access API).
//! That handle is kept in the browser's database under `folder/{folder}`, so
//! that the folder is there on the next visit as well. Whether it may be read
//! then is asked anew: the browser may want a click first, see [`waiting`] and
//! [`request_access`]. Chrome, Edge and their relatives have all this;
//! Firefox and Safari do not, see [`is_supported`].
//!
//! The files go where those of every other repository of this build go: into
//! the in-memory VFS, under `web-folder://{folder}/{relative path}`. Each look
//! at the library lists the folder again and reads only what has changed.
//!
//! A video is never read. It plays from an address that leads to the file. Of
//! a folder with more in it than [`READ_AT_ONCE`], pictures and documents are
//! only listed, and read when they are first used: see
//! [`crate::logic::server::ensure_local`], which does the same for a large
//! library on a server.
//!
//! Nothing here writes to a folder, and only reading is asked for.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use futures_util::StreamExt;
use uuid::Uuid;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use super::library_progress::Progress;
use super::settings::RepositoryType;
use super::sourcefiles::{MAX_DEPTH, SourceFile, SourceFileType};
use super::web_database;

/// How much of a folder is read into memory with the library.
const READ_AT_ONCE: f64 = 300.0 * 1024.0 * 1024.0;

/// How many files are asked about at the same time.
const SIDE_BY_SIDE: usize = 16;

// Written out here, because web-sys offers the way to ask for a folder and for
// access to it only to builds with `--cfg web_sys_unstable_apis`.
#[wasm_bindgen]
extern "C" {
    /// A `FileSystemDirectoryHandle` or a `FileSystemFileHandle`.
    #[derive(Clone)]
    type Handle;

    #[wasm_bindgen(method, getter)]
    fn kind(this: &Handle) -> String;
    #[wasm_bindgen(method, getter)]
    fn name(this: &Handle) -> String;
    #[wasm_bindgen(method)]
    fn values(this: &Handle) -> Entries;
    #[wasm_bindgen(method, js_name = getFile)]
    fn get_file(this: &Handle) -> js_sys::Promise;
    #[wasm_bindgen(method, catch, js_name = queryPermission)]
    fn query_permission(this: &Handle, what: &JsValue) -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = requestPermission)]
    fn request_permission(this: &Handle, what: &JsValue) -> Result<js_sys::Promise, JsValue>;

    /// What a folder is listed with.
    type Entries;
    #[wasm_bindgen(method)]
    fn next(this: &Entries) -> js_sys::Promise;
}

/// What is known of a file that has been listed.
struct Known {
    handle: Handle,
    /// When it was changed, and how long it is.
    stamp: (f64, f64),
    /// Of the content, once that was read.
    md5: Option<String>,
}

thread_local! {
    static KNOWN: RefCell<HashMap<String, Known>> = RefCell::new(HashMap::new());
}

fn property(of: &JsValue, name: &str) -> Option<JsValue> {
    js_sys::Reflect::get(of, &JsValue::from_str(name))
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

/// The function of the page that asks for a folder, where there is one.
fn picker() -> Option<js_sys::Function> {
    property(&js_sys::global(), "showDirectoryPicker")?
        .dyn_into()
        .ok()
}

/// Whether this browser lets a page read a folder at all. Over plain HTTP none
/// does.
pub fn is_supported() -> bool {
    picker().is_some()
}

fn key(folder: Uuid) -> String {
    format!("folder/{folder}")
}

fn prefix(folder: Uuid) -> String {
    format!("web-folder://{folder}")
}

/// Asks for a folder and remembers it. Gives back what it is kept under and
/// what it is called, or `None` if the user picked none.
///
/// Has to be called during a click; a browser opens the dialog for nothing
/// else.
pub async fn pick() -> Option<(Uuid, String)> {
    let picked = async {
        let options = js_sys::Object::new();
        js_sys::Reflect::set(&options, &"id".into(), &"cantara-library".into())?;
        js_sys::Reflect::set(&options, &"mode".into(), &"read".into())?;
        let asked = picker()
            .ok_or_else(|| JsValue::from_str("this browser offers no folders"))?
            .call1(&js_sys::global(), &options)?;
        JsFuture::from(asked.dyn_into::<js_sys::Promise>()?).await
    };
    let handle: Handle = match picked.await {
        Ok(handle) => handle.unchecked_into(),
        // Closing the dialog is an error as well.
        Err(error) => {
            log::info!("no folder was picked: {error:?}");
            return None;
        }
    };
    let folder = Uuid::new_v4();
    web_database::put_value(&key(folder), &handle)
        .await
        .then(|| (folder, handle.name()))
}

/// Forgets a folder that is no longer one of the user's repositories.
pub async fn forget(folder: Uuid) {
    web_database::forget(&key(folder)).await;
}

async fn handle_of(folder: Uuid) -> Option<Handle> {
    let handle = web_database::get_value(&key(folder)).await;
    if handle.is_none() {
        log::warn!("the browser no longer knows the folder {folder}");
    }
    handle.map(JsCast::unchecked_into)
}

/// What the browser answers to the question for access.
async fn is_granted(answer: Result<js_sys::Promise, JsValue>) -> bool {
    let answer = match answer {
        Ok(answer) => JsFuture::from(answer).await,
        Err(error) => Err(error),
    };
    match answer {
        Ok(answer) => answer.as_string().as_deref() == Some("granted"),
        Err(error) => {
            log::warn!("access to a folder: {error:?}");
            false
        }
    }
}

fn to_read() -> JsValue {
    let what = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&what, &"mode".into(), &"read".into());
    what.into()
}

/// Whichever of `folders` cannot be read before the user has allowed it.
pub async fn waiting(folders: &[Uuid]) -> Vec<Uuid> {
    let mut waiting = Vec::new();
    for folder in folders {
        if let Some(handle) = handle_of(*folder).await
            && !is_granted(handle.query_permission(&to_read())).await
        {
            waiting.push(*folder);
        }
    }
    waiting
}

/// Asks the user for access to `folders`. Has to be called during a click.
pub async fn request_access(folders: &[Uuid]) {
    for folder in folders {
        if let Some(handle) = handle_of(*folder).await {
            is_granted(handle.request_permission(&to_read())).await;
        }
    }
}

/// The folder, if it may be read.
async fn readable(folder: Uuid) -> Option<Handle> {
    let handle = handle_of(folder).await?;
    is_granted(handle.query_permission(&to_read()))
        .await
        .then_some(handle)
}

/// Adds every file in `folder` that Cantara reads to `found`, with its path.
fn list<'a>(
    folder: Handle,
    path: String,
    depth: usize,
    found: &'a mut Vec<(String, Handle)>,
) -> Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        let entries = folder.values();
        loop {
            let next = match JsFuture::from(entries.next()).await {
                Ok(next) => next,
                // One that cannot be read is skipped, like on the desktop.
                Err(error) => {
                    log::warn!("the folder {path} cannot be read: {error:?}");
                    return;
                }
            };
            // The end comes without a value.
            let Some(entry) = property(&next, "value") else {
                return;
            };
            let entry: Handle = entry.unchecked_into();
            let name = entry.name();
            let inside = format!("{path}/{name}");
            if entry.kind() == "directory" {
                if depth < MAX_DEPTH {
                    list(entry, inside, depth + 1, found).await;
                }
            } else if SourceFileType::of(&name).is_some() {
                found.push((inside, entry));
            }
        }
    })
}

/// The file behind a handle, as it is now.
async fn file_of(handle: &Handle) -> Result<web_sys::File, JsValue> {
    Ok(JsFuture::from(handle.get_file()).await?.unchecked_into())
}

async fn bytes_of(file: &web_sys::File) -> Result<Vec<u8>, JsValue> {
    let content = JsFuture::from(file.array_buffer()).await?;
    Ok(js_sys::Uint8Array::new(&content).to_vec())
}

fn is_read_at_once(path: &str) -> bool {
    matches!(
        SourceFileType::of(path),
        Some(SourceFileType::Song | SourceFileType::Markdown | SourceFileType::Bible)
    )
}

fn is_video(path: &str) -> bool {
    SourceFileType::of(path) == Some(SourceFileType::Video)
}

/// The files of a folder. None while it may not be read.
pub async fn files_of(folder: Uuid, progress: &Progress) -> Vec<SourceFile> {
    let Some(handle) = readable(folder).await else {
        return Vec::new();
    };
    let prefix = prefix(folder);
    let mut found = Vec::new();
    list(handle, prefix.clone(), 0, &mut found).await;
    progress.expect(found.len());

    let listed: Vec<(String, Handle, web_sys::File)> = futures_util::stream::iter(found)
        .map(|(path, handle)| async move {
            match file_of(&handle).await {
                Ok(file) => Some((path, handle, file)),
                Err(error) => {
                    log::warn!("{path} cannot be read: {error:?}");
                    None
                }
            }
        })
        .buffer_unordered(SIDE_BY_SIDE)
        .filter_map(std::future::ready)
        .collect()
        .await;
    let size: f64 = listed
        .iter()
        .filter(|(path, ..)| !is_video(path))
        .map(|(_, _, file)| file.size())
        .sum();
    let all_at_once = size <= READ_AT_ONCE;

    futures_util::stream::iter(listed)
        .map(|(path, handle, file)| {
            let prefix = &prefix;
            async move {
                let at_once = all_at_once || is_read_at_once(&path);
                let md5 = look_at(&path, handle, &file, at_once).await;
                progress.step();
                let mut source = SourceFile::from_web_path(&path, prefix)?;
                source.md5_hash = md5.ok()?;
                Some(source)
            }
        })
        .buffer_unordered(SIDE_BY_SIDE)
        .filter_map(std::future::ready)
        .collect()
        .await
}

/// Takes in a file as it is now, unless nothing has happened to it since the
/// last time. Gives back the fingerprint of its content, if that is known.
async fn look_at(
    path: &str,
    handle: Handle,
    file: &web_sys::File,
    at_once: bool,
) -> Result<Option<String>, ()> {
    let stamp = (file.last_modified(), file.size());
    let unchanged = KNOWN.with(|known| {
        known
            .borrow()
            .get(path)
            .filter(|known| known.stamp == stamp)
            .map(|known| known.md5.clone())
    });
    if let Some(md5) = unchanged
        && (md5.is_some() || !at_once || is_video(path))
    {
        return Ok(md5);
    }

    super::images::forget(path);
    let mut md5 = None;
    if is_video(path) {
        match web_sys::Url::create_object_url_with_blob(file) {
            Ok(url) => super::server::register_media_url(path, url),
            Err(error) => log::warn!("{path} cannot be played: {error:?}"),
        }
    } else if at_once {
        md5 = Some(hold(path, file).await?);
    } else {
        // What was read of it before is out of date.
        RepositoryType::forget_web_file(path);
    }
    KNOWN.with(|known| {
        let listed = Known {
            handle,
            stamp,
            md5: md5.clone(),
        };
        known.borrow_mut().insert(path.to_string(), listed);
    });
    Ok(md5)
}

/// Puts the content of a file into the VFS and gives back its fingerprint.
async fn hold(path: &str, file: &web_sys::File) -> Result<String, ()> {
    let bytes = bytes_of(file)
        .await
        .map_err(|error| log::warn!("{path} cannot be read: {error:?}"))?;
    let md5 = format!("{:x}", md5::compute(&bytes));
    RepositoryType::store_web_file(path, bytes);
    Ok(md5)
}

/// How many files a folder holds.
pub async fn count(folder: Uuid) -> usize {
    let Some(handle) = readable(folder).await else {
        return 0;
    };
    let mut found = Vec::new();
    list(handle, prefix(folder), 0, &mut found).await;
    found.len()
}

/// Whether the file at `path` has been listed but not read.
pub fn is_waiting(path: &str) -> bool {
    path.starts_with("web-folder://")
        && !is_video(path)
        && KNOWN.with(|known| known.borrow().contains_key(path))
        && RepositoryType::web_file_length(path).is_none()
}

/// Reads a file that [`is_waiting`]. Whether it is there now.
pub async fn read(path: &str) -> bool {
    let handle = KNOWN.with(|known| known.borrow().get(path).map(|known| known.handle.clone()));
    let Some(handle) = handle else {
        return false;
    };
    match file_of(&handle).await {
        Ok(file) => hold(path, &file).await.is_ok(),
        Err(error) => {
            log::warn!("{path} cannot be read: {error:?}");
            false
        }
    }
}
