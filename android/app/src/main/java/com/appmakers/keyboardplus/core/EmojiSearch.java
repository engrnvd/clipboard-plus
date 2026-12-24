package com.appmakers.keyboardplus.core;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Finds emoji by their English names and keywords. */
public final class EmojiSearch {
    /** The emoji people mean by everyday words, which the Unicode names do not put first. */
    private static final Map<String, String> COMMON = new LinkedHashMap<>();

    static {
        String[] pairs = ("smile 😊 smiling 😊 smiley 😊 happy 😊 grin 😁 wink 😉 love ❤️ heart ❤️ sad 😢 cry 😭 "
                + "laugh 😂 lol 😂 haha 😂 joy 😂 thanks 🙏 please 🙏 ok 👌 okay 👌 yes 👍 good 👍 great 🎉 "
                + "congrats 🎉 birthday 🎂 cake 🍰 fire 🔥 cool 😎 wow 😮 angry 😠 sorry 😔 kiss 😘 hug 🤗 "
                + "sleep 😴 food 🍔 coffee ☕ tea 🍵 pizza 🍕 car 🚗 home 🏠 work 💼 money 💰 phone 📱 bye 👋 "
                + "hello 👋 hi 👋 rain 🌧️ sun ☀️ star ⭐ party 🥳 think 🤔 sick 🤒 clap 👏").split(" ");
        for (int i = 0; i + 1 < pairs.length; i += 2) COMMON.put(pairs[i], pairs[i + 1]);
    }

    /** Keywords that are too ordinary in a sentence to offer an emoji for. */
    private static final Set<String> ORDINARY = new HashSet<>(Arrays.asList(("all and are but can day end face "
            + "for get has have how let man may new not now off one out person say see the this too top two "
            + "use was way who why with woman you").split(" ")));

    private final List<String> emoji = new ArrayList<>();
    /** Each with a space before every word and after the last. */
    private final List<String> names = new ArrayList<>(), keywords = new ArrayList<>();

    /** Takes one "emoji TAB name TAB keywords" line. */
    public void add(String line) {
        String[] parts = line.split("\t", -1);
        if (parts.length < 2) return;
        emoji.add(parts[0]);
        names.add(words(parts[1]));
        keywords.add(words(parts.length > 2 ? parts[2] : ""));
    }

    private static String words(String text) {
        String joined = text.toLowerCase().replaceAll("[^\\p{L}\\p{Nd}+]+", " ").trim();
        return " " + joined + " ";
    }

    /** The emoji to offer beside a word that was typed in full, or null. */
    public String exact(String word) {
        String wanted = word.toLowerCase();
        String common = COMMON.get(wanted);
        if (common != null) return common;
        if (wanted.length() < 3 || ORDINARY.contains(wanted)) return null;
        String whole = " " + wanted + " ";
        int at = names.indexOf(whole);
        if (at >= 0) return emoji.get(at);
        for (int i = 0; i < emoji.size(); i++) {
            if (keywords.get(i).contains(whole)) return emoji.get(i);
        }
        return null;
    }

    /** The emoji matching every word of the query, by its start, best first. */
    public List<String> search(String query, int limit) {
        String wanted = words(query).trim();
        List<String> found = new ArrayList<>();
        if (wanted.isEmpty()) return found;
        for (Map.Entry<String, String> common : COMMON.entrySet()) {
            if (common.getKey().equals(wanted)) found.add(common.getValue());
        }
        for (Map.Entry<String, String> common : COMMON.entrySet()) {
            if (common.getKey().startsWith(wanted) && !found.contains(common.getValue())) found.add(common.getValue());
        }
        // Then by rank: the whole name, a whole keyword, the start of the name, any word.
        List<List<String>> ranks = new ArrayList<>();
        for (int r = 0; r < 4; r++) ranks.add(new ArrayList<>());
        String[] parts = wanted.split(" ");
        for (int i = 0; i < emoji.size(); i++) {
            String name = names.get(i), more = keywords.get(i);
            boolean all = true;
            for (String part : parts) all &= name.contains(" " + part) || more.contains(" " + part);
            if (!all) continue;
            int rank = name.equals(" " + wanted + " ") ? 0 : more.contains(" " + wanted + " ") ? 1
                    : name.startsWith(" " + wanted) ? 2 : 3;
            ranks.get(rank).add(emoji.get(i));
        }
        for (List<String> rank : ranks) {
            for (String next : rank) {
                if (!found.contains(next)) found.add(next);
            }
        }
        return found.size() > limit ? new ArrayList<>(found.subList(0, limit)) : found;
    }
}
