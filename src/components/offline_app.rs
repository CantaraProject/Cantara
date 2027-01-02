//! Has the browser keep the application, so that it starts without a network.
//!
//! The library is kept in [`crate::logic::web_database`]; the page itself, the
//! WebAssembly and what else it is made of can only be kept by a service
//! worker, which is `public/service-worker.js`. Browsers offer that over HTTPS
//! alone (and on `localhost`): a server reached over plain HTTP works as
//! before, with a network.
//!
//! The same browsers can install it, as a program with a window and an icon of
//! its own. What they need to know for that is in
//! `public/manifest.webmanifest`. Its addresses are relative, so that it fits
//! `/Cantara/` as well as the root of a server. It has no `id`: that one would
//! be taken from the root of the host, which on GitHub Pages belongs to
//! everything the project puts there.

use dioxus::prelude::*;
use rust_i18n::t;

/// Where the application lies on its host, with a slash at both ends.
fn scope() -> String {
    let base = dioxus::cli_config::web_base_path().unwrap_or_default();
    match base.trim_matches('/') {
        "" => "/".to_string(),
        base => format!("/{base}/"),
    }
}

/// Registers the service worker, once per visit.
#[component]
pub fn OfflineApp() -> Element {
    use_effect(|| {
        // It has not seen what was loaded before it was there, so it is told.
        let _ = document::eval(&format!(
            "if ('serviceWorker' in navigator) {{
                 var scope = {};
                 navigator.serviceWorker.register(scope + 'service-worker.js', {{ scope: scope }})
                     .then(function () {{ return navigator.serviceWorker.ready; }})
                     .then(function (registration) {{
                         var loaded = performance.getEntriesByType('resource')
                             .map(function (entry) {{ return entry.name; }});
                         registration.active.postMessage({{ loaded: loaded }});
                     }})
                     .catch(function (error) {{ console.warn('no offline use:', error); }});
             }}",
            serde_json::to_string(&scope()).unwrap_or_else(|_| "'/'".to_string())
        ));
    });
    // The browser says once that it could install Cantara, and only to who is
    // listening by then. What it says is kept for the button in the settings.
    // Registered before the manifest is named, without which it says nothing.
    use_hook(|| {
        let _ = document::eval(
            "window.addEventListener('beforeinstallprompt', function (event) {
                 window.cantaraInstall = event;
                 window.dispatchEvent(new Event('cantara-install'));
             });
             window.addEventListener('appinstalled', function () {
                 window.cantaraInstall = null;
                 window.dispatchEvent(new Event('cantara-install'));
             });",
        );
    });

    rsx! {
        document::Link { rel: "manifest", href: "{scope()}manifest.webmanifest" }
    }
}

/// Offers to install Cantara, where the browser would do it. Renders nothing
/// where it would not, or where it has been done.
#[component]
pub fn InstallOffer() -> Element {
    let mut possible = use_signal(|| false);
    use_future(move || async move {
        let mut said = document::eval(
            "var say = function () { dioxus.send(!!window.cantaraInstall); };
             window.addEventListener('cantara-install', say);
             say();
             await new Promise(function () {});",
        );
        while let Ok(now) = said.recv::<bool>().await {
            possible.set(now);
        }
    });

    if !possible() {
        return rsx! {};
    }
    rsx! {
        div { id: "install-cantara",
            button {
                class: "smaller-buttons",
                onclick: move |_| {
                    // Each of these can be used once. The browser makes a new
                    // one if the user has said no.
                    let _ = document::eval(
                        "var offer = window.cantaraInstall;
                         window.cantaraInstall = null;
                         window.dispatchEvent(new Event('cantara-install'));
                         if (offer) offer.prompt();",
                    );
                },
                { t!("settings.install_app").to_string() }
            }
            small { { t!("settings.install_app_description").to_string() } }
        }
    }
}
