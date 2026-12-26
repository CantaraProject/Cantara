//! Where the settings live on each platform, and what each platform needs to
//! reach the network and the file system.

use super::*;

pub(super) fn get_settings_file() -> Option<PathBuf> {
    get_settings_folder().map(|settings_folder| settings_folder.join("settings.json"))
}

/// The variable that names the folder a test keeps everything in.
#[cfg(all(feature = "test-harness", not(target_arch = "wasm32")))]
pub const TEST_FOLDER: &str = "CANTARA_TEST_FOLDER";

pub fn get_settings_folder() -> Option<PathBuf> {
    // On Android, the `dirs` crate cannot resolve standard config/data directories
    // because the HOME and XDG_* environment variables are not set by the Android runtime.
    // Use JNI to query the app's private files directory instead.
    #[cfg(target_os = "android")]
    if let Some(dir) = get_android_files_dir() {
        return Some(dir.join("cantara"));
    }

    // A test must not write over the settings of whoever runs it. On Windows
    // and macOS the folders are not taken from the environment alone.
    #[cfg(all(feature = "test-harness", not(target_arch = "wasm32")))]
    if let Some(folder) = std::env::var_os(TEST_FOLDER) {
        return Some(PathBuf::from(folder).join("cantara"));
    }

    // Try config_local_dir first (works on desktop Linux, macOS, Windows).
    // Fall back to data_local_dir and then home_dir for mobile (iOS)
    // where the config dir might not be available.
    dirs::config_local_dir()
        .or_else(dirs::data_local_dir)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
        .map(|dir| dir.join("cantara"))
}

/// How long to wait for a server to pick up. Offline this usually fails at
/// once; behind a network that swallows everything it would take minutes,
/// with the library waiting although it is cached.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// What every HTTP client of the program starts from.
pub(crate) fn http_client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let builder = builder.use_preconfigured_tls(mobile_tls_config());
    builder
}

/// Creates a rustls `ClientConfig` using embedded Mozilla root certificates
/// (from the `webpki-root-certs` crate) instead of the platform verifier.
///
/// On Android, the default TLS configuration in reqwest uses
/// `rustls-platform-verifier`, which performs certificate verification via JNI
/// and a Java helper class (`rustls-platform-verifier-android`). If that class
/// is not bundled in the APK (which is the case for Dioxus-built apps), the
/// JNI class-loading fails and causes a fatal SIGABRT.
///
/// By providing a pre-configured `ClientConfig` with WebPKI roots we bypass
/// the platform verifier entirely, while still verifying server certificates
/// against Mozilla's trusted root CA bundle.
#[cfg(any(target_os = "android", target_os = "ios"))]
fn mobile_tls_config() -> rustls::ClientConfig {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    // The provider that reqwest brings, and that rustls chose by itself before.
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    // Fails only for a provider without a cipher for any of the versions.
    #[allow(clippy::expect_used)]
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs has ciphers for TLS 1.2 and 1.3")
        .with_root_certificates(root_store)
        .with_no_client_auth()
}

/// Returns the app's private files directory on Android via JNI.
///
/// Uses `ndk-context` to obtain the Android Activity reference, then calls
/// `Context.getFilesDir().getAbsolutePath()` through JNI to get a persistent,
/// app-private directory path.
///
/// Asked once: it stays the same, and Java can be reached neither from every
/// stack nor for free.
#[cfg(target_os = "android")]
fn get_android_files_dir() -> Option<PathBuf> {
    // `::` because `dioxus::prelude::*` also brings a `jni` into scope; without
    // it the name is ambiguous and the Android build stops here.
    use ::jni::errors::Error as JniError;
    use ::jni::objects::JString;
    // jni 0.22 wants method names and signatures pre-encoded rather than as
    // `&str`; both macros do that at compile time.
    use ::jni::{jni_sig, jni_str};

    static FOUND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(path) = FOUND.get() {
        return Some(path.clone());
    }

    // The VM, the activity and a Java exception left behind are all
    // [`with_activity`](crate::logic::android_jni::with_activity)'s business,
    // as they are for every other call into Java.
    let path = crate::logic::android_jni::with_activity(
        "ask Android for the app's files directory",
        |env, activity| {
            // Context.getFilesDir() -> java.io.File
            let files_dir = env
                .call_method(
                    activity,
                    jni_str!("getFilesDir"),
                    jni_sig!("()Ljava/io/File;"),
                    &[],
                )?
                .l()?;

            // File.getAbsolutePath() -> java.lang.String
            let path = env
                .call_method(
                    &files_dir,
                    jni_str!("getAbsolutePath"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;

            let path = env.cast_local::<JString>(path)?;
            Ok::<PathBuf, JniError>(PathBuf::from(path.try_to_string(env)?))
        },
    )?;

    log::info!("Android files directory: {}", path.display());
    Some(FOUND.get_or_init(|| path).clone())
}
