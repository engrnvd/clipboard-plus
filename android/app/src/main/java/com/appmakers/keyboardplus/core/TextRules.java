package com.appmakers.keyboardplus.core;

/** The typing rules, kept free of Android so they can be tested. */
public final class TextRules {
    private TextRules() {}

    public static boolean isWordChar(int c) {
        if (Character.isLetter(c) || c == '\'' || c == 0x200C) return true;
        int type = Character.getType(c);
        return type == Character.NON_SPACING_MARK || type == Character.COMBINING_SPACING_MARK;
    }

    /** The word the cursor is at the end of, or "". */
    public static String currentWord(CharSequence before) {
        int i = before.length();
        while (i > 0 && isWordChar(before.charAt(i - 1))) i--;
        return before.subSequence(i, before.length()).toString();
    }

    /**
     * The two words before the current one, the nearer last. "" stands for the
     * start of a clause, and null for anything that says nothing about the next
     * word, such as a number.
     */
    public static String[] context(CharSequence before) {
        String[] context = new String[2];
        int end = before.length() - currentWord(before).length();
        for (int i = 1; i >= 0; i--) {
            while (end > 0 && before.charAt(end - 1) == ' ') end--;
            if (end == 0 || startsClause(before.charAt(end - 1))) {
                context[i] = "";
                break;
            }
            String word = currentWord(before.subSequence(0, end));
            if (word.isEmpty()) break;
            context[i] = word;
            end -= word.length();
        }
        return context;
    }

    /** Matches what tools/make_next.py takes for the start of a clause. */
    private static boolean startsClause(char c) {
        return c == '\n' || isPunctuation(c) || "\u2026\"\u201C\u201D\u00AB\u00BB()[]\u00BF\u00A1\u061B".indexOf(c) >= 0;
    }

    /**
     * What follows a ":" that asks for an emoji, up to the cursor, or null. The
     * colon has to start a word, so "note:" and "10:30" do not count.
     */
    public static String emojiQuery(CharSequence before) {
        int i = before.length();
        while (i > 0 && (Character.isLetterOrDigit(before.charAt(i - 1)) || "_+-".indexOf(before.charAt(i - 1)) >= 0)) {
            i--;
        }
        if (i == 0 || before.charAt(i - 1) != ':') return null;
        if (i > 1) {
            char previous = before.charAt(i - 2);
            // Emoji are surrogate pairs or symbols.
            if (!Character.isWhitespace(previous) && !Character.isSurrogate(previous)
                    && Character.getType(previous) != Character.OTHER_SYMBOL) {
                return null;
            }
        }
        return before.subSequence(i, before.length()).toString();
    }

    public static boolean isSentenceEnd(char c) {
        return ".!?\u06D4\u061F\u0964".indexOf(c) >= 0;
    }

    /** Punctuation that sits against the word before it. */
    public static boolean isPunctuation(char c) {
        return isSentenceEnd(c) || ",;:\u060C".indexOf(c) >= 0;
    }

    /** Whether the next letter starts a sentence. */
    public static boolean startsSentence(CharSequence before) {
        int i = before.length();
        while (i > 0 && before.charAt(i - 1) == ' ') i--;
        if (i == 0 || before.charAt(i - 1) == '\n') return true;
        return i < before.length() && isSentenceEnd(before.charAt(i - 1));
    }

    /** Whether a second space should turn the first into a full stop. */
    public static boolean canEndSentence(CharSequence before) {
        int n = before.length();
        return n >= 2 && before.charAt(n - 1) == ' ' && Character.isLetterOrDigit(before.charAt(n - 2));
    }

    /** Gives a suggestion the capitals the shift key asks for; without shift it is left alone. */
    public static String applyShift(String word, boolean shift, boolean capsLock) {
        if (capsLock) return word.toUpperCase();
        if (!shift || word.isEmpty()) return word;
        return Character.toUpperCase(word.charAt(0)) + word.substring(1);
    }

    /** Gives a dictionary word the capitals of what was typed. */
    public static String matchCase(String word, String typed) {
        if (word.equals("i") || word.startsWith("i'")) return "I" + word.substring(1);
        if (typed.isEmpty() || !Character.isUpperCase(typed.charAt(0))) return word;
        if (typed.length() > 1 && typed.equals(typed.toUpperCase())) return word.toUpperCase();
        return Character.toUpperCase(word.charAt(0)) + word.substring(1);
    }
}
