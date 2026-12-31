package dev.makepad.android;

import android.app.Activity;
import android.app.DownloadManager;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import android.webkit.MimeTypeMap;
import android.webkit.URLUtil;
import android.widget.Toast;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Locale;

/**
 * Takes the text and the pictures that other apps share with Arco, and hands Arco's files and texts
 * to them. The answers go to Rust through the native methods, from a thread of their own.
 */
final class Exchange {
    /** As many as one message takes. */
    private static final int MOST_PICTURES = 4;
    /** Pictures that {@link EntryActivity} could not pass on the right to read. */
    static final String PICTURES = "arco.pictures";

    /** {@code missed} counts the pictures that could not be read or were too many. */
    private static native void received(String text, byte[][] pictures, int missed);
    /** A file was saved, or not, and why. */
    private static native void saved(String error);

    private Exchange() {}

    // --- from other apps

    static boolean takes(Intent intent) {
        return Intent.ACTION_SEND.equals(intent.getAction()) || Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction());
    }

    /**
     * The pictures of a share sheet's intent, also after {@link EntryActivity} passed them on. Only
     * another app's content counts: a file address could name one of Arco's own.
     */
    static ArrayList<Uri> pictures(Intent intent) {
        ArrayList<Uri> found = new ArrayList<>();
        try {
            if (Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction())) {
                ArrayList<Uri> many = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
                if (many != null) found.addAll(many);
            } else {
                Uri one = intent.getParcelableExtra(Intent.EXTRA_STREAM);
                if (one != null) found.add(one);
            }
        } catch (RuntimeException e) {
            Log.w("Arco", "a share without readable pictures", e);
        }
        ClipData clip = intent.getClipData();
        if (clip == null) clip = intent.getParcelableExtra(PICTURES);
        if (found.isEmpty() && clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) found.add(clip.getItemAt(i).getUri());
        }
        found.removeIf(uri -> uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme()));
        return found;
    }

    static void receive(Activity activity, Intent intent) {
        CharSequence shared = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
        String text = shared == null ? "" : shared.toString();
        ArrayList<Uri> uris = pictures(intent);
        ContentResolver resolver = activity.getContentResolver();
        new Thread(() -> {
            ArrayList<byte[]> pictures = new ArrayList<>();
            for (Uri uri : uris) {
                if (pictures.size() == MOST_PICTURES) break;
                try {
                    pictures.add(MakepadActivity.arcoScaledJpeg(resolver, uri));
                } catch (Exception | OutOfMemoryError e) {
                    Log.w("Arco", "a shared picture cannot be read", e);
                }
            }
            received(text, pictures.toArray(new byte[0][]), uris.size() - pictures.size());
        }, "arco-share").start();
    }

    // --- to other apps

    static void webLink(Activity activity, String url, String action, String close, String error, String queued) {
        try {
            Uri uri = Uri.parse(url).normalizeScheme();
            if (!("https".equals(uri.getScheme()) || "http".equals(uri.getScheme()))
                    || uri.getHost() == null || uri.getHost().isEmpty() || uri.getUserInfo() != null) {
                throw new IllegalArgumentException();
            }
            switch (action) {
                case "open":
                    activity.startActivity(new Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE));
                    break;
                case "download":
                    String name = URLUtil.guessFileName(url, null, null).replaceAll("[/\\\\\\p{Cntrl}]", "_");
                    if (name.isEmpty() || name.equals(".") || name.equals("..")) name = "download";
                    DownloadManager.Request request = new DownloadManager.Request(uri)
                            .setTitle(name)
                            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                            .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "Arco/" + name);
                    activity.getSystemService(DownloadManager.class).enqueue(request);
                    Toast.makeText(activity, queued, Toast.LENGTH_SHORT).show();
                    break;
                case "play":
                    VideoPage.play(activity, uri, close, error);
                    break;
                default:
                    throw new IllegalArgumentException();
            }
        } catch (RuntimeException e) {
            Toast.makeText(activity, error, Toast.LENGTH_LONG).show();
        }
    }

    static void shareText(Activity activity, String title, String text) {
        Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
        offer(activity, send, title);
    }

    /** Offers a file of {@link ExchangeFiles} to other apps. */
    static void shareFile(Activity activity, String title, String name, String type) {
        Uri uri = ExchangeFiles.uri(activity, name);
        Intent send = new Intent(Intent.ACTION_SEND)
                .setType(type)
                .putExtra(Intent.EXTRA_STREAM, uri)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        // The chooser passes on the right to read what the clip names.
        send.setClipData(ClipData.newRawUri(name, uri));
        offer(activity, send, title);
    }

    private static void offer(Activity activity, Intent send, String title) {
        activity.runOnUiThread(() -> {
            try {
                activity.startActivity(Intent.createChooser(send, title));
            } catch (RuntimeException e) {
                // Too long for one message between apps, or no app takes it.
                Log.w("Arco", "nothing takes the share", e);
                saved(String.valueOf(e.getMessage()));
            }
        });
    }

    /** Copies a file of {@link ExchangeFiles} into the phone's downloads, a picture into its gallery. */
    static void saveFile(Context context, String name, String type) {
        new Thread(() -> {
            String error = null;
            try {
                copyOut(context, name, type);
            } catch (IOException | RuntimeException e) {
                Log.w("Arco", "the file was not saved", e);
                error = String.valueOf(e.getMessage());
            }
            saved(error);
        }, "arco-save").start();
    }

    private static void copyOut(Context context, String name, String type) throws IOException {
        boolean picture = type.startsWith("image/");
        Uri collection = picture
                ? MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
                : MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY);
        // Android adds the ending it knows for a type, "build.log.txt", unless it expects this one.
        String ending = name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT);
        boolean expected = type.equals(MimeTypeMap.getSingleton().getMimeTypeFromExtension(ending));
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        values.put(MediaStore.MediaColumns.MIME_TYPE, picture || expected ? type : "application/octet-stream");
        values.put(MediaStore.MediaColumns.RELATIVE_PATH, picture ? "Pictures/Arco" : "Download/Arco");
        // Nobody sees it before it is whole.
        values.put(MediaStore.MediaColumns.IS_PENDING, 1);
        ContentResolver resolver = context.getContentResolver();
        Uri saved = resolver.insert(collection, values);
        if (saved == null) throw new IOException("no place for the file");
        try (InputStream in = new FileInputStream(new File(ExchangeFiles.folder(context), name));
             OutputStream out = resolver.openOutputStream(saved)) {
            if (out == null) throw new IOException("the file cannot be written");
            byte[] buffer = new byte[64 * 1024];
            for (int read; (read = in.read(buffer)) > 0; ) out.write(buffer, 0, read);
        } catch (IOException | RuntimeException e) {
            resolver.delete(saved, null, null);
            throw e;
        }
        ContentValues whole = new ContentValues();
        whole.put(MediaStore.MediaColumns.IS_PENDING, 0);
        resolver.update(saved, whole, null, null);
    }
}
