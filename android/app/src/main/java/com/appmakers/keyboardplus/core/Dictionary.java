package com.appmakers.keyboardplus.core;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** A sorted word list packed into three arrays, to avoid thousands of objects. */
public final class Dictionary {
    private final char[] text;
    private final int[] start;
    private final byte[] weight;
    private final int size;

    private Dictionary(char[] text, int[] start, byte[] weight, int size) {
        this.text = text;
        this.start = start;
        this.weight = weight;
        this.size = size;
    }

    public static final Dictionary EMPTY = new Dictionary(new char[0], new int[1], new byte[0], 0);

    /** Reads "word TAB weight" lines that are already sorted. */
    public static Dictionary load(InputStream in) throws IOException {
        StringBuilder text = new StringBuilder(1 << 18);
        int[] start = new int[1024];
        byte[] weight = new byte[1024];
        int size = 0;
        BufferedReader reader = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8));
        String line;
        while ((line = reader.readLine()) != null) {
            int tab = line.indexOf('\t');
            if (tab <= 0) continue;
            if (size + 1 >= start.length) {
                start = Arrays.copyOf(start, start.length * 2);
                weight = Arrays.copyOf(weight, weight.length * 2);
            }
            start[size] = text.length();
            text.append(line, 0, tab);
            weight[size++] = (byte) Integer.parseInt(line.substring(tab + 1));
        }
        start[size] = text.length();
        char[] chars = new char[text.length()];
        text.getChars(0, chars.length, chars, 0);
        return new Dictionary(chars, Arrays.copyOf(start, size + 1), Arrays.copyOf(weight, size), size);
    }

    public int size() {
        return size;
    }

    public String word(int i) {
        return new String(text, start[i], start[i + 1] - start[i]);
    }

    private int compare(int i, CharSequence other) {
        int length = start[i + 1] - start[i];
        for (int k = 0; k < Math.min(length, other.length()); k++) {
            int difference = text[start[i] + k] - other.charAt(k);
            if (difference != 0) return difference;
        }
        return length - other.length();
    }

    private int lowerBound(CharSequence key) {
        int low = 0, high = size;
        while (low < high) {
            int middle = (low + high) >>> 1;
            if (compare(middle, key) < 0) low = middle + 1;
            else high = middle;
        }
        return low;
    }

    /** The number of the word, or -1 if it is not listed. */
    public int find(CharSequence word) {
        int i = lowerBound(word);
        return i < size && compare(i, word) == 0 ? i : -1;
    }

    /** How common the numbered word is, 1 to 255. */
    public int weight(int i) {
        return weight[i] & 0xff;
    }

    /** How common the word is, 1 to 255, or 0 if it is not listed. */
    public int weight(CharSequence word) {
        int i = find(word);
        return i < 0 ? 0 : weight(i);
    }

    private boolean hasPrefix(int i, String prefix) {
        if (start[i + 1] - start[i] < prefix.length()) return false;
        for (int k = 0; k < prefix.length(); k++) {
            if (text[start[i] + k] != prefix.charAt(k)) return false;
        }
        return true;
    }

    /** The most common words that start with the prefix, best first. */
    public List<String> completions(String prefix, int limit) {
        int[] best = new int[limit];
        int found = 0;
        for (int i = lowerBound(prefix); i < size && hasPrefix(i, prefix); i++) {
            int at = found;
            while (at > 0 && (weight[best[at - 1]] & 0xff) < (weight[i] & 0xff)) at--;
            if (at == limit) continue;
            if (found < limit) found++;
            System.arraycopy(best, at, best, at + 1, found - at - 1);
            best[at] = i;
        }
        List<String> words = new ArrayList<>(found);
        for (int k = 0; k < found; k++) words.add(word(best[k]));
        return words;
    }

    /**
     * The likeliest word one typing slip away: a wrong, missing, extra or
     * swapped letter. Null if there is none. What was written before it only
     * decides between words that are common enough on their own.
     */
    public String correction(String typed, String alphabet, NextWords.Context context) {
        if (typed.length() < 2 || typed.length() > 20) return null;
        // Lists built from real text include common typos, at low weights. Such
        // a word is only overruled by a far more common one.
        int own = weight(typed);
        if (own >= 100) return null;
        // Rare words make poor guesses.
        int least = own == 0 ? 110 : own + 90;
        String best = null;
        int bestScore = 0;
        StringBuilder edit = new StringBuilder(typed.length() + 1);
        for (int i = 0; i <= typed.length(); i++) {
            // Swapped and missing letters are the likeliest slips.
            if (i + 1 < typed.length()) {
                edit.setLength(0);
                edit.append(typed);
                edit.setCharAt(i, typed.charAt(i + 1));
                edit.setCharAt(i + 1, typed.charAt(i));
                int score = score(edit, 40, least, context);
                if (score > bestScore) {
                    best = edit.toString();
                    bestScore = score;
                }
            }
            for (int a = -1; a < alphabet.length(); a++) {
                // a == -1 drops the letter; otherwise substitute, then insert.
                for (int insert = 0; insert < (a < 0 ? 1 : 2); insert++) {
                    if (i == typed.length() && insert == 0) continue;
                    edit.setLength(0);
                    edit.append(typed, 0, i);
                    if (a >= 0) edit.append(alphabet.charAt(a));
                    edit.append(typed, insert == 1 ? i : i + 1, typed.length());
                    int bonus = 0;
                    if (a >= 0 && insert == 1 && alphabet.charAt(a) == '\'') bonus += 80;
                    // So is typing one letter of a double one.
                    if (a >= 0 && insert == 1 && i > 0 && alphabet.charAt(a) == typed.charAt(i - 1)) {
                        bonus += 30;
                    }
                    int score = score(edit, bonus, least, context);
                    if (score > bestScore) {
                        best = edit.toString();
                        bestScore = score;
                    }
                }
            }
        }
        return best;
    }

    private int score(CharSequence edit, int bonus, int least, NextWords.Context context) {
        int i = find(edit);
        if (i < 0 || weight(i) + bonus < least) return 0;
        return weight(i) + bonus + context.fit(i);
    }
}
