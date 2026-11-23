package ch.kritzel.rust;

import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.widget.RemoteViews;

import java.util.Locale;

/**
 * Widget "Schnelle Notiz": one tap opens a new empty quick note. No domain logic: it only starts
 * {@link KritzelActivity} with the request "quick_note"; Rust creates the note. Look (accent, background) comes from the
 * settings of the notebook widget.
 */
public class QuickNoteWidgetProvider extends AppWidgetProvider {
    @Override
    public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        for (int id : ids) {
            manager.updateAppWidget(id, build(context, manager.getAppWidgetOptions(id)));
        }
    }

    @Override
    public void onAppWidgetOptionsChanged(Context context, AppWidgetManager manager, int id, Bundle options) {
        manager.updateAppWidget(id, build(context, options));
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        if (Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) {
            updateAll(context);
            return;
        }
        super.onReceive(context, intent);
    }

    static void updateAll(Context context) {
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        int[] ids = manager.getAppWidgetIds(new ComponentName(context, QuickNoteWidgetProvider.class));
        for (int id : ids) {
            manager.updateAppWidget(id, build(context, manager.getAppWidgetOptions(id)));
        }
    }

    private static int id(Context c, String name) {
        return c.getResources().getIdentifier(name, "id", c.getPackageName());
    }

    static RemoteViews build(Context context, Bundle options) {
        SharedPreferences p = context.getSharedPreferences(RecentWidgetProvider.PREFS, Context.MODE_PRIVATE);
        int accent = RecentWidgetProvider.accent(context, p);
        String bg = p.getString("bg", "clear");
        boolean light = bg.equals("light");
        boolean de = Locale.getDefault().getLanguage().equals("de");
        int heightDp = options == null ? 0 : options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 0);
        int widthDp = options == null ? 0 : options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 0);
        boolean small = (heightDp > 0 && heightDp < 90) || (widthDp > 0 && widthDp < 170);

        RemoteViews v = new RemoteViews(context.getPackageName(),
                context.getResources().getIdentifier("widget_quick", "layout", context.getPackageName()));
        v.setInt(id(context, "q_root"), "setBackgroundResource",
                context.getResources().getIdentifier("widget_bg_" + bg, "drawable", context.getPackageName()));
        v.setTextColor(id(context, "q_title"), light ? 0xFF2A1F18 : 0xFFF2E8DC);
        v.setTextColor(id(context, "q_sub"), light ? 0xFF7A6A5C : 0xFFA89684);
        v.setTextViewText(id(context, "q_title"), de ? "Schnelle Notiz" : "Quick note");
        v.setTextViewText(id(context, "q_sub"), de ? "Tippen und losschreiben" : "Tap and start writing");
        v.setViewVisibility(id(context, "q_sub"), small ? 8 : 0);
        v.setInt(id(context, "q_btn_bg"), "setColorFilter", accent);
        v.setInt(id(context, "q_btn_plus"), "setColorFilter", light ? 0xFF2A1F18 : 0xFFF6EDE2);
        v.setInt(id(context, "q_line_a"), "setColorFilter", accent);
        v.setInt(id(context, "q_line_b"), "setColorFilter", accent);
        // The whole widget is the button.
        v.setOnClickPendingIntent(id(context, "q_root"), RecentWidgetProvider.open(context, 4, "quick_note", "1"));
        return v;
    }
}
