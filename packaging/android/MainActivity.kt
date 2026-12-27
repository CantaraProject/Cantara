package dev.dioxus.main

import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Process
import android.util.Log

typealias BuildConfig = app.cantara.Cantara.BuildConfig

/**
 * dx's own activity, and what it lacks: starting Cantara again when Android
 * builds the activity anew.
 *
 * Android does so when something about the system changes that the manifest does
 * not name. It names all there is in Android 14
 * (packaging/android/res/values/config_changes.xml), so this is for what a later
 * version brings: without a page, starting again is the better end. wry makes a
 * second web view, but Dioxus has sent the page to the first one and does not
 * send it again: the screen would stay blank for as long as the process lives.
 *
 * Used by dx, see `android_main_activity` in Dioxus.toml.
 */
class MainActivity : WryActivity() {
    override fun onDestroy() {
        if (isChangingConfigurations) {
            startAgain()
        }
        super.onDestroy()
    }

    private fun startAgain() {
        // By name: the class is added by packaging/scripts/build-android-apk.sh,
        // and dx builds the app without it first.
        val restart = Intent()
            .setClassName(packageName, "app.cantara.Cantara.RestartActivity")
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
            .putExtra("process", Process.myPid())
        try {
            startActivity(restart)
        } catch (problem: ActivityNotFoundException) {
            Log.w("Cantara", "Cannot start again after a change of the system", problem)
        }
    }
}
