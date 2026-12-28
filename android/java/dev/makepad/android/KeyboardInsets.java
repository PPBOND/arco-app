package dev.makepad.android;

import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;

import java.util.List;

/**
 * Tells Rust how much of the drawing surface the keyboard covers, on every frame while it slides.
 *
 * The window itself never moves or resizes for the keyboard (adjustNothing in the manifest):
 * resizing the surface would rebuild it and clear the glyph atlas on every tap into a field.
 */
final class KeyboardInsets extends WindowInsetsAnimation.Callback implements View.OnApplyWindowInsetsListener {
    /** Longer than any keyboard slides; ends the wait for an animation Android dropped. */
    private static final long SLIDE_LIMIT_MS = 1000;

    private final View root;
    private final MakepadSurface surface;
    private boolean sliding;
    private boolean visible;
    private int covered;

    KeyboardInsets(View root, MakepadSurface surface) {
        super(DISPATCH_MODE_CONTINUE_ON_SUBTREE);
        this.root = root;
        this.surface = surface;
        root.setOnApplyWindowInsetsListener(this);
        root.setWindowInsetsAnimationCallback(this);
        surface.addOnLayoutChangeListener((v, l, t, r, b, oldL, oldT, oldR, oldB) -> {
            if (!sliding) reportCurrent();
        });
    }

    @Override public WindowInsets onApplyWindowInsets(View view, WindowInsets insets) {
        // While the keyboard slides these are already the final insets; the animation reports each step.
        if (!sliding) report(insets);
        return view.onApplyWindowInsets(insets);
    }

    @Override public void onPrepare(WindowInsetsAnimation animation) {
        if (!moves(animation)) return;
        sliding = true;
        root.removeCallbacks(settle);
        root.postDelayed(settle, SLIDE_LIMIT_MS);
    }

    @Override public WindowInsets onProgress(WindowInsets insets, List<WindowInsetsAnimation> running) {
        for (WindowInsetsAnimation animation : running) {
            if (moves(animation)) {
                report(insets);
                break;
            }
        }
        return insets;
    }

    @Override public void onEnd(WindowInsetsAnimation animation) {
        if (moves(animation)) settle.run();
    }

    private final Runnable settle = new Runnable() {
        @Override public void run() {
            root.removeCallbacks(this);
            sliding = false;
            reportCurrent();
        }
    };

    private void reportCurrent() {
        WindowInsets insets = root.getRootWindowInsets();
        if (insets != null) report(insets);
    }

    private static boolean moves(WindowInsetsAnimation animation) {
        return (animation.getTypeMask() & WindowInsets.Type.ime()) != 0;
    }

    private void report(WindowInsets insets) {
        int[] corner = new int[2];
        surface.getLocationInWindow(corner);
        int below = root.getHeight() - corner[1] - surface.getHeight();
        int height = Math.max(0, insets.getInsets(WindowInsets.Type.ime()).bottom - below);
        boolean shown = insets.isVisible(WindowInsets.Type.ime());
        if (height == covered && shown == visible) return;
        if (visible && !shown) surface.editor.onHidden();
        covered = height;
        visible = shown;
        MakepadNative.surfaceOnResizeTextIME(height, shown);
    }
}
