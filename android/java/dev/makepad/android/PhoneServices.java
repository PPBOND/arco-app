package dev.makepad.android;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.net.Uri;
import android.os.Build;
import android.os.CancellationSignal;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.WindowManager;

/**
 * What Arco asks of the phone besides drawing: feedback under the finger, its screen lock, and
 * notifications about conversations that go on while the app is in the background.
 *
 * <p>Rust calls the public methods on its render thread. Answers go back through the native ones.
 */
final class PhoneServices {
    /** Answers of {@link #unlock}. */
    private static final int UNLOCKED = 1, REFUSED = 2, NO_LOCK = 3;
    private static final int OWNER = BiometricManager.Authenticators.BIOMETRIC_WEAK
            | BiometricManager.Authenticators.DEVICE_CREDENTIAL;

    /** Answers of {@link #noticeAccess}. */
    private static final int ALLOWED = 1, ASKABLE = 2, DENIED = 3;
    private static final int ASK_NOTICES = 0x4153;
    private static final String ASKED = "asked_notices";

    /** The notifications about conversations, told apart by their tag. */
    private static final int NOTICE = 1;
    private static final String COMPUTER = "arco.computer", THREAD = "arco.thread";

    /** The computer and the conversation of a notification the user opened, for Rust to take. */
    private static String[] opened;

    private static native void unlocked(int answer);
    private static native void noticeOpened();

    private final Activity activity;

    PhoneServices(Activity activity) {
        this.activity = activity;
    }

    // --- the first frame

    /** Longer than any phone takes for it; a start that went wrong must not stay on the splash. */
    private static final long START_LIMIT_MS = 4000;
    /** Of the process, not of this activity: a recreated one finds Rust drawing already. */
    private static volatile boolean started;

    /**
     * Keeps the splash screen until Rust has drawn. The window would otherwise show the surface
     * before that, which is black. Android goes on creating the surface meanwhile.
     */
    void holdStart(View content) {
        long limit = SystemClock.uptimeMillis() + START_LIMIT_MS;
        content.getViewTreeObserver().addOnPreDrawListener(new ViewTreeObserver.OnPreDrawListener() {
            @Override public boolean onPreDraw() {
                if (!started && SystemClock.uptimeMillis() < limit) return false;
                content.getViewTreeObserver().removeOnPreDrawListener(this);
                return true;
            }
        });
    }

    /** The first frame is on the surface. */
    public void started() {
        started = true;
    }

    // --- feedback

    /** One of HapticFeedbackConstants. The phone's own setting for touch feedback stays in force. */
    public void feel(int feedback) {
        activity.runOnUiThread(() -> activity.getWindow().getDecorView().performHapticFeedback(feedback));
    }

    /** Whether Android answers a long press, which it does by itself once a view took one. */
    public void setFeedback(boolean on) {
        activity.runOnUiThread(() -> {
            ViewGroup content = activity.findViewById(android.R.id.content);
            if (content.getChildCount() > 0) content.getChildAt(0).setHapticFeedbackEnabled(on);
        });
    }

    // --- the screen lock

    public boolean canUnlock() {
        BiometricManager manager = activity.getSystemService(BiometricManager.class);
        return manager != null && manager.canAuthenticate(OWNER) == BiometricManager.BIOMETRIC_SUCCESS;
    }

    /** Asks for a fingerprint, a face or the screen lock. */
    public void unlock(String title) {
        activity.runOnUiThread(() -> {
            if (!canUnlock()) {
                unlocked(NO_LOCK);
                return;
            }
            try {
                new BiometricPrompt.Builder(activity).setTitle(title).setAllowedAuthenticators(OWNER).build()
                        .authenticate(new CancellationSignal(), activity.getMainExecutor(), new Answer());
            } catch (RuntimeException e) {
                Log.w("Arco", "the screen lock cannot be asked for", e);
                unlocked(REFUSED);
            }
        });
    }

    private static final class Answer extends BiometricPrompt.AuthenticationCallback {
        @Override public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
            unlocked(UNLOCKED);
        }

        // One finger that was not recognized is no answer yet: the prompt stays open for the next.
        @Override public void onAuthenticationError(int code, CharSequence message) {
            unlocked(REFUSED);
        }
    }

    /** Keeps the page out of the list of recent apps. Before Android 13 screenshots are off as well. */
    public void hideInRecents(boolean hide) {
        activity.runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= 33) {
                activity.setRecentsScreenshotEnabled(!hide);
            } else if (hide) {
                activity.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            } else {
                activity.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
            }
        });
    }

    // --- notifications

    private NotificationManager notices() {
        return activity.getSystemService(NotificationManager.class);
    }

    private boolean permitted() {
        return Build.VERSION.SDK_INT < 33
                || activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED;
    }

    public int noticeAccess() {
        if (permitted()) return notices().areNotificationsEnabled() ? ALLOWED : DENIED;
        // Android shows its question twice at most. The first time it has nothing to explain either.
        boolean asked = prefs().getBoolean(ASKED, false);
        return asked && !activity.shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS)
                ? DENIED : ASKABLE;
    }

    /** Asks for notifications, or opens the phone's settings once only these can allow them. */
    public void askNotices() {
        activity.runOnUiThread(() -> {
            if (noticeAccess() == ASKABLE) {
                prefs().edit().putBoolean(ASKED, true).apply();
                activity.requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, ASK_NOTICES);
                return;
            }
            Intent settings = new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, activity.getPackageName());
            try {
                activity.startActivity(settings);
            } catch (RuntimeException e) {
                Log.w("Arco", "no notification settings", e);
            }
        });
    }

    private SharedPreferences prefs() {
        return activity.getSharedPreferences("arco", Context.MODE_PRIVATE);
    }

    /**
     * Shows a notification, in place of an earlier one with the same key. On a locked screen that
     * hides sensitive content only {@code covered} shows.
     */
    public void tell(String key, String title, String text, String covered, String computer, String thread,
                     String channel, String channelName, boolean urgent) {
        Notification.Builder notice = notice(channel, channelName,
                urgent ? NotificationManager.IMPORTANCE_HIGH : NotificationManager.IMPORTANCE_DEFAULT, computer, thread, key);
        Notification cover = notice(channel, channelName, 0, computer, thread, key).setContentTitle(covered).build();
        notices().notify(key, NOTICE, notice
                .setContentTitle(title)
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setCategory(urgent ? Notification.CATEGORY_MESSAGE : Notification.CATEGORY_STATUS)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setPublicVersion(cover)
                .setAutoCancel(true)
                .build());
    }

    /** Takes back every notification of {@link #tell}. */
    public void forgetNotices() {
        for (android.service.notification.StatusBarNotification shown : notices().getActiveNotifications()) {
            if (shown.getId() == NOTICE && shown.getTag() != null) notices().cancel(shown.getTag(), NOTICE);
        }
    }

    /** Stays connected in the background, with a quiet notification that says so. */
    public void watch(String title, String channelName) {
        Notification notice = notice("watching", channelName, NotificationManager.IMPORTANCE_LOW, null, null, "watch")
                .setContentTitle(title)
                .setOngoing(true)
                .setShowWhen(false)
                .setCategory(Notification.CATEGORY_SERVICE)
                .build();
        activity.runOnUiThread(() -> WatchService.start(activity.getApplicationContext(), notice));
    }

    public void stopWatching() {
        activity.runOnUiThread(() -> WatchService.stop(activity.getApplicationContext()));
    }

    private Notification.Builder notice(String channel, String name, int importance, String computer, String thread, String key) {
        // Creating a channel again only renames it, for a language chosen since.
        if (importance > 0) notices().createNotificationChannel(new NotificationChannel(channel, name, importance));
        Intent open = new Intent(activity, activity.getClass())
                .setData(Uri.fromParts("arco", key, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP)
                .putExtra(COMPUTER, computer)
                .putExtra(THREAD, thread);
        PendingIntent tap = PendingIntent.getActivity(activity, 0, open,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        int icon = activity.getResources().getIdentifier("ic_notice", "drawable", activity.getPackageName());
        return new Notification.Builder(activity, channel)
                .setSmallIcon(icon != 0 ? icon : android.R.drawable.stat_notify_chat)
                .setColor(0xFF007AFF)
                .setContentIntent(tap);
    }

    /**
     * The activity was opened. A notification names a conversation and a shortcut of the launcher a
     * page, which is told once; a share sheet brings text or pictures.
     */
    void open(Intent intent) {
        if (intent == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return;
        if (Exchange.takes(intent)) {
            Exchange.receive(activity, intent);
            return;
        }
        String thread = intent.getStringExtra(THREAD);
        Uri page = intent.getData();
        if (thread == null && page != null && "arco".equals(page.getScheme())) thread = "page:" + page.getSchemeSpecificPart();
        if (thread == null) return;
        synchronized (PhoneServices.class) {
            opened = new String[] {intent.getStringExtra(COMPUTER), thread};
        }
        noticeOpened();
    }

    // --- text to select

    /** Shows {@code text} on a page of its own, where Android's handles choose a part of it. */
    public void selectText(String title, String done, String text) {
        activity.runOnUiThread(() -> new TextPage(activity, title, done, text, false).show());
    }

    /** The same in a font that keeps the columns of code. */
    public void selectCode(String title, String done, String text) {
        activity.runOnUiThread(() -> new TextPage(activity, title, done, text, true).show());
    }

    // --- other apps

    public void shareText(String title, String text) {
        Exchange.shareText(activity, title, text);
    }

    public void shareFile(String title, String name, String type) {
        Exchange.shareFile(activity, title, name, type);
    }

    public void saveFile(String name, String type) {
        Exchange.saveFile(activity.getApplicationContext(), name, type);
    }

    public void playFile(String name, String close, String error) {
        activity.runOnUiThread(() -> VideoPage.play(activity, ExchangeFiles.uri(activity, name), close, error));
    }

    public void webLink(String url, String action, String close, String error, String queued) {
        activity.runOnUiThread(() -> Exchange.webLink(activity, url, action, close, error, queued));
    }

    // --- the home screen

    /** The limits {@link LimitsWidget} shows, as it describes them. */
    public void showLimits(String limits) {
        LimitsWidget.show(activity.getApplicationContext(), limits);
    }

    /** What {@link #open} kept: the computer and the conversation, or null. */
    public String[] takeOpened() {
        synchronized (PhoneServices.class) {
            String[] taken = opened;
            opened = null;
            return taken;
        }
    }
}
