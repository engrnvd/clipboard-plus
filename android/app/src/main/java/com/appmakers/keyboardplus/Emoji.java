package com.appmakers.keyboardplus;

import android.content.Context;
import android.graphics.Paint;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** The emoji this phone can draw, by category, and a few words that suggest them. */
final class Emoji {
    static final class Group {
        final String name;
        final List<String> items = new ArrayList<>();

        Group(String name) {
            this.name = name;
        }
    }

    private static final String COMMON =
            "love ❤️ happy 😊 sad 😢 laugh 😂 lol 😂 haha 😂 thanks 🙏 please 🙏 ok 👌 okay 👌 yes 👍 good 👍 "
            + "great 🎉 congrats 🎉 birthday 🎂 cake 🍰 fire 🔥 cool 😎 wow 😮 angry 😠 cry 😭 sorry 😔 "
            + "heart ❤️ kiss 😘 hug 🤗 sleep 😴 food 🍔 coffee ☕ tea 🍵 pizza 🍕 car 🚗 home 🏠 work 💼 "
            + "money 💰 phone 📱 bye 👋 hello 👋 hi 👋 rain 🌧️ sun ☀️ star ⭐ party 🥳 think 🤔 sick 🤒";

    private static List<Group> groups;
    private static Map<String, String> words;

    static List<Group> groups(Context context) {
        if (groups != null) return groups;
        groups = new ArrayList<>();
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
                    if (paint.hasGlyph(emoji)) group.items.add(emoji);
                }
            }
        } catch (IOException e) {
            throw new IllegalStateException(e); // Part of the app itself.
        }
        return groups;
    }

    static String forWord(String word) {
        if (words == null) {
            words = new HashMap<>();
            String[] parts = COMMON.split(" ");
            for (int i = 0; i + 1 < parts.length; i += 2) words.put(parts[i], parts[i + 1]);
        }
        return words.get(word.toLowerCase());
    }
}
