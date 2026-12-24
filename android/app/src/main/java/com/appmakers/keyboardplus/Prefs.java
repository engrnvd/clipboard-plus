package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.SharedPreferences;

/** Every setting and its default. */
public final class Prefs {
    public static final String AUTOCORRECT = "autocorrect";
    public static final String UNDO_AUTOCORRECT = "undo_autocorrect";
    public static final String QUICK_PREDICTION = "quick_prediction";
    public static final String QUICK_PERIOD = "quick_period";
    public static final String AUTO_CAPITALIZE = "auto_capitalize";
    public static final String AUTO_SPACE = "auto_space";
    public static final String CURSOR_CONTROL = "cursor_control";
    public static final String HEIGHT = "height_percent";
    public static final String NUMBER_ROW = "number_row";
    public static final String HINTS = "long_press_symbols";
    public static final String ACCENTS = "accents";
    public static final String ARROWS = "arrow_keys";
    public static final String POPUPS = "key_popups";
    public static final String LARGE_TEXT = "large_text";
    public static final String LONG_PRESS = "long_press_ms";
    public static final String EMOJI_PREDICTIONS = "emoji_predictions";
    public static final String EMOJI_KEY = "emoji_key";
    public static final String LANGUAGES = "languages";
    public static final String LANGUAGE = "language";
    public static final String RECENT_EMOJI = "recent_emoji";
    public static final String PAIRING = "pairing";

    private Prefs() {}

    public static SharedPreferences get(Context context) {
        return context.getSharedPreferences("settings", Context.MODE_PRIVATE);
    }

    public static boolean is(SharedPreferences p, String key) {
        boolean off = key.equals(AUTOCORRECT) || key.equals(QUICK_PREDICTION);
        return p.getBoolean(key, !off);
    }

    public static int number(SharedPreferences p, String key) {
        return p.getInt(key, key.equals(HEIGHT) ? 100 : 300);
    }

    public static String[] languages(SharedPreferences p) {
        return p.getString(LANGUAGES, "en,ur").split(",");
    }
}
