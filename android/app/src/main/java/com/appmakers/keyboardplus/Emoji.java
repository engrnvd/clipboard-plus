package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Paint;
import com.appmakers.keyboardplus.core.EmojiSearch;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

/** The emoji this phone can draw, by category and by name. */
final class Emoji {
    static final class Group {
        final String name;
        final List<String> items = new ArrayList<>();

        Group(String name) {
            this.name = name;
        }
    }

    private static List<Group> groups;
    private static EmojiSearch search;

    static List<Group> groups(Context context) {
        if (groups != null) return groups;
        groups = new ArrayList<>();
        search = new EmojiSearch();
        Paint paint = new Paint();
        try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(context.getAssets().open("emoji.txt"), StandardCharsets.UTF_8))) {
            String line;
            Group group = null;
            while ((line = reader.readLine()) != null) {
                if (line.startsWith("#") && line.indexOf('\t') < 0) {
                    groups.add(group = new Group(line.substring(1)));
                } else if (group != null) {
                    String emoji = line.substring(0, line.indexOf('\t'));
                    if (paint.hasGlyph(emoji)) {
                        group.items.add(emoji);
                        search.add(line);
                    }
                }
            }
        } catch (IOException e) {
            throw new IllegalStateException(e); // Part of the app itself.
        }
        return groups;
    }

    static EmojiSearch search(Context context) {
        groups(context);
        return search;
    }

    static List<String> recent(SharedPreferences prefs) {
        String saved = prefs.getString(Prefs.RECENT_EMOJI, "");
        return saved.isEmpty() ? new ArrayList<>() : new ArrayList<>(Arrays.asList(saved.split(" ")));
    }

    private static final String POPULAR = "😊 👍 👎 😂 ❤️ 😍 🙏 😭 😘 🎉 🔥 😁 😉 👌 😢 🤔 😎 👏 🥳 😅";

    /** The recently used emoji, followed by widely used ones to fill the row. */
    static List<String> recentAndPopular(SharedPreferences prefs) {
        Set<String> found = new LinkedHashSet<>(recent(prefs));
        found.addAll(Arrays.asList(POPULAR.split(" ")));
        return new ArrayList<>(found);
    }

    /** Moves the emoji to the front of the recently used. */
    static void used(SharedPreferences prefs, String emoji) {
        List<String> used = recent(prefs);
        used.remove(emoji);
        used.add(0, emoji);
        if (used.size() > 32) used = used.subList(0, 32);
        prefs.edit().putString(Prefs.RECENT_EMOJI, String.join(" ", used)).apply();
    }
}
