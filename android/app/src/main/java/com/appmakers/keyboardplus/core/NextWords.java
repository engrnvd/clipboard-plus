package com.appmakers.keyboardplus.core;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.Arrays;

/**
 * Which words tend to follow which, read straight from the bytes of the file that
 * tools/make_next.py writes and describes. Words are numbered as in the dictionary.
 */
public final class NextWords {
    /** How much the last two words, the last one, and how common a word is each count. */
    private static final double BOTH = 0.5, LAST = 0.3, ALONE = 0.2;

    private final ByteBuffer data;
    /** The size of the dictionary, and the number of the start of a sentence. */
    private final int start;
    private final float slope, base;
    private final int singles, contexts, doubles, firsts, words, costs;

    public static final NextWords EMPTY = new NextWords();

    private NextWords() {
        data = null;
        start = singles = contexts = doubles = firsts = words = costs = 0;
        slope = 0.066f;
        base = -20;
    }

    private NextWords(ByteBuffer data) {
        this.data = data;
        start = data.getInt(0);
        int count = data.getInt(4);
        slope = data.getFloat(8);
        base = data.getFloat(12);
        singles = 16;
        contexts = singles + 4 * (start + 2);
        doubles = contexts + 4 * (start + 2);
        firsts = doubles + 4 * (count + 1);
        words = firsts + 2 * count;
        costs = words + 2 * data.getInt(doubles + 4 * count);
    }

    public static NextWords load(InputStream in, int dictionarySize) throws IOException {
        // An asset knows its whole size, so this is read without copying.
        byte[] bytes = new byte[Math.max(1024, in.available())];
        int size = 0;
        while (true) {
            if (size == bytes.length) {
                int more = in.read();
                if (more < 0) break;
                bytes = Arrays.copyOf(bytes, size * 2);
                bytes[size++] = (byte) more;
            }
            int read = in.read(bytes, size, bytes.length - size);
            if (read < 0) break;
            size += read;
        }
        NextWords loaded = new NextWords(ByteBuffer.wrap(bytes, 0, size));
        if (loaded.start != dictionarySize) throw new IOException("Made for another dictionary");
        return loaded;
    }

    /** What may follow two words. Each is a dictionary number, -1 if unknown, or the dictionary's size for a start. */
    public Context after(int first, int last) {
        return new Context(first, last);
    }

    public final class Context {
        private int bothFrom, bothTo, lastFrom, lastTo;

        private Context(int first, int last) {
            if (data == null || last < 0) return;
            lastFrom = data.getInt(singles + 4 * last);
            lastTo = data.getInt(singles + 4 * last + 4);
            if (first < 0) return;
            int low = data.getInt(contexts + 4 * last), end = data.getInt(contexts + 4 * last + 4), high = end;
            while (low < high) {
                int middle = (low + high) >>> 1;
                if (first(middle) < first) low = middle + 1;
                else high = middle;
            }
            if (low == end || first(low) != first) return;
            bothFrom = data.getInt(doubles + 4 * low);
            bothTo = data.getInt(doubles + 4 * low + 4);
        }

        private int first(int context) {
            return data.getShort(firsts + 2 * context) & 0xffff;
        }

        /** How many followers are listed; some may be there twice. */
        public int size() {
            return bothTo - bothFrom + lastTo - lastFrom;
        }

        public int word(int i) {
            int both = bothTo - bothFrom;
            return wordAt(i < both ? bothFrom + i : lastFrom + i - both);
        }

        private int wordAt(int entry) {
            return data.getShort(words + 2 * entry) & 0xffff;
        }

        private double listed(int from, int to, int word) {
            for (int i = from; i < to; i++) {
                if (wordAt(i) == word) return Math.pow(2, (data.get(costs + i) & 0xff) / -16.0);
            }
            return 0;
        }

        private double following(int word) {
            double last = listed(lastFrom, lastTo, word);
            return bothFrom == bothTo ? (BOTH + LAST) * last : BOTH * listed(bothFrom, bothTo, word) + LAST * last;
        }

        /** How likely the word is here, given its weight in the dictionary. */
        public double probability(int word, int weight) {
            return following(word) + ALONE * Math.exp(slope * weight + base);
        }

        /** What fitting here adds to a word's weight, 0 to 40, when choosing between corrections. */
        int fit(int word) {
            double likely = following(word);
            return likely == 0 ? 0 : (int) Math.max(0, 40 + 3 * Math.log(likely) / Math.log(2));
        }
    }
}
