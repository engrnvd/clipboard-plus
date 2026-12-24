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
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Words and word pairs learned from the user's typing, for predicting the next
 * word. Stays on the device. The least recently used are forgotten first.
 */
public final class UserWords {
    private static final int LIMIT = 4000;
    private final File file;
    /** "word" or "previous word" to times seen. */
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
            String line;
            while ((line = reader.readLine()) != null) {
                int tab = line.indexOf('\t');
                if (tab > 0) counts.put(line.substring(0, tab), Integer.parseInt(line.substring(tab + 1)));
            }
        } catch (IOException | NumberFormatException ignored) {
            // Predictions start over; nothing else depends on this file.
        }
    }

    private void count(String key) {
        Integer seen = counts.get(key);
        counts.put(key, seen == null ? 1 : Math.min(seen + 1, 10000));
        dirty = true;
    }

    public void learn(String previous, String word) {
        if (word.length() > 24) return;
        count(word);
        if (!previous.isEmpty()) count(previous.toLowerCase() + " " + word);
    }

    /** The words most often typed after this one. */
    public List<String> next(String previous, int limit) {
        return best(previous.toLowerCase() + " ", limit, 1);
    }

    /** Words typed at least twice that start with the prefix. */
    public List<String> completions(String prefix, int limit) {
        return best(prefix, limit, 2);
    }

    private List<String> best(String prefix, int limit, int atLeast) {
        List<Map.Entry<String, Integer>> found = new ArrayList<>();
        boolean pairs = prefix.indexOf(' ') >= 0;
        for (Map.Entry<String, Integer> entry : counts.entrySet()) {
            String key = entry.getKey();
            if (key.startsWith(prefix) && entry.getValue() >= atLeast && (key.indexOf(' ') >= 0) == pairs) {
                found.add(new java.util.AbstractMap.SimpleEntry<>(key, entry.getValue()));
            }
        }
        found.sort((a, b) -> b.getValue() - a.getValue());
        List<String> words = new ArrayList<>();
        for (int i = 0; i < Math.min(limit, found.size()); i++) {
            String key = found.get(i).getKey();
            words.add(key.substring(key.indexOf(' ') + 1));
        }
        return words;
    }

    public void save() {
        if (!dirty) return;
        try (Writer out = new OutputStreamWriter(new FileOutputStream(file), StandardCharsets.UTF_8)) {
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
