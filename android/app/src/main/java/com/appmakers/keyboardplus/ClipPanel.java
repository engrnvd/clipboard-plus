package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.LayerDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;

/** The clipboard history, looking like the PC app's window. */
final class ClipPanel {
    /** Kept while the keyboard lives, as the PC app keeps its tab. */
    private static int tab;
    private static final int RECENT = 0, PINNED = 1, SYNC = 2;
    private static final String[] TABS = {"Recent", "Pinned", "Sync"};

    private ClipPanel() {}

    /** The colours of the PC app's theme.rs. */
    private static final class Theme {
        final int background, accent, highlight, track, pill, line, divider, ink, muted;

        Theme(int... colors) {
            background = colors[0];
            accent = colors[1];
            highlight = colors[2];
            track = colors[3];
            pill = colors[4];
            line = colors[5];
            divider = colors[6];
            ink = colors[7];
            muted = colors[8];
        }

        static final Theme LIGHT = new Theme(0xffffffff, 0xff16a34a, 0xffe8f7ee, 0xfff1f1f4, 0xffffffff,
                0xffe4e4e7, 0xfff1f1f4, 0xff18181b, 0xff71717a);
        static final Theme DARK = new Theme(0xff18181b, 0xff22c55e, 0xff1d372a, 0xff27272a, 0xff3f3f46,
                0xff3f3f46, 0xff27272a, 0xfff4f4f5, 0xffa1a1aa);
    }

    /** Turns a sideways swipe anywhere on it into a change of tab. */
    private static final class Swipes extends LinearLayout {
        private final Runnable swiped;
        private final int slop;
        private float downX, downY;

        Swipes(Context context, Runnable swiped) {
            super(context);
            this.swiped = swiped;
            slop = ViewConfiguration.get(context).getScaledPagingTouchSlop();
            setOrientation(VERTICAL);
        }

        private boolean sideways(MotionEvent event) {
            float across = Math.abs(event.getX() - downX);
            return across > slop && across > 1.5f * Math.abs(event.getY() - downY);
        }

        @Override
        public boolean onInterceptTouchEvent(MotionEvent event) {
            if (event.getActionMasked() == MotionEvent.ACTION_DOWN) {
                downX = event.getX();
                downY = event.getY();
                return false;
            }
            return event.getActionMasked() == MotionEvent.ACTION_MOVE && sideways(event);
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            if (event.getActionMasked() == MotionEvent.ACTION_UP && sideways(event)) swiped.run();
            return true;
        }
    }

    private static int dp(Context context, int value) {
        return Math.round(value * context.getResources().getDisplayMetrics().density);
    }

    private static GradientDrawable rounded(Context context, int color, int radius) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(context, radius));
        return shape;
    }

    /** A highlighted card with the accent bar, shown while a row is touched. */
    private static Drawable rowBackground(Context context, Theme theme) {
        LayerDrawable touched = new LayerDrawable(new Drawable[] {
                rounded(context, theme.highlight, 8), rounded(context, theme.accent, 2)});
        touched.setLayerInset(0, dp(context, 8), dp(context, 2), dp(context, 8), dp(context, 2));
        touched.setLayerInset(1, dp(context, 11), dp(context, 10), 0, dp(context, 10));
        touched.setLayerWidth(1, dp(context, 3));
        touched.setLayerGravity(1, Gravity.LEFT | Gravity.FILL_VERTICAL);
        StateListDrawable states = new StateListDrawable();
        states.addState(new int[] {android.R.attr.state_pressed}, touched);
        return states;
    }

    static View create(Context context, Palette palette, Panels.Listener listener) {
        Theme theme = palette.dark ? Theme.DARK : Theme.LIGHT;
        ClipStore store = ClipStore.get(context);
        List<ClipStore.Item> shown = new ArrayList<>();
        TextView empty = Panels.button(context, "", theme.muted, null);
        empty.setTextSize(15);
        TextView[] tabs = new TextView[TABS.length];
        FrameLayout pages = new FrameLayout(context);
        ScrollView sync = new ScrollView(context);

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
                return row(context, theme, store, shown.get(position), listener, this::notifyDataSetChanged);
            }

            @Override
            public void notifyDataSetChanged() {
                shown.clear();
                for (ClipStore.Item item : store.items) {
                    if (item.pinned == (tab == PINNED)) shown.add(item);
                }
                for (int i = 0; i < tabs.length; i++) {
                    boolean selected = i == tab;
                    GradientDrawable pill = rounded(context, theme.pill, 7);
                    pill.setStroke(1, theme.line);
                    tabs[i].setBackground(selected ? pill : null);
                    tabs[i].setTextColor(selected ? theme.ink : theme.muted);
                }
                empty.setText(tab == PINNED ? "Tap the pin on a recent item to pin it."
                        : "Your copied text and images will appear here.");
                sync.setVisibility(tab == SYNC ? View.VISIBLE : View.GONE);
                pages.getChildAt(0).setVisibility(tab == SYNC ? View.GONE : View.VISIBLE);
                super.notifyDataSetChanged();
            }
        };

        LinearLayout track = new LinearLayout(context);
        track.setBackground(rounded(context, theme.track, 9));
        int gap = dp(context, 3);
        track.setPadding(gap, gap, gap, gap);
        for (int i = 0; i < tabs.length; i++) {
            int at = i;
            tabs[i] = Panels.button(context, TABS[i], theme.muted, v -> {
                tab = at;
                if (at == SYNC) Sync.get(context).kick();
                adapter.notifyDataSetChanged();
            });
            tabs[i].setTextSize(14);
            track.addView(tabs[i], dp(context, 96), ViewGroup.LayoutParams.MATCH_PARENT);
        }

        ListView list = new ListView(context);
        list.setDivider(null);
        list.setSelector(android.R.color.transparent);
        list.setAdapter(adapter);
        list.setEmptyView(empty);

        Swipes body = new Swipes(context, () -> {
            // Between the two lists; from Sync, back to the recent one.
            tab = tab == RECENT ? PINNED : RECENT;
            adapter.notifyDataSetChanged();
            list.setSelection(0);
        });
        body.addView(list, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        body.addView(empty, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));

        sync.addView(syncPage(context, theme, listener));
        pages.addView(body);
        pages.addView(sync);
        adapter.notifyDataSetChanged();

        LinearLayout panel = new LinearLayout(context);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackgroundColor(theme.background);
        LinearLayout.LayoutParams segments = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, dp(context, 36));
        segments.setMargins(dp(context, 8), dp(context, 6), 0, dp(context, 6));
        panel.addView(track, segments);
        View divider = new View(context);
        divider.setBackgroundColor(theme.divider);
        panel.addView(divider, ViewGroup.LayoutParams.MATCH_PARENT, 1);
        panel.addView(pages, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        panel.addView(Panels.footer(context, theme.ink, listener),
                ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 44));
        return panel;
    }

    /** Pairing with the PC and everything else to do with syncing. */
    private static View syncPage(Context context, Theme theme, Panels.Listener listener) {
        Sync sync = Sync.get(context);
        LinearLayout page = new LinearLayout(context);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(context, 16), dp(context, 8), dp(context, 16), dp(context, 8));

        TextView status = new TextView(context);
        status.setText(sync.status());
        status.setTextSize(15);
        status.setTextColor(sync.isConnected() ? theme.accent : theme.muted);
        status.setGravity(Gravity.CENTER);
        page.addView(status);
        TextView help = new TextView(context);
        help.setText("On your PC open Clipboard Plus, go to the Sync tab and scan the code. "
                + "Both must be on the same network.");
        help.setTextSize(13);
        help.setTextColor(theme.muted);
        help.setGravity(Gravity.CENTER);
        help.setPadding(0, dp(context, 4), 0, dp(context, 4));
        page.addView(help);

        if (sync.isConnected()) {
            action(page, theme, "Sync all entries", theme.ink, v -> listener.onSyncAll());
        }
        action(page, theme, "Scan the PC's code", theme.ink, v -> context.startActivity(
                new Intent(context, ScanActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)));
        if (sync.isPaired()) {
            // A keyboard cannot put up a dialog, so it asks for a second tap.
            boolean[] sure = {false};
            action(page, theme, "Unpair", theme.muted, v -> {
                if (sure[0]) sync.pair(null);
                else ((TextView) v).setText("Tap again to stop syncing with this PC");
                sure[0] = true;
            });
        }
        return page;
    }

    private static void action(LinearLayout into, Theme theme, String label, int color, View.OnClickListener click) {
        Context context = into.getContext();
        TextView button = Panels.button(context, label, color, click);
        button.setTextSize(14);
        button.setBackground(rounded(context, theme.track, 8));
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(context, 36));
        place.topMargin = dp(context, 6);
        into.addView(button, place);
    }

    /** One entry: a line of text or a thumbnail, then pin and delete. */
    private static View row(Context context, Theme theme, ClipStore store, ClipStore.Item item,
            Panels.Listener listener, Runnable changed) {
        LinearLayout row = new LinearLayout(context);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(dp(context, 20), 0, dp(context, 8), 0);
        row.setMinimumHeight(dp(context, item.image == null ? 44 : 72));
        row.setBackground(rowBackground(context, theme));
        row.setOnClickListener(v -> listener.onPaste(item));

        TextView text = new TextView(context);
        text.setTextSize(15);
        text.setSingleLine();
        text.setEllipsize(TextUtils.TruncateAt.END);
        if (item.image == null) {
            text.setTextColor(theme.ink);
            text.setText(item.text.length() > 300 ? item.text.substring(0, 300) : item.text);
        } else {
            String path = store.imageFile(item).getPath();
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(path, options);
            text.setTextColor(theme.muted);
            text.setText("Image " + options.outWidth + " × " + options.outHeight);
            text.setPadding(dp(context, 12), 0, 0, 0);
            options.inSampleSize = Math.max(1, options.outHeight / dp(context, 54));
            options.inJustDecodeBounds = false;
            ImageView image = new ImageView(context);
            image.setImageBitmap(BitmapFactory.decodeFile(path, options));
            image.setAdjustViewBounds(true);
            image.setMaxHeight(dp(context, 54));
            image.setMaxWidth(dp(context, 180));
            // A hairline border with rounded corners.
            GradientDrawable border = rounded(context, theme.background, 6);
            border.setStroke(1, theme.line);
            image.setBackground(border);
            image.setClipToOutline(true);
            image.setPadding(1, 1, 1, 1);
            row.addView(image, ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        row.addView(text, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));

        ImageView pin = new ImageView(context);
        pin.setImageResource(item.pinned ? R.drawable.ic_pin : R.drawable.ic_pin_outline);
        pin.setImageTintList(ColorStateList.valueOf(item.pinned ? theme.accent : theme.muted));
        pin.setScaleType(ImageView.ScaleType.CENTER);
        pin.setContentDescription(item.pinned ? "Unpin" : "Pin");
        pin.setOnClickListener(v -> {
            Sync.get(context).setPinned(item, !item.pinned);
            changed.run();
        });
        row.addView(pin, dp(context, 40), dp(context, 44));
        row.addView(Panels.button(context, "✕", theme.muted, v -> {
            Sync.get(context).delete(item);
            changed.run();
        }), dp(context, 40), dp(context, 44));
        return row;
    }
}
