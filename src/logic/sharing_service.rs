//! Keeps Android from stopping a shared presentation.
//!
//! The server is a thread of the app, and Android stops an app's threads
//! shortly after another app is in front or the screen has gone dark. The
//! viewers' pages then wait for an answer that comes when Cantara is opened
//! again. An app may go on working if it says so to the user, which is what a
//! foreground service is: a notification for as long as the work lasts.
//!
//! The service itself does nothing but hold the notification and keep the
//! processor and the wi-fi awake. It has to be a Java class, which is
//! `packaging/android/java/app/cantara/Cantara/SharingService.java`; it is
//! added to the app by `packaging/scripts/build-android-apk.sh`. In an app that
//! was built without that script, starting it fails with a line in the log and
//! sharing works while Cantara is in front.

use ::jni::errors::Error as JniError;
use ::jni::objects::{JObject, JValue};
use ::jni::{Env, jni_sig, jni_str};
use rust_i18n::t;

use super::android_jni::{sdk_int, with_activity};

/// Android 8, the first version that tells foreground services from others.
const ANDROID_8: i32 = 26;

const SERVICE: &str = "app.cantara.Cantara.SharingService";

/// Starts the service. Only while Cantara is in front, which it is when
/// somebody has just thrown the switch.
pub fn start() {
    let title = t!("selection.share_local_notification").to_string();
    with_activity("keep sharing in the background", |env, activity| {
        let intent = service_intent(env, activity)?;
        let key = env.new_string("title")?;
        let title = env.new_string(&title)?;
        env.call_method(
            &intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&key), JValue::Object(&title)],
        )?;
        if sdk_int(env)? >= ANDROID_8 {
            env.call_method(
                activity,
                jni_str!("startForegroundService"),
                jni_sig!("(Landroid/content/Intent;)Landroid/content/ComponentName;"),
                &[JValue::Object(&intent)],
            )?;
        } else {
            env.call_method(
                activity,
                jni_str!("startService"),
                jni_sig!("(Landroid/content/Intent;)Landroid/content/ComponentName;"),
                &[JValue::Object(&intent)],
            )?;
        }
        Ok(())
    });
}

pub fn stop() {
    with_activity("stop sharing in the background", |env, activity| {
        let intent = service_intent(env, activity)?;
        env.call_method(
            activity,
            jni_str!("stopService"),
            jni_sig!("(Landroid/content/Intent;)Z"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    });
}

fn service_intent<'local>(
    env: &mut Env<'local>,
    activity: &JObject,
) -> Result<JObject<'local>, JniError> {
    let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("()V"), &[])?;
    let class = env.new_string(SERVICE)?;
    env.call_method(
        &intent,
        jni_str!("setClassName"),
        jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;"),
        &[JValue::Object(activity), JValue::Object(&class)],
    )?;
    Ok(intent)
}
