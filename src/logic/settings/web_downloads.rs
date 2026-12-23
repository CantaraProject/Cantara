//! The archives of downloaded repositories, kept by the browser.
//!
//! A ZIP or a GitHub repository was downloaded again with every visit, which
//! GitHub allows sixty times an hour to everybody behind one address — a whole
//! congregation on one network — and which no visit without a network can do.
//!
//! So the archive is kept, and used at once by the next visit. If it is older
//! than [`FRESH`], a newer one is fetched on the side, for the visit after
//! that: a library that is there straight away is worth more than one that is
//! up to the minute.

use std::time::Duration;

use reqwest::Client;

use crate::logic::web_database;

/// How long an archive is used without looking for a newer one.
const FRESH: Duration = Duration::from_secs(60 * 60);

/// Under which key an archive is kept, and the one saying when it was fetched.
fn keys(prefix: &str) -> (String, String) {
    (
        format!("archive/{prefix}"),
        format!("archive-time/{prefix}"),
    )
}

/// The archive of the repository known as `prefix`.
pub(super) async fn archive(prefix: &str, url: &str, token: Option<&str>) -> Option<Vec<u8>> {
    let (key, time_key) = keys(prefix);
    let Some(kept) = web_database::get(&key).await else {
        return fetch_and_keep(prefix, url, token).await;
    };

    let fetched = web_database::get(&time_key)
        .await
        .and_then(|bytes| String::from_utf8(bytes).ok()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    if js_sys::Date::now() - fetched > FRESH.as_millis() as f64 {
        let (prefix, url) = (prefix.to_string(), url.to_string());
        let token = token.map(str::to_string);
        dioxus::dioxus_vdom::spawn_forever(async move {
            fetch_and_keep(&prefix, &url, token.as_deref()).await;
        });
    }
    Some(kept)
}

/// Forgets the archive of a repository that is no longer one of the user's.
pub(super) async fn forget(prefix: &str) {
    let (key, time_key) = keys(prefix);
    web_database::forget(&key).await;
    web_database::forget(&time_key).await;
}

async fn fetch_and_keep(prefix: &str, url: &str, token: Option<&str>) -> Option<Vec<u8>> {
    let archive = match fetch(url, token).await {
        Ok(archive) => archive,
        Err(error) => {
            log::error!("Failed to download ZIP: {error}");
            return None;
        }
    };
    // Not kept if it cannot be opened: an error page would then stand in for
    // the library until somebody cleared the browser.
    if zip::ZipArchive::new(std::io::Cursor::new(&archive)).is_ok() {
        let (key, time_key) = keys(prefix);
        web_database::put(&key, &archive).await;
        let now = js_sys::Date::now().to_string();
        web_database::put(&time_key, now.as_bytes()).await;
    }
    Some(archive)
}

async fn fetch(url: &str, token: Option<&str>) -> Result<Vec<u8>, reqwest::Error> {
    let mut request = Client::new().get(url).header("User-Agent", "Cantara");
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request.send().await?.error_for_status()?;
    Ok(response.bytes().await?.to_vec())
}
