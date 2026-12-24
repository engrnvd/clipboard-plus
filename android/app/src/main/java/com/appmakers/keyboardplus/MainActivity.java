package com.appmakers.keyboardplus;

import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Bundle;
import android.provider.Settings;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Setting the keyboard up: three steps, ticked off as they are done. */
public final class MainActivity extends Screen {
    private static final int DONE = 0xff16a34a;

    private Palette palette;
    private Step turnOn, switchTo, pair;

    /** A card with a numbered circle that becomes a tick. */
    private final class Step {
        private final String number, waiting, done;
        private final TextView badge, detail;
        private final ImageView tick = new ImageView(MainActivity.this);

        Step(LinearLayout column, String number, String title, String waiting, String done,
                View.OnClickListener click) {
            this.number = number;
            this.waiting = waiting;
            this.done = done;

            LinearLayout card = new LinearLayout(MainActivity.this);
            card.setGravity(Gravity.CENTER_VERTICAL);
            card.setPadding(dp(14), dp(14), dp(14), dp(14));
            card.setBackground(new RippleDrawable(ColorStateList.valueOf(palette.pressed),
                    rounded(palette.key, 16), null));
            card.setOnClickListener(click);

            badge = new TextView(MainActivity.this);
            badge.setGravity(Gravity.CENTER);
            badge.setTextSize(15);
            badge.setTextColor(palette.onAccent);
            tick.setImageResource(R.drawable.ic_check);
            tick.setScaleType(ImageView.ScaleType.CENTER);
            FrameLayout circle = new FrameLayout(MainActivity.this);
            circle.addView(badge);
            circle.addView(tick);
            card.addView(circle, dp(32), dp(32));

            LinearLayout words = new LinearLayout(MainActivity.this);
            words.setOrientation(LinearLayout.VERTICAL);
            words.setPadding(dp(14), 0, dp(8), 0);
            TextView heading = new TextView(MainActivity.this);
            heading.setText(title);
            heading.setTextSize(16);
            heading.setTextColor(palette.ink);
            detail = new TextView(MainActivity.this);
            detail.setTextSize(13);
            words.addView(heading);
            words.addView(detail);
            card.addView(words, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));

            TextView arrow = new TextView(MainActivity.this);
            arrow.setText("›");
            arrow.setTextSize(24);
            arrow.setTextColor(palette.muted);
            card.addView(arrow);

            LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            place.topMargin = dp(10);
            column.addView(card, place);
        }

        void show(boolean finished) {
            badge.setText(finished ? "" : number);
            badge.setBackground(rounded(finished ? DONE : palette.accent, 16));
            tick.setVisibility(finished ? View.VISIBLE : View.GONE);
            detail.setText(finished ? done : waiting);
            detail.setTextColor(finished ? DONE : palette.muted);
        }
    }

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        palette = Palette.of(this);
        LinearLayout column = column();
        label(column, "Set up", 24);
        turnOn = new Step(column, "1", "Turn on Keyboard Plus", "Allow it in Android's settings", "Turned on",
                v -> startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)));
        switchTo = new Step(column, "2", "Switch to Keyboard Plus", "Make it the keyboard you type with",
                "In use", v -> getSystemService(InputMethodManager.class).showInputMethodPicker());
        pair = new Step(column, "3", "Scan QR Code to sync clipboards", "Optional",
                "Paired with your PC", v -> startActivity(new Intent(this, ScanActivity.class)));

        EditText test = new EditText(this);
        test.setHint("Type here to try it");
        test.setTextSize(16);
        test.setTextColor(palette.ink);
        test.setHintTextColor(palette.muted);
        test.setBackground(rounded(palette.key, 16));
        test.setPadding(dp(16), dp(16), dp(16), dp(16));
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        place.topMargin = dp(24);
        column.addView(test, place);
    }

    private GradientDrawable rounded(int color, int radius) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(radius));
        return shape;
    }

    /** The keyboard picker is a dialog that reports nothing, so look again and again. */
    private final Runnable watch = new Runnable() {
        @Override
        public void run() {
            boolean enabled = false;
            for (InputMethodInfo method : getSystemService(InputMethodManager.class).getEnabledInputMethodList()) {
                enabled |= method.getPackageName().equals(getPackageName());
            }
            String current = Settings.Secure.getString(getContentResolver(),
                    Settings.Secure.DEFAULT_INPUT_METHOD);
            turnOn.show(enabled);
            switchTo.show(current != null && current.startsWith(getPackageName() + "/"));
            pair.show(Sync.get(MainActivity.this).isPaired());
            getWindow().getDecorView().postDelayed(this, 500);
        }
    };

    @Override
    protected void onResume() {
        super.onResume();
        watch.run();
    }

    @Override
    protected void onPause() {
        getWindow().getDecorView().removeCallbacks(watch);
        super.onPause();
    }
}
