//! Has the browser keep the application, so that it starts without a network.
//!
//! The library is kept in [`crate::logic::web_database`]; the page itself, the
//! WebAssembly and what else it is made of can only be kept by a service
//! worker, which is `public/service-worker.js`. Browsers offer that over HTTPS
//! alone (and on `localhost`): a server reached over plain HTTP works as
//! before, with a network.

use dioxus::prelude::*;

/// Registers the service worker, once per visit.
#[component]
pub fn OfflineApp() -> Element {
    use_effect(|| {
        let base = dioxus::cli_config::web_base_path().unwrap_or_default();
        let base = base.trim_matches('/');
        let scope = if base.is_empty() {
            "/".to_string()
        } else {
            format!("/{base}/")
        };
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
            serde_json::to_string(&scope).unwrap_or_else(|_| "'/'".to_string())
        ));
    });

    rsx! {}
}
