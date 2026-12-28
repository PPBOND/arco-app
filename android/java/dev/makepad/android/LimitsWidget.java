package dev.makepad.android;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.net.Uri;
import android.os.Bundle;
import android.text.format.DateFormat;
import android.util.Log;
import android.view.View;
import android.widget.RemoteViews;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.Calendar;
import java.util.Date;
import java.util.Locale;

/**
 * The plan limits on the home screen, as the app read them last. A tap opens the usage page.
 *
 * <p>Rust hands them over whenever they change: {@code {"title", "over", "english", "left", "at",
 * "limits": [[name, window, percent used, resets at or 0], …]}}, the ones to show first in front,
 * with times in Unix milliseconds. The widget keeps them, so it also shows them while the app is
 * not running, and a limit whose time has passed as reset.
 */
public final class LimitsWidget extends AppWidgetProvider {
    private static final String KEPT = "limits_widget";
    private static final long DAY = 24 * 3_600_000L;
    /** Layout units: a row, a larger one, what is around the rows, and what one needs in width. */
    private static final int ROW = 50, BIG = 84, AROUND = 40, COLUMN = 125;

    /** The system colors of the app's rings: blue, orange from 70 % on and red from 90 % on. */
    private static final int BLUE = 0xFF0A84FF, ORANGE = 0xFFFF9500, RED = 0xFFFF3B30, TRACK = 0x33787880;

    static void show(Context context, String limits) {
        kept(context).edit().putString(KEPT, limits).apply();
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        if (manager == null) return;
        for (int id : manager.getAppWidgetIds(new ComponentName(context, LimitsWidget.class))) {
            draw(context, manager, id);
        }
    }

    @Override public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        for (int id : ids) draw(context, manager, id);
    }

    @Override public void onAppWidgetOptionsChanged(Context context, AppWidgetManager manager, int id, Bundle size) {
        draw(context, manager, id);
    }

    private static SharedPreferences kept(Context context) {
        return context.getSharedPreferences("arco", Context.MODE_PRIVATE);
    }

    private static void draw(Context context, AppWidgetManager manager, int id) {
        RemoteViews page = new RemoteViews(context.getPackageName(), R.layout.limits_widget);
        try {
            fill(context, page, manager.getAppWidgetOptions(id));
        } catch (JSONException e) {
            Log.w("Arco", "the kept limits cannot be read", e);
        }
        Intent usage = new Intent(Intent.ACTION_VIEW, Uri.parse("arco:usage"), context, EntryActivity.class);
        page.setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(context, 0, usage,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        manager.updateAppWidget(id, page);
    }

    private static void fill(Context context, RemoteViews page, Bundle size) throws JSONException {
        JSONObject data = new JSONObject(kept(context).getString(KEPT, "{}"));
        JSONArray limits = data.optJSONArray("limits");
        int count = limits == null ? 0 : limits.length();
        page.setViewVisibility(R.id.limits_none, count == 0 ? View.VISIBLE : View.GONE);
        if (count == 0) return;

        page.setTextViewText(R.id.limits_title, data.getString("title"));
        page.setTextViewText(R.id.limits_time, readAt(context, data.getLong("at")));
        // Upright a widget is as wide as the least and as high as the greatest size it is given.
        int width = size.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0);
        int height = size.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 0);
        int rows = Math.max(1, Math.min(4, (height - AROUND) / ROW));
        boolean two = width >= 2 * COLUMN && count > 1;
        int shown = Math.min(count, two ? 2 * rows : rows);
        boolean big = (height - AROUND) / BIG >= (two ? (shown + 1) / 2 : shown);
        int[] columns = {R.id.limits_first, R.id.limits_second};
        for (int column : columns) page.removeAllViews(column);
        page.setViewVisibility(R.id.limits_second, two ? View.VISIBLE : View.GONE);
        for (int index = 0; index < shown; index++) {
            page.addView(columns[two ? index % 2 : 0], row(context, data, limits.getJSONArray(index), big));
        }
        // An odd one out would sit in the middle of its column, below its neighbor.
        if (two && shown % 2 == 1) {
            RemoteViews blank = new RemoteViews(context.getPackageName(), layout(big));
            blank.setViewVisibility(R.id.limit_row, View.INVISIBLE);
            page.addView(columns[1], blank);
        }
    }

    private static int layout(boolean big) {
        return big ? R.layout.limits_widget_item_big : R.layout.limits_widget_item;
    }

    private static RemoteViews row(Context context, JSONObject data, JSONArray limit, boolean big) throws JSONException {
        long resets = limit.getLong(3), now = System.currentTimeMillis();
        boolean over = resets > 0 && resets <= now;
        int used = over ? 0 : limit.getInt(2);
        int shown = data.getBoolean("left") ? 100 - used : used;
        String when = over ? data.getString("over") : resets > 0 ? resetsAt(context, data, resets, now) : "";
        String window = limit.getString(1);
        RemoteViews row = new RemoteViews(context.getPackageName(), layout(big));
        row.setTextViewText(R.id.limit_name, limit.getString(0));
        row.setTextViewText(R.id.limit_when, when.isEmpty() ? window : window + " · " + when);
        row.setTextViewText(R.id.limit_share, shown + "%");
        int color = used >= 90 ? RED : used >= 70 ? ORANGE : BLUE;
        row.setImageViewBitmap(R.id.limit_ring, ring(context, big ? 62 : 42, shown, color));
        return row;
    }

    /** The time today, else the weekday, else the date. */
    private static String resetsAt(Context context, JSONObject data, long at, long now) throws JSONException {
        int days = daysBetween(now, at);
        if (days == 0) return DateFormat.getTimeFormat(context).format(new Date(at));
        Locale locale = data.getBoolean("english") ? Locale.ENGLISH : Locale.SIMPLIFIED_CHINESE;
        return DateFormat.format(DateFormat.getBestDateTimePattern(locale, days < 7 ? "EEE" : "Md"), at).toString();
    }

    private static String readAt(Context context, long at) {
        if (at == 0) return "";
        long now = System.currentTimeMillis();
        return daysBetween(at, now) == 0
                ? DateFormat.getTimeFormat(context).format(new Date(at))
                : DateFormat.getDateFormat(context).format(new Date(at));
    }

    /** By the phone's calendar. A day with a clock change is not 24 hours long. */
    private static int daysBetween(long from, long to) {
        return (int) Math.round((double) (midnight(to) - midnight(from)) / DAY);
    }

    private static long midnight(long at) {
        Calendar day = Calendar.getInstance();
        day.setTimeInMillis(at);
        day.set(Calendar.HOUR_OF_DAY, 0);
        day.set(Calendar.MINUTE, 0);
        day.set(Calendar.SECOND, 0);
        day.set(Calendar.MILLISECOND, 0);
        return day.getTimeInMillis();
    }

    private static Bitmap ring(Context context, int size, int percent, int color) {
        float unit = context.getResources().getDisplayMetrics().density * size / 42;
        int side = Math.round(42 * unit);
        float edge = 3 * unit;
        Bitmap ring = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(ring);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(4.5f * unit);
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setColor(TRACK);
        canvas.drawOval(edge, edge, side - edge, side - edge, paint);
        if (percent > 0) {
            paint.setColor(color);
            canvas.drawArc(edge, edge, side - edge, side - edge, -90, 3.6f * percent, false, paint);
        }
        return ring;
    }
}
