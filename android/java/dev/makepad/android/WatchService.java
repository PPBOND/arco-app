package dev.makepad.android;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.os.IBinder;
import android.util.Log;

/**
 * Keeps the process, and with it the connection to the computer, while a conversation goes on and the
 * app is in the background. It does nothing itself: Rust starts it when the app leaves the screen and
 * stops it once nothing goes on. Everything here runs on the main thread.
 */
public final class WatchService extends Service {
    private static final int NOTICE = 2;

    private static Notification notice;
    private static boolean wanted;
    private static boolean running;

    static void start(Context context, Notification shown) {
        notice = shown;
        if (running) {
            context.getSystemService(NotificationManager.class).notify(NOTICE, shown);
        } else if (!wanted) {
            try {
                context.startForegroundService(new Intent(context, WatchService.class));
            } catch (IllegalStateException e) {
                // Android 12 and later allow it only right after the app left the screen.
                Log.w("Arco", "no connection in the background", e);
                return;
            }
        }
        wanted = true;
    }

    /** Android ends an app whose service was asked for and then never shows: one on its way stops itself. */
    static void stop(Context context) {
        wanted = false;
        if (running) context.stopService(new Intent(context, WatchService.class));
    }

    @Override public int onStartCommand(Intent intent, int flags, int id) {
        try {
            startForeground(NOTICE, notice);
            running = true;
        } catch (RuntimeException e) {
            Log.w("Arco", "no connection in the background", e);
            wanted = false;
        }
        if (!wanted) stopSelf();
        return START_NOT_STICKY;
    }

    @Override public void onDestroy() {
        running = false;
        wanted = false;
        super.onDestroy();
    }

    @Override public IBinder onBind(Intent intent) {
        return null;
    }
}
