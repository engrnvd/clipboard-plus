package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.BitmapFactory;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AbsListView;
import android.widget.BaseAdapter;
import android.widget.GridView;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** The clipboard history and emoji pickers that replace the keys. */
final class Panels {
    interface Listener {
        void onPaste(ClipStore.Item item);
        void onEmoji(String emoji);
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

    private static LinearLayout footer(Context context, Palette palette, Listener listener, boolean sync) {
        LinearLayout bar = new LinearLayout(context);
        bar.addView(button(context, "ABC", palette.ink, v -> listener.onClosePanel()),
                new LinearLayout.LayoutParams(dp(context, 72), ViewGroup.LayoutParams.MATCH_PARENT));
        View middle = sync
                ? button(context, "⇄ Sync all", palette.accent, v -> listener.onSyncAll())
                : new View(context);
        bar.addView(middle, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1));
        bar.addView(button(context, "⌫", palette.ink, v -> listener.onDelete()),
                new LinearLayout.LayoutParams(dp(context, 72), ViewGroup.LayoutParams.MATCH_PARENT));
        return bar;
    }

    static View clipboard(Context context, Palette palette, Listener listener) {
        ClipStore store = ClipStore.get(context);
        LinearLayout panel = new LinearLayout(context);
        panel.setOrientation(LinearLayout.VERTICAL);
        ListView list = new ListView(context);
        list.setDivider(null);
        TextView empty = button(context, "Copied text and images appear here.", palette.muted, null);
        BaseAdapter adapter = new BaseAdapter() {
            @Override
            public int getCount() {
                return store.items.size();
            }

            @Override
            public Object getItem(int position) {
                return store.items.get(position);
            }

            @Override
            public long getItemId(int position) {
                return position;
            }

            @Override
            public View getView(int position, View reused, ViewGroup parent) {
                ClipStore.Item item = store.items.get(position);
                LinearLayout row = new LinearLayout(context);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(context, 8), dp(context, 3), dp(context, 8), dp(context, 3));
                GradientDrawable card = new GradientDrawable();
                card.setColor(palette.key);
                card.setCornerRadius(dp(context, 8));
                View content;
                if (item.image == null) {
                    TextView text = new TextView(context);
                    text.setText(item.text.length() > 300 ? item.text.substring(0, 300) : item.text);
                    text.setTextColor(palette.ink);
                    text.setMaxLines(2);
                    text.setEllipsize(TextUtils.TruncateAt.END);
                    content = text;
                } else {
                    ImageView image = new ImageView(context);
                    BitmapFactory.Options options = new BitmapFactory.Options();
                    options.inSampleSize = 4;
                    image.setImageBitmap(BitmapFactory.decodeFile(store.imageFile(item).getPath(), options));
                    image.setScaleType(ImageView.ScaleType.FIT_START);
                    image.setAdjustViewBounds(true);
                    image.setMaxHeight(dp(context, 56));
                    content = image;
                }
                content.setPadding(dp(context, 10), dp(context, 8), dp(context, 10), dp(context, 8));
                content.setBackground(card);
                content.setOnClickListener(v -> listener.onPaste(item));
                row.addView(content, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
                row.addView(button(context, item.pinned ? "★" : "☆", item.pinned ? palette.accent : palette.muted,
                        v -> {
                            item.pinned = !item.pinned;
                            store.save();
                            notifyDataSetChanged();
                        }), dp(context, 40), dp(context, 44));
                row.addView(button(context, "✕", palette.muted, v -> {
                    store.remove(store.items.indexOf(item));
                    store.save();
                    notifyDataSetChanged();
                }), dp(context, 40), dp(context, 44));
                return row;
            }
        };
        list.setAdapter(adapter);
        list.setEmptyView(empty);
        panel.addView(list, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        panel.addView(empty, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        panel.addView(footer(context, palette, listener, true), ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 44));
        return panel;
    }

    private static List<String> recent(SharedPreferences prefs) {
        String saved = prefs.getString(Prefs.RECENT_EMOJI, "");
        return saved.isEmpty() ? new ArrayList<>() : new ArrayList<>(Arrays.asList(saved.split(" ")));
    }

    static View emoji(Context context, Palette palette, Listener listener) {
        SharedPreferences prefs = Prefs.get(context);
        List<Emoji.Group> groups = Emoji.groups(context);
        List<String> shown = recent(prefs);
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
            List<String> used = recent(prefs);
            used.remove(emoji);
            used.add(0, emoji);
            if (used.size() > 32) used = used.subList(0, 32);
            prefs.edit().putString(Prefs.RECENT_EMOJI, String.join(" ", used)).apply();
        });

        LinearLayout tabs = new LinearLayout(context);
        List<String> labels = new ArrayList<>(Arrays.asList("🕘"));
        for (Emoji.Group group : groups) labels.add(group.items.isEmpty() ? "" : group.items.get(0));
        for (int i = 0; i < labels.size(); i++) {
            final int tab = i;
            tabs.addView(button(context, labels.get(i), palette.ink, v -> {
                shown.clear();
                shown.addAll(tab == 0 ? recent(prefs) : groups.get(tab - 1).items);
                adapter.notifyDataSetChanged();
                grid.setSelection(0);
            }), dp(context, 48), dp(context, 40));
        }
        HorizontalScrollView scroll = new HorizontalScrollView(context);
        scroll.setHorizontalScrollBarEnabled(false);
        scroll.addView(tabs);

        panel.addView(scroll, ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 40));
        panel.addView(grid, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        panel.addView(footer(context, palette, listener, false), ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 44));
        return panel;
    }
}
