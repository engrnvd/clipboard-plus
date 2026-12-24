package com.appmakers.keyboardplus;

import android.content.Intent;
import android.content.SharedPreferences;
import android.os.Bundle;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.widget.CheckBox;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import com.appmakers.keyboardplus.core.UserWords;
import java.io.File;
import java.util.HashMap;
import java.util.Map;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.IntFunction;

public final class SettingsActivity extends Screen {
    private SharedPreferences prefs;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        prefs = Prefs.get(this);
        String page = getIntent().getStringExtra("page");
        LinearLayout column = column();
        getActionBar().setDisplayHomeAsUpEnabled(true);
        if (page == null) {
            setTitle("Keyboard Plus settings");
            entry(column, R.drawable.ic_language, "Languages");
            entry(column, R.drawable.ic_typing, "Typing");
            entry(column, R.drawable.ic_emoji, "Emoji");
            entry(column, R.drawable.ic_keyboard, "Layout & keys");
            return;
        }
        setTitle(page);
        switch (page) {
            case "Languages": languages(column); break;
            case "Typing": typing(column); break;
            case "Emoji": emoji(column); break;
            default: layout(column); break;
        }
    }

    /** A row of the first page: an icon and the name of the page it opens. */
    private void entry(LinearLayout column, int icon, String name) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        TypedValue ripple = new TypedValue();
        getTheme().resolveAttribute(android.R.attr.selectableItemBackground, ripple, true);
        row.setBackgroundResource(ripple.resourceId);
        TextView text = new TextView(this);
        text.setText(name);
        text.setTextSize(18);
        readable(text);
        ImageView image = new ImageView(this);
        image.setImageResource(icon);
        image.setImageTintList(text.getTextColors());
        row.addView(image, dp(28), dp(28));
        text.setPadding(dp(28), 0, 0, 0);
        row.addView(text);
        row.setOnClickListener(
                v -> startActivity(new Intent(this, SettingsActivity.class).putExtra("page", name)));
        column.addView(row, ViewGroup.LayoutParams.MATCH_PARENT, dp(64));
    }

    @Override
    public boolean onOptionsItemSelected(MenuItem item) {
        if (item.getItemId() != android.R.id.home) return super.onOptionsItemSelected(item);
        finish();
        return true;
    }

    private final Map<Switch, View> titles = new HashMap<>();

    private Switch toggle(LinearLayout column, String key, String title, String summary) {
        LinearLayout row = new LinearLayout(this);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(10), 0, dp(10));
        LinearLayout text = new LinearLayout(this);
        text.setOrientation(LinearLayout.VERTICAL);
        TextView heading = new TextView(this);
        heading.setText(title);
        heading.setTextSize(17);
        readable(heading);
        TextView detail = new TextView(this);
        detail.setText(summary);
        detail.setTextSize(13);
        readable(detail);
        detail.setAlpha(0.7f);
        text.addView(heading);
        text.addView(detail);
        row.addView(text, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        Switch control = new Switch(this);
        control.setChecked(Prefs.is(prefs, key));
        control.setOnCheckedChangeListener((view, on) -> prefs.edit().putBoolean(key, on).apply());
        row.addView(control);
        row.setOnClickListener(v -> {
            if (control.isEnabled()) control.toggle();
        });
        column.addView(row);
        titles.put(control, text);
        return control;
    }

    private void enable(Switch control, boolean on) {
        control.setEnabled(on);
        titles.get(control).setAlpha(on ? 1 : 0.4f);
    }

    private void typing(LinearLayout column) {
        Switch correct = toggle(column, Prefs.AUTOCORRECT, "Autocorrect",
                "Fix a misspelt word when you finish it");
        Switch undo = toggle(column, Prefs.UNDO_AUTOCORRECT, "Undo autocorrect on backspace",
                "Backspacing after an autocorrection returns the original text");
        Switch quick = toggle(column, Prefs.QUICK_PREDICTION, "Quick prediction insert",
                "The space bar inserts the middle prediction, even before you start the next word");
        enable(undo, correct.isChecked());
        enable(quick, correct.isChecked());
        correct.setOnCheckedChangeListener((view, on) -> {
            prefs.edit().putBoolean(Prefs.AUTOCORRECT, on).apply();
            enable(undo, on);
            enable(quick, on);
        });
        toggle(column, Prefs.QUICK_PERIOD, "Quick period", "Double tapping the space bar inserts a period");
        toggle(column, Prefs.AUTO_CAPITALIZE, "Auto capitalize", "Capitalize after punctuation");
        toggle(column, Prefs.AUTO_SPACE, "Auto space", "Insert spaces with punctuation");
        toggle(column, Prefs.CURSOR_CONTROL, "Cursor control", "Hold the space bar and drag to move the cursor");
        button(column, "Forget learned words", v -> {
            new UserWords(new File(getFilesDir(), "learned.tsv")).clear();
            Toast.makeText(this, "Forgotten after the keyboard restarts", Toast.LENGTH_SHORT).show();
        });
    }

    private void emoji(LinearLayout column) {
        toggle(column, Prefs.EMOJI_PREDICTIONS, "Emoji predictions", "Suggest emoji on the prediction bar");
        toggle(column, Prefs.EMOJI_KEY, "Dedicated emoji key", "A key that types : and lists emoji to pick from");
    }

    private void slider(LinearLayout column, String key, String title, int from, int to, IntFunction<String> show) {
        TextView heading = label(column, "", 17);
        SeekBar bar = new SeekBar(this);
        bar.setMax(to - from);
        bar.setProgress(Prefs.number(prefs, key) - from);
        heading.setText(title + ": " + show.apply(Prefs.number(prefs, key)));
        bar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar seek, int progress, boolean fromUser) {
                prefs.edit().putInt(key, from + progress).apply();
                heading.setText(title + ": " + show.apply(from + progress));
            }

            @Override
            public void onStartTrackingTouch(SeekBar seek) {}

            @Override
            public void onStopTrackingTouch(SeekBar seek) {}
        });
        column.addView(bar, ViewGroup.LayoutParams.MATCH_PARENT, dp(44));
    }

    private void layout(LinearLayout column) {
        slider(column, Prefs.HEIGHT, "Keyboard size", 80, 130, v -> v + "%");
        toggle(column, Prefs.NUMBER_ROW, "Number row", "Always show numbers at the top of the keyboard");
        toggle(column, Prefs.HINTS, "Long-press symbols", "Show the long-press symbols on the keys");
        toggle(column, Prefs.ACCENTS, "Accented characters", "Long-press to see all available accents");
        toggle(column, Prefs.ARROWS, "Arrow keys", "Show arrow keys on the keyboard");
        toggle(column, Prefs.POPUPS, "Key pop-ups", "Show pop-ups when tapping keys");
        toggle(column, Prefs.LARGE_TEXT, "Large key text", "Show larger text on the keys");
        slider(column, Prefs.LONG_PRESS, "Long-press duration", 150, 600, v -> v + " ms");
    }

    private void languages(LinearLayout column) {
        label(column, "Swipe the space bar to switch between the languages you tick.", 14);
        List<String> enabled = new ArrayList<>(Arrays.asList(Prefs.languages(prefs)));
        for (Language language : Language.ALL) {
            CheckBox box = new CheckBox(this);
            box.setText(language.name);
            box.setTextSize(17);
            box.setMinHeight(dp(48));
            box.setChecked(enabled.contains(language.code));
            box.setOnCheckedChangeListener((view, on) -> {
                if (on) enabled.add(language.code);
                else if (enabled.size() > 1) enabled.remove(language.code);
                else view.setChecked(true); // A keyboard needs one language.
                prefs.edit().putString(Prefs.LANGUAGES, String.join(",", enabled)).apply();
            });
            column.addView(box);
        }
    }
}
