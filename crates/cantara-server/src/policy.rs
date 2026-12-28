//! What a page of this server may load and do (Content-Security-Policy).
//!
//! Everything it needs comes from this server, so a script from anywhere else
//! is one somebody slipped in. It would act with the login of whoever looks at
//! the page.

use axum::http::header::CONTENT_SECURITY_POLICY;
use axum::http::{HeaderMap, HeaderValue};

/// The pages the server draws itself: no script at all, and in nobody's frame,
/// where a click on "Allow" could be brought about.
pub const OWN_PAGE: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; \
                            form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// The page that lets a program in. Its form ends at that program's own port on
/// the computer, and browsers hold the way there against the form as well.
pub const AUTHORIZE_PAGE: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; \
                                  form-action 'self' http:; base-uri 'none'; frame-ancestors 'none'";

/// The web build. Dioxus runs the scripts of its components with `Function`,
/// which takes `unsafe-eval`, and the page it generates starts itself with a
/// script in it. Where data may come from is left open: repositories are fetched from
/// wherever they are.
pub const WEB_BUILD: &str = "script-src 'self' 'unsafe-inline' 'unsafe-eval'; \
                             worker-src 'self' blob:; object-src 'none'; base-uri 'self'; \
                             frame-ancestors 'self'";

/// The same for a presentation opened by its link (`/s/…`). A congregation may
/// show that in a page of its own.
pub const SHARED_PRESENTATION: &str = "script-src 'self' 'unsafe-inline' 'unsafe-eval'; \
                                       worker-src 'self' blob:; object-src 'none'; base-uri 'self'";

pub fn set(headers: &mut HeaderMap, policy: &'static str) {
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
}
