package app.cantara.Cantara;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.os.Process;

/**
 * Ends Cantara's process and opens Cantara in a new one.
 *
 * It runs in a process of its own (`android:process` in the manifest), because
 * one that ends itself cannot be relied on to open anything afterwards. Started
 * by packaging/android/MainActivity.kt, which says what for.
 */
public final class RestartActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        int old = getIntent().getIntExtra("process", 0);
        if (old > 0 && old != Process.myPid()) {
            Process.killProcess(old);
        }
        Intent open = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (open != null) {
            open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
            startActivity(open);
        }
        finish();
        Runtime.getRuntime().exit(0);
    }
}
