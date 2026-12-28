package dev.makepad.android;

import android.app.ActivityManager;
import android.app.ApplicationExitInfo;
import android.content.Context;
import android.util.Base64;
import android.util.Log;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;

/**
 * Why the app last stopped, so a crash on a phone can be told apart from one on another. Nothing
 * leaves the phone: the settings page shows the report and the user may copy it.
 */
final class ExitReport {
    /** Rust reads and removes it together with its own panic file. */
    private static final String JAVA_CRASH = "java-crash.txt";
    private static final int TRACE_LIMIT = 1 << 20;

    private ExitReport() {}

    /** Keeps the stack of an uncaught Java exception, which Android's records leave out. */
    static void install(Context context) {
        File file = new File(context.getFilesDir(), JAVA_CRASH);
        Thread.UncaughtExceptionHandler next = Thread.getDefaultUncaughtExceptionHandler();
        if (next instanceof Recorder) return;
        Thread.setDefaultUncaughtExceptionHandler(new Recorder(file, next));
    }

    private static final class Recorder implements Thread.UncaughtExceptionHandler {
        private final File file;
        private final Thread.UncaughtExceptionHandler next;

        Recorder(File file, Thread.UncaughtExceptionHandler next) {
            this.file = file;
            this.next = next;
        }

        @Override public void uncaughtException(Thread thread, Throwable error) {
            try (PrintStream out = new PrintStream(new FileOutputStream(file), false, "UTF-8")) {
                out.println("Java exception on " + thread.getName());
                error.printStackTrace(out);
            } catch (IOException | RuntimeException e) {
                Log.w("Arco", "could not keep the crash", e);
            }
            if (next != null) next.uncaughtException(thread, error);
        }
    }

    /** Android's records of abnormal ends after {@code after}, newest first, as a JSON array. */
    static String since(Context context, long after) {
        JSONArray exits = new JSONArray();
        try {
            ActivityManager manager = context.getSystemService(ActivityManager.class);
            for (ApplicationExitInfo exit : manager.getHistoricalProcessExitReasons(null, 0, 8)) {
                if (exit.getTimestamp() <= after) break;
                String reason = reason(exit.getReason());
                if (reason == null) continue;
                exits.put(new JSONObject()
                        .put("time", exit.getTimestamp())
                        .put("reason", reason)
                        .put("status", exit.getStatus())
                        .put("description", exit.getDescription())
                        .put("memoryKb", exit.getPss())
                        .put("foreground", exit.getImportance() <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND)
                        .put("trace", exit.getReason() == ApplicationExitInfo.REASON_CRASH_NATIVE ? trace(exit) : null));
            }
        } catch (JSONException | RuntimeException e) {
            Log.w("Arco", "could not read the exit records", e);
        }
        return exits.toString();
    }

    /** Null for an ordinary end: the user or an update closed the app. */
    private static String reason(int code) {
        switch (code) {
            case ApplicationExitInfo.REASON_CRASH: return "java-crash";
            case ApplicationExitInfo.REASON_CRASH_NATIVE: return "native-crash";
            case ApplicationExitInfo.REASON_ANR: return "not-responding";
            case ApplicationExitInfo.REASON_SIGNALED: return "signaled";
            case ApplicationExitInfo.REASON_LOW_MEMORY: return "low-memory";
            case ApplicationExitInfo.REASON_INITIALIZATION_FAILURE: return "start-failure";
            case ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE: return "resource-usage";
            case ApplicationExitInfo.REASON_DEPENDENCY_DIED: return "dependency-died";
            default: return null;
        }
    }

    /** The tombstone Android 12 and newer keep, a protocol buffer. */
    private static String trace(ApplicationExitInfo exit) {
        try (InputStream in = exit.getTraceInputStream()) {
            if (in == null) return null;
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] block = new byte[8192];
            for (int read; out.size() < TRACE_LIMIT && (read = in.read(block)) > 0; ) out.write(block, 0, read);
            return Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP);
        } catch (IOException e) {
            return null;
        }
    }
}
