package com.appmakers.keyboardplus;

import java.util.HashMap;
import java.util.Map;

/** A keyboard layout. Rows are space-separated keys. */
public final class Language {
    public final String code;
    public final String name;
    final String[] rows;
    /** Separate characters for the shift layer, or null to use capitals. */
    final String[] shifted;
    final Map<String, String> accents = new HashMap<>();
    final String comma;
    final String period;

    private Language(String code, String name, String comma, String period, String[] rows, String[] shifted,
            String accentList) {
        this.code = code;
        this.name = name;
        this.comma = comma;
        this.period = period;
        this.rows = rows;
        this.shifted = shifted;
        // "a:àáâ e:èé" gives each key its long-press alternatives.
        for (String entry : accentList.split(" ")) {
            int colon = entry.indexOf(':');
            if (colon > 0) accents.put(entry.substring(0, colon), entry.substring(colon + 1));
        }
    }

    /** Whether keys are marked with their own alternatives, not the Latin symbols. */
    boolean letterHints() {
        return code.equals("ur");
    }

    boolean hasCapitals() {
        return shifted == null;
    }

    /** The letters used to guess spelling corrections. */
    public String alphabet() {
        String letters = String.join("", rows) + (shifted == null ? "'" : String.join("", shifted));
        // Urdu has many letters only on long-press.
        if (letterHints()) {
            for (String more : accents.values()) letters += more.replaceAll("[^\\p{L}]", "");
        }
        return letters.replace(" ", "");
    }

    private static final String[] QWERTY = {"q w e r t y u i o p", "a s d f g h j k l", "z x c v b n m"};

    public static final Language[] ALL = {
        new Language("en", "English", ",", ".", QWERTY, null,
                "e:èéêë a:àáâäæ i:ìíîï o:òóôöœ u:ùúûü c:ç n:ñ"),
        new Language("ur", "اردو", "،", "۔",
                new String[] {"ق و ع ر ت ے ء ی ہ پ", "ا س د ف گ ھ ج ک ل", "؛ \u0650 ز ش چ ط ب ن م"},
                new String[0],
                // The first of each is printed on the key.
                "ق:۱ و:ؤ۲ ع:غ۳ ر:ڑ۴ ت:ٹ۵ۃة ے:۶ۓ ء:۷أإ ی:ئ۸ ہ:ۃ۹ۂ پ:۰ "
                        + "ا:آأ س:صث د:ڈ ف:\" گ:' ھ:ح ج:خ ک:ض ل:@ "
                        + "؛:: \u0650:\u064F\u064E\u0651\u0652\u0670\u064B ز:ذ ش:ژ چ:( ط:ظض ب:ث ن:ں م:)"),
        new Language("hi", "हिन्दी", ",", "।",
                new String[] {"ौ ै ा ी ू ब ह ग द ज ड", "ो े ् ि ु प र क त च ट", "ं म न व ल स य"},
                new String[] {"औ ऐ आ ई ऊ भ ङ घ ध झ ढ", "ओ ए अ इ उ फ ऱ ख थ छ ठ", "ँ ण ऩ ळ श ष य़"},
                "ं:ँः र:ऋृ ज:ज्ञ़ क:क्ष त:त्र श:श्र"),
        new Language("es", "Español", ",", ".",
                new String[] {QWERTY[0], "a s d f g h j k l ñ", QWERTY[2]}, null,
                "e:é a:á i:í o:ó u:úü n:ñ"),
        new Language("ar", "العربية", "،", ".",
                new String[] {"ض ص ث ق ف غ ع ه خ ح ج", "ش س ي ب ل ا ت ن م ك ط", "ئ ء ؤ ر ى ة و ز ظ"},
                new String[0], "ا:أإآ د:ذ ل:لا ي:ئى و:ؤ ه:ة"),
        new Language("fr", "Français", ",", ".",
                new String[] {"a z e r t y u i o p", "q s d f g h j k l m", "w x c v b n"}, null,
                "e:éèêë a:àâæ i:îï o:ôœ u:ùûü c:ç y:ÿ"),
        new Language("bn", "বাংলা", ",", "।",
                new String[] {"ৌ ৈ া ী ূ ব হ গ দ জ ড", "ো ে ্ ি ু প র ক ত চ ট", "ং ম ন ব ল স য়"},
                new String[] {"ঔ ঐ আ ঈ ঊ ভ ঙ ঘ ধ ঝ ঢ", "ও এ অ ই উ ফ ড় খ থ ছ ঠ", "ঁ ণ ৎ ঞ শ ষ য"},
                "ং:ঃঁ র:ঋৃ"),
        new Language("pt", "Português", ",", ".",
                new String[] {QWERTY[0], "a s d f g h j k l ç", QWERTY[2]}, null,
                "a:ãáàâ e:éê i:í o:õóô u:úü c:ç"),
        new Language("ru", "Русский", ",", ".",
                new String[] {"й ц у к е н г ш щ з х", "ф ы в а п р о л д ж э", "я ч с м и т ь б ю"}, null,
                "е:ё ь:ъ"),
        new Language("id", "Indonesia", ",", ".", QWERTY, null, "e:é"),
    };

    static Language of(String code) {
        for (Language language : ALL) {
            if (language.code.equals(code)) return language;
        }
        return ALL[0];
    }
}
