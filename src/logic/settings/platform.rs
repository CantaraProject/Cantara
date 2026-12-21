//! Where the settings live on each platform, and what each platform needs to
//! reach the network and the file system.

use super::*;

pub(super) fn get_settings_file() -> Option<PathBuf> {
    get_settings_folder().map(|settings_folder| settings_folder.join("settings.json"))
}

/// Creates a new temporary directory in a platform-appropriate location.
///
/// On Android, the standard `/tmp` directory does not exist. The `tempfile` crate's
/// `TempDir::new()` would fail because `std::env::temp_dir()` returns `/tmp` when
/// `TMPDIR` is not set. Instead, we create temporary directories inside the app's
/// private storage obtained via JNI (`Context.getFilesDir()`).
///
/// On other platforms, this delegates to `TempDir::new()` which uses the system's
/// standard temp directory.
pub(super) fn create_temp_dir() -> Result<TempDir, String> {
    // On Android, use the app's private files directory as the temp base
    #[cfg(target_os = "android")]
    {
        if let Some(base) = get_android_files_dir() {
            let tmp_base = base.join("tmp");
            std::fs::create_dir_all(&tmp_base)
                .map_err(|e| format!("Failed to create Android temp base directory: {}", e))?;
            return TempDir::new_in(&tmp_base)
                .map_err(|e| format!("Failed to create temporary directory on Android: {}", e));
        }
        return Err("Failed to obtain Android files directory for temp storage".to_string());
    }

    #[allow(unreachable_code)]
    TempDir::new().map_err(|e| format!("Failed to create temporary directory: {}", e))
}

pub fn get_settings_folder() -> Option<PathBuf> {
    // On Android, the `dirs` crate cannot resolve standard config/data directories
    // because the HOME and XDG_* environment variables are not set by the Android runtime.
    // Use JNI to query the app's private files directory instead.
    #[cfg(target_os = "android")]
    if let Some(dir) = get_android_files_dir() {
        return Some(dir.join("cantara"));
    }

    // Try config_local_dir first (works on desktop Linux, macOS, Windows).
    // Fall back to data_local_dir and then home_dir for mobile (iOS)
    // where the config dir might not be available.
    dirs::config_local_dir()
        .or_else(dirs::data_local_dir)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
        .map(|dir| dir.join("cantara"))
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
pub(crate) fn mobile_tls_config() -> rustls::ClientConfig {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.add_parsable_certificates(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().cloned());
    rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth()
}

/// Returns the app's private files directory on Android via JNI.
///
/// Uses `ndk-context` to obtain the Android Activity reference, then calls
/// `Context.getFilesDir().getAbsolutePath()` through JNI to get a persistent,
/// app-private directory path.
#[cfg(target_os = "android")]
fn get_android_files_dir() -> Option<PathBuf> {
    // `::` because `dioxus::prelude::*` also brings a `jni` into scope; without
    // it the name is ambiguous and the Android build stops here.
    use ::jni::errors::Error as JniError;
    use ::jni::objects::JString;
    // jni 0.22 wants method names and signatures pre-encoded rather than as
    // `&str`; both macros do that at compile time.
    use ::jni::{jni_sig, jni_str};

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
    Some(path)
}
