package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.SharedPreferences;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AbsListView;
import android.widget.BaseAdapter;
import android.widget.GridView;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** The emoji picker that replaces the keys, and what it shares with the clipboard history. */
final class Panels {
    interface Listener {
        void onPaste(ClipStore.Item item);
        void onEmoji(String emoji);
        void onEmojiSearch();
        void onDelete();
        void onClosePanel();
        void onSyncAll();
    }

    private Panels() {}

    private static int dp(Context context, int value) {
        return Math.round(value * context.getResources().getDisplayMetrics().density);
    }

    static TextView button(Context context, String label, int color, View.OnClickListener click) {
        TextView view = new TextView(context);
        view.setText(label);
        view.setTextSize(16);
        view.setTextColor(color);
        view.setGravity(Gravity.CENTER);
        view.setMinWidth(dp(context, 48));
        view.setPadding(dp(context, 10), 0, dp(context, 10), 0);
        view.setOnClickListener(click);
        return view;
    }

    static LinearLayout footer(Context context, int ink, int accent, Listener listener, boolean sync) {
        LinearLayout bar = new LinearLayout(context);
        bar.addView(button(context, "ABC", ink, v -> listener.onClosePanel()),
                new LinearLayout.LayoutParams(dp(context, 72), ViewGroup.LayoutParams.MATCH_PARENT));
        View middle = sync
                ? button(context, "⇄ Sync all", accent, v -> listener.onSyncAll())
                : new View(context);
        bar.addView(middle, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1));
        bar.addView(button(context, "⌫", ink, v -> listener.onDelete()),
                new LinearLayout.LayoutParams(dp(context, 72), ViewGroup.LayoutParams.MATCH_PARENT));
        return bar;
    }

    static View emoji(Context context, Palette palette, Listener listener) {
        SharedPreferences prefs = Prefs.get(context);
        List<Emoji.Group> groups = Emoji.groups(context);
        List<String> shown = Emoji.recent(prefs);
        if (shown.isEmpty()) shown.addAll(groups.get(0).items);
        LinearLayout panel = new LinearLayout(context);
        panel.setOrientation(LinearLayout.VERTICAL);
        GridView grid = new GridView(context);
        grid.setNumColumns(GridView.AUTO_FIT);
        grid.setColumnWidth(dp(context, 44));
        BaseAdapter adapter = new BaseAdapter() {
            @Override
            public int getCount() {
                return shown.size();
            }

            @Override
            public Object getItem(int position) {
                return shown.get(position);
            }

            @Override
            public long getItemId(int position) {
                return position;
            }

            @Override
            public View getView(int position, View reused, ViewGroup parent) {
                TextView view = reused != null ? (TextView) reused : new TextView(context);
                view.setLayoutParams(new AbsListView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                        dp(context, 44)));
                view.setGravity(Gravity.CENTER);
                view.setTextSize(26);
                view.setTextColor(palette.ink);
                view.setText(shown.get(position));
                return view;
            }
        };
        grid.setAdapter(adapter);
        grid.setOnItemClickListener((parent, view, position, id) -> {
            String emoji = shown.get(position);
            listener.onEmoji(emoji);
            Emoji.used(prefs, emoji);
        });

        LinearLayout tabs = new LinearLayout(context);
        tabs.addView(button(context, "🔍", palette.ink, v -> listener.onEmojiSearch()),
                dp(context, 48), dp(context, 40));
        List<String> labels = new ArrayList<>(Arrays.asList("🕘"));
        for (Emoji.Group group : groups) labels.add(group.items.isEmpty() ? "" : group.items.get(0));
        for (int i = 0; i < labels.size(); i++) {
            final int tab = i;
            tabs.addView(button(context, labels.get(i), palette.ink, v -> {
                shown.clear();
                shown.addAll(tab == 0 ? Emoji.recent(prefs) : groups.get(tab - 1).items);
                adapter.notifyDataSetChanged();
                grid.setSelection(0);
            }), dp(context, 48), dp(context, 40));
        }
        HorizontalScrollView scroll = new HorizontalScrollView(context);
        scroll.setHorizontalScrollBarEnabled(false);
        scroll.addView(tabs);

        panel.addView(scroll, ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 40));
        panel.addView(grid, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        panel.addView(footer(context, palette.ink, palette.accent, listener, false), ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 44));
        return panel;
    }
}
