package com.appmakers.keyboardplus;

import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.provider.Settings;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.Toast;
import android.widget.TextView;

/** Setting the keyboard up and pairing it with a PC. */
public final class MainActivity extends Screen {
    private TextView status;
    private Button unpair;
    private Button syncAll;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        LinearLayout column = column();
        label(column, "Set up", 20);
        button(column, "1. Turn on Keyboard Plus",
                v -> startActivity(new Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)));
        button(column, "2. Switch to Keyboard Plus",
                v -> getSystemService(InputMethodManager.class).showInputMethodPicker());

        label(column, "Clipboard sync", 20);
        status = label(column, "", 16);
        label(column, "On your PC open Clipboard Plus, go to the Sync tab and scan the code. "
                + "Both must be on the same network. Sync works while Keyboard Plus is your selected keyboard.", 14);
        button(column, "3. Scan the PC's code", v -> startActivity(new Intent(this, ScanActivity.class)));
        syncAll = button(column, "Sync all entries", v -> {
            String result = Sync.get(this).syncAll() ? "Syncing all entries" : "Not connected to the PC";
            Toast.makeText(this, result, Toast.LENGTH_SHORT).show();
        });
        unpair = button(column, "Unpair", v -> new AlertDialog.Builder(this)
                .setMessage("Stop syncing with this PC?")
                .setPositiveButton("Unpair", (dialog, which) -> Sync.get(this).pair(null))
                .setNegativeButton("Cancel", null)
                .show());

        label(column, "Keyboard", 20);
        button(column, "Settings", v -> startActivity(new Intent(this, SettingsActivity.class)));
        EditText test = new EditText(this);
        test.setHint("Type here to try it");
        column.addView(test, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    private void refresh() {
        Sync sync = Sync.get(this);
        status.setText(sync.status());
        unpair.setEnabled(sync.isPaired());
        syncAll.setEnabled(sync.isConnected());
    }

    private final Runnable watch = new Runnable() {
        @Override
        public void run() {
            refresh();
            status.postDelayed(this, 1000);
        }
    };

    @Override
    protected void onResume() {
        super.onResume();
        Sync.get(this).kick();
        watch.run();
    }

    @Override
    protected void onPause() {
        status.removeCallbacks(watch);
        super.onPause();
    }
}
