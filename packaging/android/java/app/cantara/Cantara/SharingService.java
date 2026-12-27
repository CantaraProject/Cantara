package app.cantara.Cantara;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/**
 * Keeps Cantara running while it shares a presentation in the local network.
 *
 * Started and stopped from Rust, see src/logic/sharing_service.rs. The server is
 * there; this holds the notification without which Android would stop it.
 */
public final class SharingService extends Service {
    private static final String CHANNEL = "sharing";
    private static final int NOTIFICATION = 1;

    private PowerManager.WakeLock processor;
    private WifiManager.WifiLock wifi;

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String title = intent == null ? null : intent.getStringExtra("title");
        Notification notification = notification(title == null ? "Cantara" : title);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                    NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE);
        } else {
            startForeground(NOTIFICATION, notification);
        }
        stayAwake();
        // If Android ends the app after all, the server is gone, and a service
        // without it would announce something that is not there.
        return START_NOT_STICKY;
    }

    // Android before 8 has only the builder without a channel.
    @SuppressWarnings("deprecation")
    private Notification notification(String title) {
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationChannel channel =
                    new NotificationChannel(CHANNEL, "Cantara", NotificationManager.IMPORTANCE_LOW);
            getSystemService(NotificationManager.class).createNotificationChannel(channel);
            builder = new Notification.Builder(this, CHANNEL);
        } else {
            builder = new Notification.Builder(this);
        }
        builder.setContentTitle(title)
                .setSmallIcon(android.R.drawable.stat_sys_upload_done)
                .setOngoing(true);

        Intent open = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (open != null) {
            builder.setContentIntent(
                    PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE));
        }
        return builder.build();
    }

    // Without a time limit: a service has no fixed length, and both are let go
    // in onDestroy.
    @SuppressWarnings("deprecation")
    private void stayAwake() {
        if (processor == null) {
            PowerManager power = (PowerManager) getSystemService(Context.POWER_SERVICE);
            processor = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Cantara:sharing");
            processor.acquire();
        }
        if (wifi == null) {
            WifiManager manager =
                    (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
            if (manager != null) {
                wifi = manager.createWifiLock(
                        WifiManager.WIFI_MODE_FULL_HIGH_PERF, "Cantara:sharing");
                wifi.acquire();
            }
        }
    }

    @Override
    public void onDestroy() {
        if (processor != null && processor.isHeld()) {
            processor.release();
        }
        if (wifi != null && wifi.isHeld()) {
            wifi.release();
        }
        super.onDestroy();
    }

    /** Cantara was swiped away from the list of recent apps. */
    @Override
    public void onTaskRemoved(Intent rootIntent) {
        stopSelf();
        super.onTaskRemoved(rootIntent);
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
