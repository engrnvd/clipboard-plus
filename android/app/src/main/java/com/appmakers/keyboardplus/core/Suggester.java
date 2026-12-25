package com.appmakers.keyboardplus.core;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Ranks words by what was written before them, from the counts that come with
 * the app and the user's own habits. Contexts are those of TextRules.context.
 */
public final class Suggester {
    /** How many times' use the app's own counts are worth. */
    private static final double TRUST = 20;
    private final Dictionary dictionary;
    private final NextWords nextWords;
    private final UserWords learned;
    private List<String> common;

    public Suggester(Dictionary dictionary, NextWords nextWords, UserWords learned) {
        this.dictionary = dictionary;
        this.nextWords = nextWords;
        this.learned = learned;
    }

    /** Words being ranked. Capitals do not tell words apart. */
    private final class Ranking {
        final Map<String, Double> scores = new HashMap<>();
        /** The user's own spelling, where it is more than a one-off. */
        final Map<String, String> spelling = new HashMap<>();

        void add(String word, double score) {
            scores.merge(word.toLowerCase(), score, Double::sum);
        }

        void addLearned(Map<String, Integer> found, double worth) {
            Map<String, Integer> most = new HashMap<>();
            for (Map.Entry<String, Integer> entry : found.entrySet()) {
                String word = entry.getKey(), lower = word.toLowerCase();
                int times = entry.getValue();
                // Once may have been a slip of the finger.
                add(word, (times - 0.8) * worth);
                if (times > most.getOrDefault(lower, 0)) {
                    most.put(lower, times);
                    if (times > 1 || dictionary.find(lower) < 0) spelling.put(lower, word);
                }
            }
        }

        List<String> best(int limit) {
            List<String> words = new ArrayList<>(scores.keySet());
            words.sort((a, b) -> {
                int order = Double.compare(scores.get(b), scores.get(a));
                return order != 0 ? order : a.compareTo(b);
            });
            List<String> best = new ArrayList<>();
            for (String word : words.subList(0, Math.min(limit, words.size()))) {
                best.add(TextRules.matchCase(spelling.getOrDefault(word, word), ""));
            }
            return best;
        }
    }

    private int number(String word) {
        if (word == null) return -1;
        return word.isEmpty() ? dictionary.size() : dictionary.find(word.toLowerCase());
    }

    private NextWords.Context after(String[] context) {
        return nextWords.after(number(context[0]), number(context[1]));
    }

    private void addHabits(Ranking ranking, String[] context, String prefix) {
        if (context[1] == null) return;
        ranking.addLearned(learned.after(null, context[1], prefix), 1 / TRUST);
        if (context[0] != null) ranking.addLearned(learned.after(context[0], context[1], prefix), 2 / TRUST);
    }

    /** The likeliest next words, best first. */
    public List<String> next(String[] context, int limit) {
        Ranking ranking = new Ranking();
        NextWords.Context after = after(context);
        for (int i = 0; i < after.size(); i++) {
            int word = after.word(i);
            ranking.scores.put(dictionary.word(word), after.probability(word, dictionary.weight(word)));
        }
        addHabits(ranking, context, "");
        // Hardly ever meant, even if it was once typed.
        if (context[1] != null) ranking.scores.remove(context[1].toLowerCase());
        List<String> best = ranking.best(limit);
        if (common == null) common = dictionary.completions("", 8);
        for (String word : common) {
            String shown = TextRules.matchCase(word, "");
            if (best.size() < limit && !best.contains(shown) && !word.equalsIgnoreCase(context[1])) best.add(shown);
        }
        return best;
    }

    /** What a word being typed may become, best first, without the word itself. */
    public List<String> completions(String typed, String[] context, String alphabet, int limit) {
        String prefix = typed.toLowerCase();
        Ranking ranking = new Ranking();
        NextWords.Context after = after(context);
        List<String> candidates = dictionary.completions(prefix, 8);
        for (int i = 0; i < after.size(); i++) {
            String word = dictionary.word(after.word(i));
            if (word.startsWith(prefix)) candidates.add(word);
        }
        for (String word : candidates) {
            int number = dictionary.find(word);
            ranking.scores.put(word, after.probability(number, dictionary.weight(number)));
        }
        Map<String, Integer> own = learned.completions(prefix);
        ranking.addLearned(own, 0.001);
        addHabits(ranking, context, prefix);
        ranking.scores.remove(prefix);

        List<String> found = new ArrayList<>();
        for (String word : ranking.best(limit)) found.add(TextRules.matchCase(word, typed));
        String fixed = correction(typed, context, alphabet);
        if (fixed != null) {
            fixed = TextRules.matchCase(fixed, typed);
            found.remove(fixed);
            // The user's own words are not mistakes.
            boolean mine = !found.isEmpty() && own.keySet().stream().anyMatch(found.get(0)::equalsIgnoreCase);
            found.add(mine ? 1 : 0, fixed);
        }
        found.remove(typed);
        return found.subList(0, Math.min(limit, found.size()));
    }

    /** The lower-case word that was probably meant, or null to leave it as typed. */
    public String correction(String typed, String[] context, String alphabet) {
        if (learned.count(typed) > 1) return null;
        return dictionary.correction(typed.toLowerCase(), alphabet, after(context));
    }

    /**
     * Learns that a suggested next word was tapped, but not what it followed. It
     * was already on offer there, and would otherwise keep itself on offer.
     */
    public void learnTapped(String word) {
        learn(new String[2], word);
    }

    public void learn(String[] context, String word) {
        String lower = word.toLowerCase();
        // A capital that only marks the start of a sentence is not part of the word.
        if ("".equals(context[1]) && dictionary.find(lower) >= 0 && learned.count(word) <= learned.count(lower)
                && word.substring(1).equals(lower.substring(1))) {
            word = TextRules.matchCase(lower, "");
        }
        learned.learn(context[0], context[1], word);
    }
}
