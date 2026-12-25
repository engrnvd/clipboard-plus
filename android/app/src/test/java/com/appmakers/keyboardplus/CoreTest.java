package com.appmakers.keyboardplus;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import com.appmakers.keyboardplus.core.Deleted;
import com.appmakers.keyboardplus.core.Dictionary;
import com.appmakers.keyboardplus.core.EmojiSearch;
import com.appmakers.keyboardplus.core.NextWords;
import com.appmakers.keyboardplus.core.PinnedMatch;
import com.appmakers.keyboardplus.core.Suggester;
import com.appmakers.keyboardplus.core.TextRules;
import com.appmakers.keyboardplus.core.UserWords;
import com.appmakers.keyboardplus.sync.PairInfo;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.Arrays;
import org.junit.Test;

public class CoreTest {
    private static Dictionary load(String code) throws IOException {
        try (InputStream in = new FileInputStream("src/main/assets/dict/" + code + ".txt")) {
            return Dictionary.load(in);
        }
    }

    private static Suggester suggester(String code, UserWords learned) throws IOException {
        Dictionary dictionary = load(code);
        try (InputStream in = new FileInputStream("src/main/assets/next/" + code + ".bin")) {
            return new Suggester(dictionary, NextWords.load(in, dictionary.size()), learned);
        }
    }

    private static UserWords nothingLearned() throws IOException {
        File file = File.createTempFile("learned", ".tsv");
        file.delete();
        return new UserWords(file);
    }

    private static String[] after(String before) {
        return TextRules.context(before);
    }

    @Test
    public void everyDictionaryIsSortedForSearching() throws IOException {
        for (Language language : Language.ALL) {
            Dictionary dictionary = load(language.code);
            String text = new String(java.nio.file.Files.readAllBytes(
                    new File("src/main/assets/dict/" + language.code + ".txt").toPath()), "UTF-8");
            for (String line : text.split("\n")) {
                String word = line.substring(0, line.indexOf('\t'));
                assertTrue(language.code + " " + word, dictionary.weight(word) > 0);
            }
        }
    }

    private static String correct(String typed) throws IOException {
        return suggester("en", nothingLearned()).correction(typed, after(""), Language.ALL[0].alphabet());
    }

    @Test
    public void everyLanguageHasNextWords() throws IOException {
        for (Language language : Language.ALL) {
            Suggester suggester = suggester(language.code, nothingLearned());
            assertEquals(language.code, 3, suggester.next(after(""), 3).size());
            assertEquals(language.code, 3, suggester.next(new String[] {null, null}, 3).size());
        }
    }

    @Test
    public void readsTheContext() {
        assertEquals("[are, you]", Arrays.toString(after("How are you ")));
        assertEquals("[are, you]", Arrays.toString(after("How are you do")));
        assertEquals("[, You]", Arrays.toString(after("Yes. You ")));
        assertEquals("[null, ]", Arrays.toString(after("Well, ")));
        assertEquals("[null, ]", Arrays.toString(after("")));
        assertEquals("[null, ]", Arrays.toString(after("done\n")));
        assertEquals("[null, null]", Arrays.toString(after("at 5 ")));
        assertEquals("[null, more]", Arrays.toString(after("5 more ")));
    }

    @Test
    public void suggestsByContext() throws IOException {
        UserWords learned = nothingLearned();
        Suggester english = suggester("en", learned);
        String alphabet = Language.ALL[0].alphabet();
        assertTrue(english.next(after("You "), 6).containsAll(Arrays.asList("know", "have", "are")));
        assertEquals("doing", english.next(after("What are you "), 3).get(0));
        assertTrue(english.next(after(""), 3).contains("I"));
        assertEquals("are", english.completions("a", after("how a"), alphabet, 3).get(0));
        assertEquals("Thank", english.completions("Than", after("Than"), alphabet, 3).get(0));
        assertEquals("ہیں", suggester("ur", learned).next(after("آپ کیسے "), 3).get(0));
        // Once is not yet a habit.
        english.learn(after("you "), "the");
        assertEquals("know", english.next(after("you "), 3).get(0));
        for (int i = 0; i < 4; i++) english.learn(after("you "), "the");
        assertEquals("the", english.next(after("you "), 3).get(0));
    }

    @Test
    public void forgetsWhatPoorSuggestionsTaught() throws IOException {
        File file = File.createTempFile("learned", ".tsv");
        java.nio.file.Files.write(file.toPath(), "you\t50\nyou I\t9\nyou you\t9\nNaveed\t3\n".getBytes("UTF-8"));
        UserWords learned = new UserWords(file);
        file.delete();
        assertEquals(3, learned.count("Naveed"));
        Suggester english = suggester("en", learned);
        assertEquals("[know, don't, have]", english.next(after("You "), 3).toString());
        for (int i = 0; i < 20; i++) {
            english.learnTapped("I");
            english.learn(after("you "), "you");
        }
        assertEquals("[know, don't, have]", english.next(after("You "), 3).toString());
    }

    @Test
    public void learnsHowSentencesStart() throws IOException {
        UserWords learned = nothingLearned();
        Suggester english = suggester("en", learned);
        for (int i = 0; i < 9; i++) english.learn(after(""), "Hello");
        assertEquals("hello", english.next(after("Bye. "), 3).get(0));
        assertEquals(0, learned.count("Hello"));
        // The capital is part of a name that is also written so elsewhere.
        english.learn(after("dear "), "Rose");
        english.learn(after(""), "Rose");
        assertEquals(2, learned.count("Rose"));
        // The user's own words are left alone.
        english.learn(after("my "), "helo");
        english.learn(after("my "), "helo");
        assertNull(english.correction("helo", after(""), Language.ALL[0].alphabet()));
    }

    @Test
    public void predictsAndCorrects() throws IOException {
        Dictionary english = load("en");
        assertEquals("the", english.completions("th", 30).stream().filter("the"::equals).findFirst().orElse(null));
        assertEquals("the", correct("teh"));
        assertEquals("don't", correct("dont"));
        assertNull(correct("the"));
        assertEquals("hello", correct("helo"));
        assertNull(correct("xqzvk"));
        assertNotNull(load("ur").completions("م", 3).get(0));
    }

    @Test
    public void findsEmoji() throws IOException {
        EmojiSearch emoji = new EmojiSearch();
        for (String line : java.nio.file.Files.readAllLines(new File("src/main/assets/emoji.txt").toPath(),
                java.nio.charset.StandardCharsets.UTF_8)) {
            emoji.add(line);
        }
        assertEquals("😊", emoji.exact("smile"));
        assertEquals("😊", emoji.exact("Smile"));
        assertEquals("🐕", emoji.exact("dog"));
        assertNull(emoji.exact("the"));
        assertNull(emoji.exact("xqzvk"));
        assertEquals("😊", emoji.search("smi", 30).get(0));
        assertTrue(emoji.search("thumbs_up", 30).contains("👍"));
        assertTrue(emoji.search("flag pakis", 30).contains("🇵🇰"));
        assertEquals(30, emoji.search("face", 30).size());
        assertTrue(emoji.search("", 30).isEmpty());
    }

    @Test
    public void colonAsksForEmoji() {
        assertEquals("", TextRules.emojiQuery(":"));
        assertEquals("smi", TextRules.emojiQuery("hi :smi"));
        assertEquals("thumbs_up", TextRules.emojiQuery("😊:thumbs_up"));
        assertNull(TextRules.emojiQuery("note:"));
        assertNull(TextRules.emojiQuery("10:30"));
        assertNull(TextRules.emojiQuery(":) "));
        assertNull(TextRules.emojiQuery("smile"));
    }

    @Test
    public void deletionsCoverOnlyEarlierCopies() throws Exception {
        byte[] text = Deleted.digest(false, "abc".getBytes("UTF-8"));
        Deleted here = new Deleted();
        here.add(text, 1000);
        // The same record, after crossing to another device.
        Deleted there = new Deleted();
        there.decode(here.encode(1500), 9500);
        assertTrue(there.covers(text, 9000));
        assertTrue(!there.covers(text, 9001));
        assertTrue(!there.covers(Deleted.digest(true, "abc".getBytes("UTF-8")), 0));
        assertTrue(there.remove(text));
        assertTrue(there.isEmpty());
    }

    @Test
    public void typingRules() {
        assertEquals("wor", TextRules.currentWord("hello wor"));
        assertEquals("hello", TextRules.context("hello wor")[1]);
        assertEquals("क्या", TextRules.currentWord("अरे क्या"));
        assertTrue(TextRules.startsSentence(""));
        assertTrue(TextRules.startsSentence("Done. "));
        assertTrue(!TextRules.startsSentence("www."));
        assertTrue(TextRules.canEndSentence("word "));
        assertTrue(!TextRules.canEndSentence("word. "));
        assertEquals("Hello", TextRules.matchCase("hello", "He"));
        assertEquals("HELLO", TextRules.matchCase("hello", "HE"));
        assertEquals("I'm", TextRules.matchCase("i'm", "i"));
        assertEquals("hello", TextRules.applyShift("hello", false, false));
        assertEquals("Hello", TextRules.applyShift("hello", true, false));
        assertEquals("HELLO", TextRules.applyShift("Hello", true, true));
    }

    private static String pin(String before) {
        PinnedMatch match = PinnedMatch.find(before,
                Arrays.asList("12 Main Street, Springfield", "me@example.com", "Main office"));
        return match == null ? null : match.typed + " " + match.entry;
    }

    @Test
    public void findsThePinnedEntryBeingTyped() {
        assertEquals("2 me@example.com", pin("write to me"));
        assertEquals("5 me@example.com", pin("(ME@ex"));
        assertEquals("4 Main office", pin("main")); // the start of an entry comes first
        assertEquals("8 12 Main Street, Springfield", pin("at Main Str"));
        assertEquals("5 Main office", pin("Main "));
        assertEquals("6 12 Main Street, Springfield", pin("spring"));
        assertNull(pin("m"));
        assertNull(pin("street "));
        assertNull(pin("pringfield")); // not the start of a word
        assertNull(pin("Main office")); // already there
        StringBuilder text = new StringBuilder();
        for (int i = 0; i < 40; i++) text.append("word").append(i).append(' ');
        String entry = text + "end";
        String before = entry.substring(entry.length() - PinnedMatch.WINDOW);
        assertNull(PinnedMatch.find(before, Arrays.asList(entry)));
        assertNull(PinnedMatch.find("", Arrays.asList("")));
    }

    @Test
    public void learnsTheNextWord() throws IOException {
        File file = File.createTempFile("learned", ".tsv");
        UserWords words = new UserWords(file);
        words.learn(null, "good", "morning");
        words.learn("a", "Good", "morning");
        words.learn("", "good", "night");
        words.save();
        UserWords again = new UserWords(file);
        assertEquals(2, (int) again.after(null, "Good", "").get("morning"));
        assertEquals("{morning=1}", again.after("a", "good", "").toString());
        assertEquals("{night=1}", again.after("", "good", "n").toString());
        assertEquals("{morning=2}", again.completions("Mor").toString());
        assertTrue(again.completions("nig").isEmpty()); // only seen once
        again.clear();
        assertTrue(again.completions("mor").isEmpty());
        again.save();
        assertTrue(!file.exists());
        file.delete();
    }

    @Test
    public void readsPairingCodesForLocalAddressesOnly() {
        String key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        String base = "keyboardplus://pair?v=1&id=ab&key=" + key + "&port=47821&name=PC&hosts=";
        PairInfo info = PairInfo.parse(base + "192.168.1.5,8.8.8.8,evil.example");
        assertEquals("[192.168.1.5]", info.hosts.toString());
        assertEquals(32, info.key.length);
        assertNull(PairInfo.parse(base + "8.8.8.8"));
        assertNull(PairInfo.parse("https://example.com"));
        assertNull(PairInfo.parse(null));
    }
}
