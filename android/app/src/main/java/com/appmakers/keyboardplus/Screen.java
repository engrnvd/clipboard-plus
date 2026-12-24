package com.appmakers.keyboardplus;

import android.app.Activity;
import android.content.res.TypedArray;
import android.os.Build;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

/** The little layout helpers the app's screens share. */
abstract class Screen extends Activity {
    int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    /** Sets up a scrolling column and returns it. */
    LinearLayout column() {
        LinearLayout column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setPadding(dp(20), dp(8), dp(20), dp(24));
        ScrollView scroll = new ScrollView(this);
        scroll.addView(column);
        // Android 15 draws under the system bars and the keyboard unless told
        // otherwise. The space goes around the scroll view, not inside it: only
        // a change of its size makes it scroll to the field being typed in.
        FrameLayout frame = new FrameLayout(this);
        frame.addView(scroll);
        frame.setOnApplyWindowInsetsListener((view, insets) -> {
            if (Build.VERSION.SDK_INT >= 35) {
                // The top inset already allows for the action bar.
                android.graphics.Insets bars = insets.getInsets(WindowInsets.Type.systemBars()
                        | WindowInsets.Type.ime());
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom);
            }
            return insets;
        });
        setContentView(frame);
        return column;
    }

    TextView label(LinearLayout into, String text, int size) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(size);
        readable(view);
        view.setPadding(0, dp(12), 0, dp(4));
        into.addView(view);
        return view;
    }

    /** The theme's main text colour; plain TextViews default to a faint one. */
    void readable(TextView view) {
        TypedArray colors = obtainStyledAttributes(new int[] {android.R.attr.textColorPrimary});
        view.setTextColor(colors.getColorStateList(0));
        colors.recycle();
    }

    Button button(LinearLayout into, String text, View.OnClickListener click) {
        Button button = new Button(this);
        button.setText(text);
        button.setAllCaps(false);
        button.setOnClickListener(click);
        into.addView(button, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        return button;
    }
}
