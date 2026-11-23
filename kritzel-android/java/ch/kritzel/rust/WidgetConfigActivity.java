package ch.kritzel.rust;

import android.app.Activity;
import android.appwidget.AppWidgetManager;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.RadioGroup;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.Locale;

/**
 * Design of the home screen widget: accent color, background, number of entries, "+" button.
 * Opens when the widget is placed (and on "reconfigure"). Values live in the "widget" preferences.
 */
public class WidgetConfigActivity extends Activity {
    private static final String[] ACCENT_NAMES_DE = {"Kupfer", "Pfirsich", "Sand", "Grau"};
    private static final String[] ACCENT_NAMES_EN = {"Copper", "Peach", "Sand", "Grey"};
    private static final int[] ACCENTS = {0xFFD98A5B, 0xFFE8A87C, 0xFFD9C3A0, 0xFFA9A29B};
    private static final String[] BG_KEYS = {"clear", "brown", "dark", "light"};
    private static final String[] BG_NAMES_DE = {"Transparent", "Braun-Verlauf", "Dunkel", "Hell"};
    private static final String[] BG_NAMES_EN = {"Transparent", "Brown gradient", "Dark", "Light"};

    private int widgetId = AppWidgetManager.INVALID_APPWIDGET_ID;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setResult(RESULT_CANCELED);
        Bundle extras = getIntent().getExtras();
        if (extras != null) {
            widgetId = extras.getInt(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID);
        }
        final boolean de = Locale.getDefault().getLanguage().equals("de");
        final SharedPreferences prefs = getSharedPreferences(RecentWidgetProvider.PREFS, MODE_PRIVATE);

        int pad = (int) (20 * getResources().getDisplayMetrics().density);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setPadding(pad, pad, pad, pad);

        root.addView(label(de ? "Anordnung" : "Layout"));
        final RadioGroup layout = new RadioGroup(this);
        RadioButton row = new RadioButton(this);
        row.setId(400);
        row.setText(de ? "Waagrecht (von links nach rechts)" : "Horizontal (left to right)");
        layout.addView(row);
        RadioButton list = new RadioButton(this);
        list.setId(401);
        list.setText(de ? "Liste (untereinander)" : "List (top to bottom)");
        layout.addView(list);
        layout.check(prefs.getString("layout", "row").equals("row") ? 400 : 401);
        root.addView(layout);

        root.addView(label(de ? "Akzentfarbe" : "Accent color"));
        final RadioGroup accent = new RadioGroup(this);
        int currentAccent = prefs.getInt("accent", ACCENTS[1]);
        for (int i = 0; i < ACCENTS.length; i++) {
            RadioButton b = new RadioButton(this);
            b.setId(100 + i);
            b.setText(de ? ACCENT_NAMES_DE[i] : ACCENT_NAMES_EN[i]);
            b.setTextColor(ACCENTS[i]);
            accent.addView(b);
            if (ACCENTS[i] == currentAccent) {
                accent.check(100 + i);
            }
        }
        RadioButton auto = new RadioButton(this);
        auto.setId(104);
        auto.setText(de ? "Automatisch (Hintergrundbild)" : "Automatic (wallpaper)");
        accent.addView(auto);
        if (prefs.getBoolean("accent_auto", false)) {
            accent.check(104);
        }
        if (accent.getCheckedRadioButtonId() == -1) {
            accent.check(101);
        }
        root.addView(accent);

        root.addView(label(de ? "Hintergrund" : "Background"));
        final RadioGroup bg = new RadioGroup(this);
        String currentBg = prefs.getString("bg", "clear");
        for (int i = 0; i < BG_KEYS.length; i++) {
            RadioButton b = new RadioButton(this);
            b.setId(200 + i);
            b.setText(de ? BG_NAMES_DE[i] : BG_NAMES_EN[i]);
            bg.addView(b);
            if (BG_KEYS[i].equals(currentBg)) {
                bg.check(200 + i);
            }
        }
        if (bg.getCheckedRadioButtonId() == -1) {
            bg.check(200);
        }
        root.addView(bg);

        root.addView(label(de ? "Anzahl Notizbücher" : "Number of notebooks"));
        final RadioGroup count = new RadioGroup(this);
        count.setOrientation(RadioGroup.HORIZONTAL);
        int currentCount = prefs.getInt("count", 4);
        for (int n = 3; n <= 6; n++) {
            RadioButton b = new RadioButton(this);
            b.setId(300 + n);
            b.setText(String.valueOf(n));
            count.addView(b);
            if (n == currentCount) {
                count.check(300 + n);
            }
        }
        if (count.getCheckedRadioButtonId() == -1) {
            count.check(304);
        }
        root.addView(count);

        final CheckBox plus = new CheckBox(this);
        plus.setText(de ? "„+“-Knopf (neues Notizbuch)" : "“+” button (new notebook)");
        plus.setChecked(prefs.getBoolean("plus", true));
        root.addView(plus);

        Button save = new Button(this);
        save.setText(de ? "Speichern" : "Save");
        save.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View view) {
                int a = accent.getCheckedRadioButtonId() - 100;
                int b = bg.getCheckedRadioButtonId() - 200;
                int n = count.getCheckedRadioButtonId() - 300;
                prefs.edit()
                        .putBoolean("accent_auto", a == 4)
                        .putInt("accent", a == 4 ? prefs.getInt("accent", ACCENTS[1])
                                : ACCENTS[Math.max(0, Math.min(ACCENTS.length - 1, a))])
                        .putString("bg", BG_KEYS[Math.max(0, Math.min(BG_KEYS.length - 1, b))])
                        .putInt("count", Math.max(3, Math.min(6, n)))
                        .putBoolean("plus", plus.isChecked())
                        .putString("layout", layout.getCheckedRadioButtonId() == 401 ? "list" : "row")
                        .apply();
                RecentWidgetProvider.updateAll(WidgetConfigActivity.this);
                Intent result = new Intent();
                result.putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId);
                setResult(RESULT_OK, result);
                finish();
            }
        });
        root.addView(save);

        ScrollView scroll = new ScrollView(this);
        scroll.addView(root);
        setContentView(scroll);
    }

    private TextView label(String text) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextSize(16);
        t.setTextColor(Color.GRAY);
        t.setPadding(0, (int) (14 * getResources().getDisplayMetrics().density), 0, 0);
        return t;
    }
}
