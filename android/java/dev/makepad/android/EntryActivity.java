package dev.makepad.android;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.util.Log;

import java.util.ArrayList;

/**
 * The door for other apps' share sheets and for the shortcuts of the launcher. It shows nothing and
 * passes what they bring on to the app's one activity, which may be running already. Android would
 * open a second one in the other app's task, and start the first one over for a shortcut.
 */
public final class EntryActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent given = getIntent();
        if (state == null && given != null) {
            ArrayList<Uri> pictures = Exchange.takes(given) ? Exchange.pictures(given) : new ArrayList<>();
            try {
                open(passedOn(given), pictures, true);
            } catch (SecurityException e) {
                // The other app named pictures without the right to read them. Reading them fails
                // again in the app, which says so.
                Log.w("Arco", "a share without the right to its pictures", e);
                open(passedOn(given), pictures, false);
            }
        }
        finish();
    }

    private void open(Intent intent, ArrayList<Uri> pictures, boolean granted) {
        intent.setClassName(this, getPackageName() + ".MakepadApp")
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        if (!pictures.isEmpty()) {
            // Android looks through the clip for what the right to read goes along with.
            ClipData clip = ClipData.newRawUri(null, pictures.get(0));
            for (Uri more : pictures.subList(1, pictures.size())) clip.addItem(new ClipData.Item(more));
            if (granted) {
                intent.setClipData(clip);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            } else {
                intent.putExtra(Exchange.PICTURES, clip);
            }
        }
        startActivity(intent);
    }

    /** Only what Arco knows how to use: any app can send an intent here. */
    private static Intent passedOn(Intent given) {
        if (Exchange.takes(given)) {
            return new Intent(given.getAction())
                    .setType(given.getType())
                    .putExtra(Intent.EXTRA_TEXT, given.getCharSequenceExtra(Intent.EXTRA_TEXT));
        }
        Uri page = given.getData();
        Intent open = new Intent(Intent.ACTION_VIEW);
        return page != null && "arco".equals(page.getScheme()) ? open.setData(page) : open;
    }
}
