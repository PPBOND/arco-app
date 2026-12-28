package dev.makepad.android;

import android.app.Activity;
import android.app.Dialog;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Bundle;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup.LayoutParams;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/**
 * A page with one text, to choose a part of it with Android's own handles and its menu: copy, share,
 * translate and what other apps add. Makepad draws the app itself, which has none of these.
 */
final class TextPage extends Dialog {
    /** iOS colors, like the palettes of the app: the page, the text and the accent. */
    private static final int[] LIGHT = {0xFFFFFFFF, 0xFF000000, 0xFF007AFF};
    private static final int[] DARK = {0xFF000000, 0xFFFFFFFF, 0xFF0A84FF};

    private final String title, done, text;
    private final boolean code, dark;

    TextPage(Activity activity, String title, String done, String text, boolean code) {
        // The bars show which of its palettes the app draws in, whatever the phone's own setting.
        this(activity, title, done, text, code, isDark(activity));
    }

    private TextPage(Activity activity, String title, String done, String text, boolean code, boolean dark) {
        super(activity, dark ? android.R.style.Theme_Material_NoActionBar : android.R.style.Theme_Material_Light_NoActionBar);
        this.title = title;
        this.done = done;
        this.text = text;
        this.code = code;
        this.dark = dark;
    }

    private static boolean isDark(Activity activity) {
        return Color.luminance(activity.getWindow().getNavigationBarColor()) < 0.5f;
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        int[] colors = dark ? DARK : LIGHT;
        int page = colors[0], ink = colors[1], accent = colors[2];

        TextView name = label(title, 17, ink);
        name.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        name.setSingleLine();
        name.setEllipsize(TextUtils.TruncateAt.END);
        name.setGravity(Gravity.CENTER);
        name.setAccessibilityHeading(true);

        TextView close = label(done, 17, accent);
        close.setTypeface(name.getTypeface());
        close.setGravity(Gravity.CENTER);
        close.setPadding(dp(16), 0, dp(16), 0);
        close.setBackground(new RippleDrawable(ColorStateList.valueOf(accent & 0x33FFFFFF), null, round()));
        close.setOnClickListener(view -> dismiss());

        FrameLayout bar = new FrameLayout(getContext());
        // As wide on the left as the button on the right, so that the title stays in the middle.
        FrameLayout.LayoutParams middle = new FrameLayout.LayoutParams(LayoutParams.MATCH_PARENT, dp(52));
        middle.setMargins(dp(84), 0, dp(84), 0);
        bar.addView(name, middle);
        bar.addView(close, new FrameLayout.LayoutParams(LayoutParams.WRAP_CONTENT, dp(44), Gravity.END | Gravity.CENTER_VERTICAL));

        TextView body = label(text, code ? 13 : 17, ink);
        if (code) body.setTypeface(Typeface.MONOSPACE);
        body.setLineSpacing(0, 1.25f);
        body.setPadding(dp(20), dp(8), dp(20), dp(32));
        body.setTextIsSelectable(true);
        body.setHighlightColor(accent & 0x4DFFFFFF);
        body.setTextSelectHandleLeft(tinted(body.getTextSelectHandleLeft(), accent));
        body.setTextSelectHandleRight(tinted(body.getTextSelectHandleRight(), accent));
        body.setMinHeight(dp(240));

        ScrollView scroll = new ScrollView(getContext());
        scroll.addView(body, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));

        LinearLayout all = new LinearLayout(getContext());
        all.setOrientation(LinearLayout.VERTICAL);
        all.setBackgroundColor(page);
        all.addView(bar, new LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, dp(52)));
        all.addView(scroll, new LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        all.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            return WindowInsets.CONSUMED;
        });
        setContentView(all);

        Window window = getWindow();
        window.setLayout(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT);
        window.setBackgroundDrawable(new ColorDrawable(page));
        window.setWindowAnimations(android.R.style.Animation_InputMethod);
        window.setDecorFitsSystemWindows(false);
        window.setStatusBarColor(page);
        window.setNavigationBarColor(page);
        WindowInsetsController bars = window.getInsetsController();
        if (bars != null) {
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            bars.setSystemBarsAppearance(dark ? 0 : light, light);
        }
    }

    private TextView label(String text, int size, int color) {
        TextView view = new TextView(getContext());
        view.setText(text);
        view.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
        view.setTextColor(color);
        return view;
    }

    private static Drawable tinted(Drawable handle, int color) {
        Drawable own = handle.mutate();
        own.setTint(color);
        return own;
    }

    private GradientDrawable round() {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(Color.WHITE);
        shape.setCornerRadius(dp(22));
        return shape;
    }

    private int dp(int value) {
        return Math.round(value * getContext().getResources().getDisplayMetrics().density);
    }
}
