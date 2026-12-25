package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.res.Configuration;

/** Colours that follow the system's light or dark mode. */
final class Palette {
    /** The green of both apps' icons, the only accent in either mode. */
    static final int GREEN = 0xff16a34a;

    final int background, key, special, pressed, ink, muted, accent, onAccent;

    final boolean dark;

    private Palette(boolean dark, int background, int key, int special, int pressed, int ink, int muted, int accent, int onAccent) {
        this.dark = dark;
        this.background = background;
        this.key = key;
        this.special = special;
        this.pressed = pressed;
        this.ink = ink;
        this.muted = muted;
        this.accent = accent;
        this.onAccent = onAccent;
    }

    static Palette of(Context context) {
        int mode = context.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK;
        return mode == Configuration.UI_MODE_NIGHT_YES
                ? new Palette(true, 0xff151515, 0xff2b2b2b, 0xff222222, 0xff4a4a4a, 0xffffffff, 0xff9a9a9a,
                        GREEN, 0xffffffff)
                : new Palette(false, 0xffeceef1, 0xffffffff, 0xffd8dbe0, 0xffc2c6cd, 0xff17181a, 0xff6c7077,
                        GREEN, 0xffffffff);
    }
}
