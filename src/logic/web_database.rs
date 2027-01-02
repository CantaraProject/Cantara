//! What the browser build keeps of its libraries between two visits.
//!
//! The files of a repository lie in memory while the page is open, and were
//! fetched again every time it was. Local storage is no place for them: it
//! holds a few megabytes of text. So they are kept in the browser's database
//! (IndexedDB), as bytes under a key.
//!
//! Everything here may fail — a private window has no database, a full disk
//! takes nothing more — and failing means only that the network is asked
//! instead. So nothing returns an error; what goes wrong is logged.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use futures_channel::oneshot;
use wasm_bindgen::prelude::*;
use web_sys::{IdbDatabase, IdbKeyRange, IdbObjectStore, IdbRequest, IdbTransactionMode};

const DATABASE: &str = "cantara";
const STORE: &str = "files";

thread_local! {
    static OPENED: RefCell<Option<IdbDatabase>> = const { RefCell::new(None) };
}

/// Waits for a request and returns what it came back with.
async fn answer(request: &IdbRequest) -> Result<JsValue, JsValue> {
    let (sender, receiver) = oneshot::channel::<bool>();
    let sender = std::rc::Rc::new(RefCell::new(Some(sender)));
    let done = |succeeded: bool| {
        let sender = sender.clone();
        Closure::<dyn FnMut()>::new(move || {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(succeeded);
            }
        })
    };
    let (succeeded, failed) = (done(true), done(false));
    request.set_onsuccess(Some(succeeded.as_ref().unchecked_ref()));
    request.set_onerror(Some(failed.as_ref().unchecked_ref()));
    let outcome = receiver.await;
    request.set_onsuccess(None);
    request.set_onerror(None);
    match outcome {
        Ok(true) => request.result(),
        _ => Err(JsValue::from_str("the browser's database refused")),
    }
}

async fn database() -> Result<IdbDatabase, JsValue> {
    if let Some(opened) = OPENED.with(|opened| opened.borrow().clone()) {
        return Ok(opened);
    }
    let factory = web_sys::window()
        .and_then(|window| window.indexed_db().ok().flatten())
        .ok_or_else(|| JsValue::from_str("this browser offers no database"))?;
    let request = factory.open_with_u32(DATABASE, 1)?;
    let upgraded = {
        let request = request.clone();
        Closure::<dyn FnMut()>::new(move || {
            if let Ok(database) = request.result() {
                let _ = database
                    .unchecked_into::<IdbDatabase>()
                    .create_object_store(STORE);
            }
        })
    };
    request.set_onupgradeneeded(Some(upgraded.as_ref().unchecked_ref()));
    let database: IdbDatabase = answer(&request).await?.unchecked_into();
    OPENED.with(|opened| *opened.borrow_mut() = Some(database.clone()));
    Ok(database)
}

async fn store(mode: IdbTransactionMode) -> Result<IdbObjectStore, JsValue> {
    database()
        .await?
        .transaction_with_str_and_mode(STORE, mode)?
        .object_store(STORE)
}

/// Every key that starts with `prefix`.
fn starting_with(prefix: &str) -> Result<IdbKeyRange, JsValue> {
    IdbKeyRange::bound(
        &JsValue::from_str(prefix),
        &JsValue::from_str(&format!("{prefix}\u{ffff}")),
    )
}

fn logged<T>(what: &str, result: Result<T, JsValue>) -> Option<T> {
    result.map_err(|error| log::warn!("{what}: {error:?}")).ok()
}

/// What is kept under a key.
pub async fn get(key: &str) -> Option<Vec<u8>> {
    let value = get_value(key).await?;
    Some(js_sys::Uint8Array::new(&value).to_vec())
}

/// What is kept under a key that is not bytes, see [`put_value`].
pub async fn get_value(key: &str) -> Option<JsValue> {
    let read = async {
        let request = store(IdbTransactionMode::Readonly)
            .await?
            .get(&JsValue::from_str(key))?;
        answer(&request).await
    };
    let value = logged(
        "nothing can be read from the browser's database",
        read.await,
    )?;
    (!value.is_undefined()).then_some(value)
}

/// Everything whose key starts with `prefix`, under the rest of its key.
///
/// In one go: a library of a thousand songs is read in the time a thousand
/// questions would take to be asked.
pub async fn all(prefix: &str) -> HashMap<String, Vec<u8>> {
    let read = async {
        let store = store(IdbTransactionMode::Readonly).await?;
        let range = starting_with(prefix)?;
        // Both are asked before either is waited for: a transaction ends as
        // soon as nothing more is asked of it.
        let keys = store.get_all_keys_with_key(&range)?;
        let values = store.get_all_with_key(&range)?;
        let keys = js_sys::Array::from(&answer(&keys).await?);
        let values = js_sys::Array::from(&answer(&values).await?);
        Ok::<_, JsValue>((keys, values))
    };
    let Some((keys, values)) = logged(
        "nothing can be read from the browser's database",
        read.await,
    ) else {
        return HashMap::new();
    };
    keys.iter()
        .zip(values.iter())
        .filter_map(|(key, value)| {
            let key = key.as_string()?.strip_prefix(prefix)?.to_string();
            Some((key, js_sys::Uint8Array::new(&value).to_vec()))
        })
        .collect()
}

/// Keeps something under a key.
pub async fn put(key: &str, bytes: &[u8]) {
    put_value(key, &js_sys::Uint8Array::from(bytes)).await;
}

/// Keeps something of the browser's own, such as the handle of a folder, and
/// says whether it is kept. Under a key no [`all`] asks for, which takes
/// everything for bytes.
pub async fn put_value(key: &str, value: &JsValue) -> bool {
    let written = async {
        let request = store(IdbTransactionMode::Readwrite)
            .await?
            .put_with_key(value, &JsValue::from_str(key))?;
        answer(&request).await
    };
    logged("the browser's database keeps nothing", written.await).is_some()
}

/// Forgets everything whose key starts with `prefix`, but for `keep`, which
/// names the rest of the keys.
pub async fn forget_except(prefix: &str, keep: &HashSet<String>) {
    let forgotten = async {
        let keys = store(IdbTransactionMode::Readonly)
            .await?
            .get_all_keys_with_key(&starting_with(prefix)?.into())?;
        let old: Vec<JsValue> = js_sys::Array::from(&answer(&keys).await?)
            .iter()
            .filter(|key| {
                key.as_string()
                    .and_then(|key| key.strip_prefix(prefix).map(|rest| !keep.contains(rest)))
                    .unwrap_or(false)
            })
            .collect();
        if old.is_empty() {
            return Ok(());
        }
        let store = store(IdbTransactionMode::Readwrite).await?;
        let requests = old
            .iter()
            .map(|key| store.delete(key))
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(last) = requests.last() {
            answer(last).await?;
        }
        Ok::<_, JsValue>(())
    };
    logged(
        "the browser's database cannot be tidied up",
        forgotten.await,
    );
}

/// Forgets everything whose key starts with `prefix`.
pub async fn forget(prefix: &str) {
    forget_except(prefix, &HashSet::new()).await;
}
