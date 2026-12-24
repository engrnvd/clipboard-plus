package com.appmakers.keyboardplus;

import android.content.Intent;
import android.os.Bundle;
import android.provider.Settings;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.LinearLayout;

/** Setting the keyboard up. */
public final class MainActivity extends Screen {
    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        LinearLayout column = column();
        label(column, "Set up", 20);
        button(column, "1. Turn on Keyboard Plus",
                v -> startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)));
        button(column, "2. Switch to Keyboard Plus",
                v -> getSystemService(InputMethodManager.class).showInputMethodPicker());

        button(column, "3. Scan QR Code to sync clipboards (optional)",
                v -> startActivity(new Intent(this, ScanActivity.class)));

        EditText test = new EditText(this);
        test.setHint("Type here to try it");
        column.addView(test, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }
}
