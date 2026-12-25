package com.appmakers.keyboardplus.core;

import java.util.List;

/** Finds the pinned entry that is being typed. */
public final class PinnedMatch {
    /** How much of the text before the cursor to pass in. */
    public static final int WINDOW = 64;
    /** How far into a long entry to look, as this runs at every key. */
    private static final int SEARCHED = 4000;

    public final String entry;
    /** How many characters before the cursor the entry replaces. */
    public final int typed;

    private PinnedMatch(String entry, int typed) {
        this.entry = entry;
        this.typed = typed;
    }

    /**
     * The entry that the end of the text matches, or null. The longest match
     * wins, then one at the start of an entry over one at a later word.
     */
    public static PinnedMatch find(String before, List<String> entries) {
        if (entries.isEmpty()) return null;
        int end = before.length();
        boolean spaced = end > 0 && Character.isWhitespace(before.charAt(end - 1));
        for (int i = 0; i < end; i++) {
            if (Character.isWhitespace(before.charAt(i)) || !startsWord(before, i)) continue;
            String typed = before.substring(i);
            int length = typed.trim().length();
            if (length < 2) break;
            for (String entry : entries) {
                if (entry.regionMatches(true, 0, typed, 0, typed.length()) && !isTyped(before, entry)) {
                    return new PinnedMatch(entry, typed.length());
                }
            }
            // Short words turn up inside too many entries.
            if (length < 3 || spaced) continue;
            for (String entry : entries) {
                if (hasWord(entry, typed) && !isTyped(before, entry)) return new PinnedMatch(entry, typed.length());
            }
        }
        return null;
    }

    private static boolean startsWord(String text, int at) {
        return at == 0 || Character.isWhitespace(text.charAt(at - 1)) || "([{\"'".indexOf(text.charAt(at - 1)) >= 0;
    }

    private static boolean hasWord(String entry, String typed) {
        int last = Math.min(entry.length(), SEARCHED) - typed.length();
        for (int i = 1; i <= last; i++) {
            if (!Character.isLetterOrDigit(entry.charAt(i - 1)) && entry.regionMatches(true, i, typed, 0, typed.length())) {
                return true;
            }
        }
        return false;
    }

    /** Whether the whole entry is already there, as after choosing it. */
    private static boolean isTyped(String before, String entry) {
        int length = entry.length();
        // Only the end of a long entry fits in the window.
        if (length > before.length()) return before.length() >= WINDOW && entry.endsWith(before);
        return before.regionMatches(true, before.length() - length, entry, 0, length);
    }
}
