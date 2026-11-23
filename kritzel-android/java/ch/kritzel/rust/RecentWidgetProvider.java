package ch.kritzel.rust;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.widget.RemoteViews;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.InputStreamReader;
import java.util.Locale;

/**
 * Home screen widget "Zuletzt geöffnet" (recently opened). No domain logic: the Rust app writes
 * {@code widget_recent.json} (see {@code Library::write_widget_snapshot}); this only shows it. A tap on a row starts
 * {@link KritzelActivity} with the notebook ID, "+" asks for a new notebook. The look comes from
 * {@link WidgetConfigActivity}. Updates only on open/close of the app and on request, no periodic wake-ups.
 */
public class RecentWidgetProvider extends AppWidgetProvider {
    static final String PREFS = "widget";
    static final String ACTION_REFRESH = "ch.kritzel.rust.WIDGET_REFRESH";
    private static final int ROWS = 6;

    @Override
    public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        for (int id : ids) {
            manager.updateAppWidget(id, build(context, manager.getAppWidgetOptions(id)));
        }
    }

    /** Resized: switch between the full list and the thin strip, and show as many rows as fit. */
    @Override
    public void onAppWidgetOptionsChanged(Context context, AppWidgetManager manager, int id, Bundle options) {
        manager.updateAppWidget(id, build(context, options));
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        // After an app update the widgets would keep showing the old views until the next update.
        if (ACTION_REFRESH.equals(intent.getAction()) || Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) {
            updateAll(context);
            return;
        }
        super.onReceive(context, intent);
    }

    /** Redraws all widget instances (also called by the activity on {@code onPause}). */
    static void updateAll(Context context) {
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        int[] ids = manager.getAppWidgetIds(new ComponentName(context, RecentWidgetProvider.class));
        for (int id : ids) {
            manager.updateAppWidget(id, build(context, manager.getAppWidgetOptions(id)));
        }
        QuickNoteWidgetProvider.updateAll(context);
    }

    /**
     * Accent color of the widgets: the fixed choice, or (option "Automatic") the system accent color / the main color of the wallpaper, made
     * bright and saturated enough to read on the dark background. Falls back to the default peach.
     */
    static int accent(Context context, SharedPreferences p) {
        int fixed = p.getInt("accent", 0xFFE8A87C);
        if (!p.getBoolean("accent_auto", false) || android.os.Build.VERSION.SDK_INT < 27) {
            return fixed;
        }
        // Android 12+: the same system accent (Material You, derived from the wallpaper) that other widgets use.
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            try {
                return 0xFF000000 | context.getColor(android.R.color.system_accent1_300);
            } catch (RuntimeException e) {
                // fall through to the wallpaper colors
            }
        }
        try {
            android.app.WallpaperColors colors = android.app.WallpaperManager.getInstance(context)
                    .getWallpaperColors(android.app.WallpaperManager.FLAG_SYSTEM);
            if (colors == null) {
                return fixed;
            }
            float[] hsv = new float[3];
            Color.colorToHSV(colors.getPrimaryColor().toArgb(), hsv);
            hsv[1] = Math.max(0.35f, Math.min(0.75f, hsv[1]));
            hsv[2] = Math.max(0.8f, Math.min(0.95f, hsv[2]));
            return Color.HSVToColor(hsv);
        } catch (RuntimeException e) {
            return fixed;
        }
    }

    /** "5 min", "2 h", "3 d": time since the notebook was last opened (empty if unknown). */
    private static String ago(long ms) {
        if (ms <= 0) {
            return "";
        }
        long minutes = Math.max(0, (System.currentTimeMillis() - ms) / 60000);
        if (minutes < 1) {
            return german() ? "jetzt" : "now";
        }
        if (minutes < 60) {
            return minutes + " min";
        }
        if (minutes < 60 * 24) {
            return (minutes / 60) + " h";
        }
        return (minutes / (60 * 24)) + " d";
    }

    /**
     * Folder color in the muted style of the home screen: less saturated, a bit darker, pulled slightly toward the
     * accent so that every color sits well on the warm brown. {@code rgb} is the folder color (0xRRGGBB), 0 or less =
     * unknown (then the accent).
     */
    private static int barColor(long rgb, int accent) {
        if (rgb <= 0) {
            return accent;
        }
        float[] hsv = new float[3];
        Color.colorToHSV(0xFF000000 | (int) rgb, hsv);
        // Like the home screen: dark and earthy (olive, brick red, brown), never bright.
        hsv[1] = Math.min(0.7f, hsv[1] * 0.8f);
        hsv[2] = 0.5f + 0.12f * hsv[2];
        int muted = Color.HSVToColor(hsv);
        return Color.rgb(
                (int) (Color.red(muted) * 0.85f + Color.red(accent) * 0.15f),
                (int) (Color.green(muted) * 0.85f + Color.green(accent) * 0.15f),
                (int) (Color.blue(muted) * 0.85f + Color.blue(accent) * 0.15f));
    }

    private static boolean german() {
        return Locale.getDefault().getLanguage().equals("de");
    }

    private static int res(Context c, String name, String type) {
        return c.getResources().getIdentifier(name, type, c.getPackageName());
    }

    private static JSONArray load(Context context) {
        File file = new File(context.getFilesDir(), "kritzel-desktop/widget_recent.json");
        if (!file.isFile()) {
            return new JSONArray();
        }
        try (BufferedReader in = new BufferedReader(new InputStreamReader(new FileInputStream(file), "UTF-8"))) {
            StringBuilder sb = new StringBuilder();
            String line;
            while ((line = in.readLine()) != null) {
                sb.append(line);
            }
            return new JSONArray(sb.toString());
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    static PendingIntent open(Context context, int code, String extra, String value) {
        Intent intent = new Intent(context, KritzelActivity.class);
        intent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        intent.setData(Uri.parse("kritzel://widget/" + extra + "/" + value));
        intent.putExtra(extra, value);
        return PendingIntent.getActivity(context, code, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    /** Horizontal variant: title, then the notebooks from left to right, then "+". */
    private static RemoteViews buildStrip(Context context, int widthDp) {
        SharedPreferences p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        int accent = accent(context, p);
        String bg = p.getString("bg", "clear");
        boolean plus = p.getBoolean("plus", true);
        boolean light = bg.equals("light");
        int textMain = light ? 0xFF2A1F18 : 0xFFF2E8DC;
        int textMuted = light ? 0xFF7A6A5C : 0xFFA89684;
        // As many notebooks as fit next to the title and the button (about 150 dp each), at most the setting.
        int chips = widthDp <= 0 ? 3 : Math.max(1, Math.min(5, (widthDp - 110) / 150));
        chips = Math.min(chips, Math.max(1, p.getInt("count", 4)));
        boolean narrow = widthDp > 0 && widthDp < 170;

        RemoteViews v = new RemoteViews(context.getPackageName(), res(context, "widget_strip", "layout"));
        v.setInt(res(context, "s_root", "id"), "setBackgroundResource", res(context, "widget_bg_" + bg, "drawable"));
        v.setInt(res(context, "s_line_a", "id"), "setColorFilter", accent);
        v.setInt(res(context, "s_line_b", "id"), "setColorFilter", accent);
        v.setTextColor(res(context, "s_title", "id"), textMain);
        v.setTextViewText(res(context, "s_title", "id"), german() ? "Zuletzt" : "Recent");
        v.setViewVisibility(res(context, "s_title", "id"), narrow ? 8 : 0);
        v.setInt(res(context, "s_plus_bg", "id"), "setColorFilter", accent);
        v.setInt(res(context, "s_plus", "id"), "setColorFilter", light ? 0xFF2A1F18 : 0xFFF6EDE2);
        v.setViewVisibility(res(context, "s_plus_box", "id"), plus ? 0 : 8);
        v.setOnClickPendingIntent(res(context, "s_plus_box", "id"), open(context, 1, "new_notebook", "1"));
        v.setOnClickPendingIntent(res(context, "s_title", "id"), open(context, 3, "show_library", "1"));

        JSONArray items = load(context);
        for (int i = 0; i < 5; i++) {
            int chip = res(context, "s_chip" + i, "id");
            if (i >= chips || i >= items.length()) {
                v.setViewVisibility(chip, 8);
                continue;
            }
            JSONObject item = items.optJSONObject(i);
            String id = item == null ? "" : item.optString("id");
            String title = item == null ? "" : item.optString("title");
            String folder = item == null ? "" : item.optString("folder");
            v.setViewVisibility(chip, 0);
            v.setTextViewText(res(context, "s_t" + i, "id"), title.isEmpty() ? "–" : title);
            v.setTextViewText(res(context, "s_f" + i, "id"), folder.isEmpty() ? (german() ? "Ohne Ordner" : "No folder") : folder);
            v.setViewVisibility(res(context, "s_f" + i, "id"), narrow ? 8 : 0);
            v.setTextColor(res(context, "s_t" + i, "id"), textMain);
            v.setTextColor(res(context, "s_f" + i, "id"), textMuted);
            v.setInt(res(context, "s_bar" + i, "id"), "setColorFilter", barColor(item == null ? 0 : item.optLong("color"), accent));
            v.setOnClickPendingIntent(chip, open(context, 200 + i, "notebook_id", id));
        }
        return v;
    }

    static RemoteViews build(Context context, Bundle options) {
        if (context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("layout", "row").equals("row")) {
            return buildStrip(context, options == null ? 0 : options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0));
        }
        int heightDp = options == null ? 0 : options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 0);
        // Thin widget: compact header (no subtitle, no line), so more rows fit. Always a vertical list.
        int widthDp = options == null ? 0 : options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0);
        boolean narrow = widthDp > 0 && widthDp < 170;
        boolean compact = (heightDp > 0 && heightDp < 120) || narrow;
        int header = compact ? 52 : 92;
        int fit = heightDp <= 0 ? ROWS : Math.max(1, (heightDp - header) / 44);
        SharedPreferences p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        int accent = accent(context, p);
        String bg = p.getString("bg", "clear");
        int count = Math.max(1, Math.min(Math.min(ROWS, fit), p.getInt("count", 4)));
        boolean plus = p.getBoolean("plus", true);
        boolean light = bg.equals("light");
        int textMain = light ? 0xFF2A1F18 : 0xFFF2E8DC;
        int textMuted = light ? 0xFF7A6A5C : 0xFFA89684;
        int onAccent = 0xFF2A1F18;

        RemoteViews v = new RemoteViews(context.getPackageName(), res(context, "widget_recent", "layout"));
        v.setInt(res(context, "w_root", "id"), "setBackgroundResource", res(context, "widget_bg_" + bg, "drawable"));
        v.setViewVisibility(res(context, "w_sub", "id"), compact ? 8 : 0);
        v.setViewVisibility(res(context, "w_line_box", "id"), compact ? 8 : 0);
        v.setTextColor(res(context, "w_title", "id"), textMain);
        v.setTextColor(res(context, "w_sub", "id"), textMuted);
        v.setTextColor(res(context, "w_empty", "id"), textMuted);
        v.setInt(res(context, "w_line_a", "id"), "setColorFilter", accent);
        v.setInt(res(context, "w_line_b", "id"), "setColorFilter", accent);
        v.setTextViewText(res(context, "w_title", "id"), german() ? "Zuletzt geöffnet" : "Recently opened");
        v.setTextViewText(res(context, "w_empty", "id"),
                german() ? "Noch keine Notizbücher geöffnet." : "No notebooks opened yet.");

        // Buttons: round "+" in the accent color, round refresh on a faint accent background.
        v.setInt(res(context, "w_plus_bg", "id"), "setColorFilter", accent);
        v.setInt(res(context, "w_plus", "id"), "setColorFilter", light ? onAccent : 0xFFF6EDE2);
        v.setInt(res(context, "w_refresh_bg", "id"), "setColorFilter", accent);
        v.setTextColor(res(context, "w_refresh", "id"), accent);
        v.setViewVisibility(res(context, "w_plus_box", "id"), plus ? 0 : 8);
        // Narrow: no refresh button (the list updates when the app is left anyway), and the folder line goes too.
        v.setViewVisibility(res(context, "w_refresh_box", "id"), narrow ? 8 : 0);
        v.setOnClickPendingIntent(res(context, "w_plus_box", "id"), open(context, 1, "new_notebook", "1"));
        Intent refresh = new Intent(context, RecentWidgetProvider.class).setAction(ACTION_REFRESH);
        v.setOnClickPendingIntent(res(context, "w_refresh_box", "id"), PendingIntent.getBroadcast(context, 2, refresh,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT));
        v.setOnClickPendingIntent(res(context, "w_title", "id"), open(context, 3, "show_library", "1"));

        JSONArray items = load(context);
        int shown = Math.min(count, items.length());
        v.setTextViewText(res(context, "w_sub", "id"), german()
                ? items.length() + " Notizbücher" : items.length() + " notebooks");
        v.setViewVisibility(res(context, "w_empty", "id"), items.length() == 0 ? 0 : 8);
        for (int i = 0; i < ROWS; i++) {
            int row = res(context, "w_row" + i, "id");
            if (i >= shown) {
                v.setViewVisibility(row, 8);
                continue;
            }
            JSONObject item = items.optJSONObject(i);
            String id = item == null ? "" : item.optString("id");
            String title = item == null ? "" : item.optString("title");
            String folder = item == null ? "" : item.optString("folder");
            v.setViewVisibility(row, 0);
            v.setTextViewText(res(context, "w_t" + i, "id"), title.isEmpty() ? "–" : title);
            v.setTextViewText(res(context, "w_f" + i, "id"), folder.isEmpty() ? (german() ? "Ohne Ordner" : "No folder") : folder);
            v.setViewVisibility(res(context, "w_f" + i, "id"), narrow ? 8 : 0);
            v.setTextColor(res(context, "w_t" + i, "id"), textMain);
            v.setTextColor(res(context, "w_f" + i, "id"), textMuted);
            v.setInt(res(context, "w_bar" + i, "id"), "setColorFilter", barColor(item == null ? 0 : item.optLong("color"), accent));
            v.setTextViewText(res(context, "w_r" + i, "id"), ago(item == null ? 0 : item.optLong("ms")));
            v.setTextColor(res(context, "w_r" + i, "id"), accent);
            v.setViewVisibility(res(context, "w_r" + i, "id"), narrow ? 8 : 0);
            v.setOnClickPendingIntent(row, open(context, 100 + i, "notebook_id", id));
        }
        return v;
    }
}
