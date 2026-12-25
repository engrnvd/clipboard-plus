package com.appmakers.keyboardplus.core;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Words, and the one or two words before them, learned from the user's typing.
 * Stays on the device. The least recently used are forgotten first.
 */
public final class UserWords {
    private static final int LIMIT = 6000;
    /** Stands for the start of a clause in a key. */
    private static final String START = "^";
    /**
     * The file's first line. Files without it come from versions whose poor
     * suggestions were learned when tapped, so only their single words are kept.
     */
    private static final String HEADER = "\t2";
    private final File file;
    /** "word", "previous word" or "two before word" to times seen. */
    private final LinkedHashMap<String, Integer> counts = new LinkedHashMap<String, Integer>(256, 0.75f, true) {
        @Override
        protected boolean removeEldestEntry(Map.Entry<String, Integer> eldest) {
            return size() > LIMIT;
        }
    };
    private boolean dirty;

    public UserWords(File file) {
        this.file = file;
        if (!file.exists()) return;
        try (BufferedReader reader = new BufferedReader(
                new InputStreamReader(new FileInputStream(file), StandardCharsets.UTF_8))) {
            String line = reader.readLine();
            boolean current = HEADER.equals(line);
            for (; line != null; line = reader.readLine()) {
                int tab = line.indexOf('\t');
                if (tab <= 0 || (!current && line.lastIndexOf(' ', tab) >= 0)) continue;
                counts.put(line.substring(0, tab), Integer.parseInt(line.substring(tab + 1)));
            }
        } catch (IOException | NumberFormatException ignored) {
            // Predictions start over; nothing else depends on this file.
        }
    }

    private void add(String key) {
        Integer seen = counts.get(key);
        counts.put(key, seen == null ? 1 : Math.min(seen + 1, 10000));
        dirty = true;
    }

    private static String key(String before) {
        return before.isEmpty() ? START : before.toLowerCase();
    }

    /** Learns a word and what came before it, in the terms of TextRules.context. */
    public void learn(String first, String last, String word) {
        if (word.length() > 24) return;
        add(word);
        if (last == null) return;
        add(key(last) + " " + word);
        if (first != null) add(key(first) + " " + key(last) + " " + word);
    }

    /** How often the word was typed, with these capitals. */
    public int count(String word) {
        Integer seen = counts.get(word);
        return seen == null ? 0 : seen;
    }

    /** The words typed after the last word, or after both unless first is null, and how often. */
    public Map<String, Integer> after(String first, String last, String prefix) {
        return find((first == null ? "" : key(first) + " ") + key(last) + " ", prefix, 1);
    }

    /** Words typed at least twice that start with the prefix, whatever its capitals. */
    public Map<String, Integer> completions(String prefix) {
        return find("", prefix, 2);
    }

    private Map<String, Integer> find(String before, String prefix, int atLeast) {
        Map<String, Integer> found = new HashMap<>();
        int at = before.length();
        for (Map.Entry<String, Integer> entry : counts.entrySet()) {
            String key = entry.getKey();
            if (entry.getValue() >= atLeast && key.startsWith(before)
                    && key.regionMatches(true, at, prefix, 0, prefix.length()) && key.indexOf(' ', at) < 0) {
                found.put(key.substring(at), entry.getValue());
            }
        }
        return found;
    }

    public void save() {
        if (!dirty) return;
        try (Writer out = new OutputStreamWriter(new FileOutputStream(file), StandardCharsets.UTF_8)) {
            out.write(HEADER + "\n");
            for (Map.Entry<String, Integer> entry : counts.entrySet()) {
                out.write(entry.getKey() + "\t" + entry.getValue() + "\n");
            }
            dirty = false;
        } catch (IOException ignored) {
            // Tried again at the next save.
        }
    }

    public void clear() {
        counts.clear();
        dirty = false;
        file.delete();
    }
}
