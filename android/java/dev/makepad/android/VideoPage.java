package dev.makepad.android;

import android.app.Activity;
import android.app.Dialog;
import android.graphics.Color;
import android.net.Uri;
import android.view.Gravity;
import android.view.ViewGroup.LayoutParams;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.MediaController;
import android.widget.ProgressBar;
import android.widget.Toast;
import android.widget.VideoView;

/** A phone-native player for a downloaded project file or a web link chosen by the user. */
final class VideoPage {
    private VideoPage() {}

    static void play(Activity activity, Uri uri, String close, String error) {
        if (activity.isFinishing() || activity.isDestroyed() || !activity.hasWindowFocus()) return;
        Dialog page = new Dialog(activity, android.R.style.Theme_Material_NoActionBar);
        FrameLayout content = new FrameLayout(page.getContext());
        content.setBackgroundColor(Color.BLACK);
        VideoView video = new VideoView(page.getContext());
        content.addView(video, new FrameLayout.LayoutParams(
                LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT, Gravity.CENTER));
        ProgressBar loading = new ProgressBar(page.getContext());
        content.addView(loading, new FrameLayout.LayoutParams(
                LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.CENTER));
        Button done = new Button(page.getContext());
        done.setText(close);
        done.setOnClickListener(v -> page.dismiss());
        content.addView(done, new FrameLayout.LayoutParams(
                LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.TOP | Gravity.END));
        page.setContentView(content);
        MediaController controls = new MediaController(page.getContext());
        video.setMediaController(controls);
        video.setOnPreparedListener(player -> {
            loading.setVisibility(android.view.View.GONE);
            video.start();
            controls.show();
        });
        video.setOnCompletionListener(player -> controls.show(0));
        video.setOnErrorListener((player, what, extra) -> {
            page.dismiss();
            Toast.makeText(activity, error, Toast.LENGTH_LONG).show();
            return true;
        });
        page.setOnDismissListener(dialog -> {
            controls.hide();
            video.stopPlayback();
        });
        try {
            page.show();
            video.setVideoURI(uri);
        } catch (RuntimeException e) {
            page.dismiss();
            Toast.makeText(activity, error, Toast.LENGTH_LONG).show();
        }
    }
}
