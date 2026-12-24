package com.appmakers.keyboardplus;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.graphics.Point;
import android.inputmethodservice.InputMethodService;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.InputType;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputContentInfo;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;
import com.appmakers.keyboardplus.core.Dictionary;
import com.appmakers.keyboardplus.core.TextRules;
import com.appmakers.keyboardplus.core.UserWords;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;

public final class KeyboardService extends InputMethodService implements KeyboardView.Listener, Panels.Listener {
    private static final String CLIPBOARD = "clipboard", EMOJI = "emoji";

    private final Handler main = new Handler(Looper.getMainLooper());
    private SharedPreferences prefs;
    private Sync sync;
    private Palette palette;
    private Language language;
    private Dictionary dictionary = Dictionary.EMPTY;
    private String dictionaryCode = "";
    /** The navigation bar height the system told the window about. */
    private int inset;
    /** The dictionary's most used words, offered when there is nothing to go on. */
    private List<String> common;
    private UserWords learned;

    private KeyboardView keys;
    private FrameLayout content;
    private View panel;
    private final TextView[] suggestions = new TextView[3];
    private TextView syncButton;

    /** What tapping each suggestion inserts, or null. */
    private final String[] offered = new String[3];
    /** False in password fields and the like. */
    private boolean predicting;
    private boolean plainText;
    private long lastSpace;
    private boolean autoSpaced;
    /** The word before and after the last autocorrection, while it can be undone. */
    private String typedWord, correctedWord;

    @Override
    public void onCreate() {
        super.onCreate();
        prefs = Prefs.get(this);
        learned = new UserWords(new File(getFilesDir(), "learned.tsv"));
        sync = Sync.get(this);
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    @Override
    public View onCreateInputView() {
        palette = Palette.of(this);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(palette.background);

        LinearLayout toolbar = new LinearLayout(this);
        addTool(toolbar, "📋", v -> toggle(CLIPBOARD));
        addTool(toolbar, "☺", v -> toggle(EMOJI));
        addTool(toolbar, "🌐", v -> onSwitchLanguage(1));
        syncButton = addTool(toolbar, "⇄", v -> open(MainActivity.class));
        addTool(toolbar, "⚙", v -> open(SettingsActivity.class));
        root.addView(toolbar, ViewGroup.LayoutParams.MATCH_PARENT, dp(42));

        LinearLayout strip = new LinearLayout(this);
        for (int i = 0; i < 3; i++) {
            final int at = i;
            suggestions[i] = Panels.button(this, "", palette.ink, v -> choose(at));
            suggestions[i].setTextSize(18);
            suggestions[i].setSingleLine();
            strip.addView(suggestions[i], new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1));
        }
        root.addView(strip, ViewGroup.LayoutParams.MATCH_PARENT, dp(42));

        keys = new KeyboardView(this, this);
        content = new FrameLayout(this);
        content.addView(keys, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        root.addView(content, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        panel = null;

        // Keep clear of the system's navigation bar. Some phones report no inset
        // for it and draw its buttons over the keyboard, so also measure.
        View view = root;
        view.setOnApplyWindowInsetsListener((v, insets) -> {
            inset = Build.VERSION.SDK_INT >= 30
                    ? insets.getInsets(WindowInsets.Type.navigationBars()).bottom
                    : insets.getSystemWindowInsetBottom();
            v.post(() -> clearNavigationBar(v));
            return insets;
        });
        view.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> v.post(() -> clearNavigationBar(v)));
        view.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override
            public void onViewAttachedToWindow(View v) {
                v.requestApplyInsets();
            }

            @Override
            public void onViewDetachedFromWindow(View v) {}
        });

        sync.onChange = this::syncChanged;
        configure();
        return root;
    }

    /** The system's back and switcher buttons must be dark on a light keyboard. */
    private void tintNavigationButtons() {
        if (Build.VERSION.SDK_INT < 30 || getWindow().getWindow() == null) return;
        WindowInsetsController bars = getWindow().getWindow().getInsetsController();
        if (bars == null) return;
        boolean night = (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)
                == Configuration.UI_MODE_NIGHT_YES;
        int light = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        bars.setSystemBarsAppearance(night ? 0 : light, light);
    }

    /** Pads the keyboard by however much of it the navigation buttons would cover. */
    private void clearNavigationBar(View view) {
        if (!view.isAttachedToWindow() || view.getHeight() == 0) return;
        int needed = Math.max(inset, navigationBarHeight());
        int[] at = new int[2];
        view.getLocationOnScreen(at);
        WindowManager windows = (WindowManager) getSystemService(WINDOW_SERVICE);
        int screen;
        if (Build.VERSION.SDK_INT >= 30) {
            screen = windows.getMaximumWindowMetrics().getBounds().height();
        } else {
            Point size = new Point();
            windows.getDefaultDisplay().getRealSize(size);
            screen = size.y;
        }
        // How far the keyboard reaches into the bottom strip of the screen.
        int overlap = at[1] + view.getHeight() - (screen - needed);
        int padding = Math.max(inset, Math.min(needed, overlap));
        if (padding != view.getPaddingBottom()) view.setPadding(0, 0, 0, padding);
    }

    /** The height of the strip that holds the back and keyboard switcher buttons. */
    private int navigationBarHeight() {
        Resources system = Resources.getSystem();
        int mode = system.getIdentifier("config_navBarInteractionMode", "integer", "android");
        // With gestures the buttons sit in a taller strip than the gesture bar.
        boolean gestures = mode != 0 && system.getInteger(mode) == 2;
        String name = gestures && Build.VERSION.SDK_INT >= 33
                ? "navigation_bar_frame_height" : "navigation_bar_height";
        int id = system.getIdentifier(name, "dimen", "android");
        return id == 0 ? 0 : system.getDimensionPixelSize(id);
    }

    private TextView addTool(LinearLayout bar, String label, View.OnClickListener click) {
        TextView tool = Panels.button(this, label, palette.ink, click);
        tool.setTextSize(19);
        tool.setGravity(Gravity.CENTER);
        bar.addView(tool, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1));
        return tool;
    }

    private void open(Class<?> screen) {
        startActivity(new Intent(this, screen).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }

    private void configure() {
        String[] enabled = Prefs.languages(prefs);
        String code = prefs.getString(Prefs.LANGUAGE, enabled[0]);
        boolean listed = false;
        for (String c : enabled) listed |= c.equals(code);
        language = Language.of(listed ? code : enabled[0]);
        keys.configure(prefs, language, enabled.length > 1 ? "‹  " + language.name + "  ›" : language.name);
        loadDictionary(language.code);
    }

    private void loadDictionary(String code) {
        if (code.equals(dictionaryCode)) return;
        dictionaryCode = code;
        dictionary = Dictionary.EMPTY;
        common = null;
        new Thread(() -> {
            try (InputStream in = getAssets().open("dict/" + code + ".txt")) {
                Dictionary loaded = Dictionary.load(in);
                main.post(() -> {
                    if (!code.equals(dictionaryCode)) return;
                    dictionary = loaded;
                    common = null;
                    suggest();
                });
            } catch (IOException e) {
                throw new IllegalStateException(e); // Part of the app itself.
            }
        }).start();
    }

    @Override
    public void onStartInputView(EditorInfo info, boolean restarting) {
        tintNavigationButtons();
        super.onStartInputView(info, restarting);
        closePanel();
        configure();
        int type = info.inputType & InputType.TYPE_MASK_CLASS;
        int variation = info.inputType & InputType.TYPE_MASK_VARIATION;
        boolean password = variation == InputType.TYPE_TEXT_VARIATION_PASSWORD
                || variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                || variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
                || (type == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD);
        boolean address = variation == InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
                || variation == InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS
                || variation == InputType.TYPE_TEXT_VARIATION_URI;
        plainText = type == InputType.TYPE_CLASS_TEXT && !password && !address;
        predicting = plainText && (info.imeOptions & EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) == 0;
        boolean digits = type == InputType.TYPE_CLASS_NUMBER || type == InputType.TYPE_CLASS_PHONE
                || type == InputType.TYPE_CLASS_DATETIME;
        keys.showPage(digits ? 1 : 0);
        String enter = "⏎";
        if ((info.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0) {
            switch (info.imeOptions & EditorInfo.IME_MASK_ACTION) {
                case EditorInfo.IME_ACTION_SEARCH: enter = "🔍"; break;
                case EditorInfo.IME_ACTION_SEND: enter = "➤"; break;
                case EditorInfo.IME_ACTION_GO:
                case EditorInfo.IME_ACTION_NEXT: enter = "→"; break;
                case EditorInfo.IME_ACTION_DONE: enter = "✓"; break;
                default: break;
            }
        }
        keys.setEnterLabel(enter);
        forget();
        autoShift();
        suggest();
        sync.kick();
        syncChanged();
    }

    @Override
    public void onFinishInputView(boolean finishing) {
        learned.save();
        super.onFinishInputView(finishing);
    }

    @Override
    public boolean onEvaluateFullscreenMode() {
        return false; // Keep the app visible in landscape.
    }

    @Override
    public void onUpdateSelection(int oldStart, int oldEnd, int newStart, int newEnd, int composingStart,
            int composingEnd) {
        super.onUpdateSelection(oldStart, oldEnd, newStart, newEnd, composingStart, composingEnd);
        if (keys == null) return;
        autoShift();
        suggest();
    }

    private void syncChanged() {
        if (syncButton == null) return;
        syncButton.setTextColor(sync.isConnected() ? palette.accent : palette.muted);
        // A new clip should appear in an open history.
        if (panel != null && CLIPBOARD.equals(panel.getTag())) show(CLIPBOARD);
    }

    private void forget() {
        typedWord = correctedWord = null;
        autoSpaced = false;
        lastSpace = 0;
    }

    private String before() {
        InputConnection input = getCurrentInputConnection();
        CharSequence text = input == null ? null : input.getTextBeforeCursor(64, 0);
        return text == null ? "" : text.toString();
    }

    private void autoShift() {
        if (keys.isCapsLock() || keys.page() != 0) return;
        EditorInfo info = getCurrentInputEditorInfo();
        boolean wanted = info != null && plainText && language.hasCapitals()
                && Prefs.is(prefs, Prefs.AUTO_CAPITALIZE) && TextRules.startsSentence(before());
        keys.setShift(wanted, false);
    }

    private void suggest() {
        if (suggestions[0] == null) return;
        String before = before();
        String word = TextRules.currentWord(before);
        List<String> found = new ArrayList<>();
        String emoji = null;
        if (predicting && !word.isEmpty()) {
            String lower = word.toLowerCase();
            for (String mine : learned.completions(word, 2)) add(found, TextRules.matchCase(mine, word));
            String fixed = dictionary.correction(lower, language.alphabet());
            if (fixed != null) add(found, TextRules.matchCase(fixed, word));
            for (String next : dictionary.completions(lower, 4)) add(found, TextRules.matchCase(next, word));
            if (Prefs.is(prefs, Prefs.EMOJI_PREDICTIONS)) emoji = Emoji.forWord(word);
            found.remove(word);
            // Left: what was typed. Middle: the best guess. Right: another.
            offer(0, word);
            offer(1, found.isEmpty() ? null : found.get(0));
            offer(2, emoji != null ? emoji : found.size() > 1 ? found.get(1) : null);
            return;
        }
        if (predicting) {
            String previous = TextRules.previousWord(before);
            for (String next : learned.next(previous, 3)) add(found, next);
            if (common == null) common = dictionary.completions("", 3);
            for (String word2 : common) add(found, TextRules.matchCase(word2, ""));
            if (Prefs.is(prefs, Prefs.EMOJI_PREDICTIONS)) emoji = Emoji.forWord(previous);
        }
        offer(1, found.size() > 0 ? found.get(0) : null);
        offer(0, found.size() > 1 ? found.get(1) : null);
        offer(2, emoji != null ? emoji : found.size() > 2 ? found.get(2) : null);
    }

    private static void add(List<String> list, String word) {
        if (!list.contains(word)) list.add(word);
    }

    private void offer(int at, String word) {
        offered[at] = word;
        suggestions[at].setText(word == null ? "" : word);
    }

    private void choose(int at) {
        InputConnection input = getCurrentInputConnection();
        String chosen = offered[at];
        if (input == null || chosen == null) return;
        String before = before();
        String word = TextRules.currentWord(before);
        boolean isEmoji = !TextRules.isWordChar(chosen.codePointAt(0));
        input.beginBatchEdit();
        if (isEmoji) {
            input.commitText(word.isEmpty() ? chosen : " " + chosen, 1);
        } else {
            input.deleteSurroundingText(word.length(), 0);
            input.commitText(chosen + " ", 1);
            learned.learn(TextRules.previousWord(before), chosen);
            autoSpaced = true;
        }
        input.endBatchEdit();
        typedWord = correctedWord = null;
    }

    @Override
    public void onText(String text) {
        InputConnection input = getCurrentInputConnection();
        if (input == null) return;
        if (text.equals(" ")) {
            space(input);
            return;
        }
        char first = text.charAt(0);
        typedWord = correctedWord = null;
        input.beginBatchEdit();
        if (text.length() == 1 && TextRules.isPunctuation(first) && plainText) {
            finishWord(input);
            String before = before();
            if (autoSpaced && before.endsWith(" ")) input.deleteSurroundingText(1, 0);
            boolean number = before.length() > 0 && Character.isDigit(before.charAt(before.length() - 1));
            input.commitText(text, 1);
            autoSpaced = Prefs.is(prefs, Prefs.AUTO_SPACE) && !number;
            if (autoSpaced) input.commitText(" ", 1);
        } else {
            input.commitText(text, 1);
            autoSpaced = false;
        }
        input.endBatchEdit();
        if (keys.isShifted() && !keys.isCapsLock()) keys.setShift(false, false);
    }

    /** Learns, and perhaps corrects, the word the cursor has just left. */
    private void finishWord(InputConnection input) {
        String before = before();
        String word = TextRules.currentWord(before);
        if (word.isEmpty() || !predicting) return;
        String lower = word.toLowerCase();
        if (Prefs.is(prefs, Prefs.AUTOCORRECT) && learned.completions(word, 1).indexOf(word) < 0) {
            String fixed = lower.equals("i") ? "i" : dictionary.correction(lower, language.alphabet());
            if (fixed != null) {
                String replacement = TextRules.matchCase(fixed, word);
                if (!replacement.equals(word)) {
                    input.deleteSurroundingText(word.length(), 0);
                    input.commitText(replacement, 1);
                    typedWord = word;
                    correctedWord = replacement;
                    word = replacement;
                }
            }
        }
        learned.learn(TextRules.previousWord(before), word);
    }

    private void space(InputConnection input) {
        String before = before();
        long now = SystemClock.uptimeMillis();
        input.beginBatchEdit();
        typedWord = correctedWord = null;
        if (autoSpaced && before.endsWith(" ")) {
            // The space is already there.
            autoSpaced = false;
        } else if (Prefs.is(prefs, Prefs.QUICK_PERIOD) && plainText && now - lastSpace < 700
                && TextRules.canEndSentence(before)) {
            input.deleteSurroundingText(1, 0);
            input.commitText(language.period + " ", 1);
        } else if (Prefs.is(prefs, Prefs.AUTOCORRECT) && Prefs.is(prefs, Prefs.QUICK_PREDICTION)
                && TextRules.currentWord(before).isEmpty() && before.endsWith(" ") && offered[1] != null) {
            input.commitText(offered[1] + " ", 1);
        } else {
            finishWord(input);
            input.commitText(" ", 1);
        }
        lastSpace = now;
        input.endBatchEdit();
        if (keys.page() != 0) keys.showPage(0);
    }

    @Override
    public void onKey(int code) {
        InputConnection input = getCurrentInputConnection();
        switch (code) {
            case KeyboardView.SHIFT:
                if (keys.isCapsLock()) keys.setShift(false, false);
                else keys.setShift(!keys.isShifted(), false);
                break;
            case KeyboardView.SYMBOLS: keys.showPage(1); break;
            case KeyboardView.MORE_SYMBOLS: keys.showPage(keys.page() == 1 ? 2 : 1); break;
            case KeyboardView.LETTERS: keys.showPage(0); autoShift(); break;
            case KeyboardView.EMOJI: toggle(EMOJI); break;
            case KeyboardView.SPACE: if (input != null) space(input); break;
            case KeyboardView.DELETE: delete(input); break;
            case KeyboardView.ENTER: enter(input); break;
            case KeyboardView.LEFT: move(KeyEvent.KEYCODE_DPAD_LEFT); break;
            case KeyboardView.RIGHT: move(KeyEvent.KEYCODE_DPAD_RIGHT); break;
            case KeyboardView.UP: move(KeyEvent.KEYCODE_DPAD_UP); break;
            case KeyboardView.DOWN: move(KeyEvent.KEYCODE_DPAD_DOWN); break;
            default: break;
        }
    }

    private void delete(InputConnection input) {
        if (input == null) return;
        autoSpaced = false;
        if (correctedWord != null && Prefs.is(prefs, Prefs.UNDO_AUTOCORRECT)) {
            String before = before();
            int at = before.lastIndexOf(correctedWord);
            // Only while nothing but the separator follows the correction.
            if (at >= 0 && before.length() - at - correctedWord.length() <= 2) {
                input.beginBatchEdit();
                input.deleteSurroundingText(before.length() - at, 0);
                input.commitText(typedWord, 1);
                input.endBatchEdit();
                typedWord = correctedWord = null;
                return;
            }
        }
        sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL);
    }

    private void enter(InputConnection input) {
        if (input == null) return;
        finishWord(input);
        typedWord = correctedWord = null;
        autoSpaced = false;
        int options = getCurrentInputEditorInfo().imeOptions;
        int action = options & EditorInfo.IME_MASK_ACTION;
        if ((options & EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0 && action != EditorInfo.IME_ACTION_NONE
                && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
            input.performEditorAction(action);
        } else {
            sendKeyChar('\n');
        }
    }

    private void move(int key) {
        forget();
        InputConnection input = getCurrentInputConnection();
        if (input == null) return;
        // At the ends of a field, arrows would move focus somewhere else.
        CharSequence edge = key == KeyEvent.KEYCODE_DPAD_LEFT ? input.getTextBeforeCursor(1, 0)
                : key == KeyEvent.KEYCODE_DPAD_RIGHT ? input.getTextAfterCursor(1, 0) : " ";
        if (edge != null && edge.length() > 0) sendDownUpKeyEvents(key);
    }

    @Override
    public void onCursor(int steps) {
        for (int i = 0; i < Math.abs(steps); i++) {
            move(steps < 0 ? KeyEvent.KEYCODE_DPAD_LEFT : KeyEvent.KEYCODE_DPAD_RIGHT);
        }
    }

    @Override
    public void onSwitchLanguage(int direction) {
        String[] enabled = Prefs.languages(prefs);
        int here = 0;
        for (int i = 0; i < enabled.length; i++) {
            if (enabled[i].equals(language.code)) here = i;
        }
        String next = enabled[Math.floorMod(here + direction, enabled.length)];
        prefs.edit().putString(Prefs.LANGUAGE, next).apply();
        closePanel();
        configure();
        keys.showPage(0);
        autoShift();
        suggest();
    }

    /** Opens the named panel, or closes it if it is the one showing. */
    private void toggle(String name) {
        boolean same = panel != null && name.equals(panel.getTag());
        closePanel();
        if (!same) show(name);
    }

    private void show(String name) {
        int height = keys.getHeight();
        closePanel();
        panel = name.equals(CLIPBOARD) ? Panels.clipboard(this, palette, this) : Panels.emoji(this, palette, this);
        panel.setTag(name);
        keys.setVisibility(View.INVISIBLE);
        content.addView(panel, ViewGroup.LayoutParams.MATCH_PARENT, height);
    }

    private void closePanel() {
        if (panel == null) return;
        content.removeView(panel);
        panel = null;
        keys.setVisibility(View.VISIBLE);
    }

    @Override
    public void onSyncAll() {
        String result = sync.syncAll() ? "Syncing all entries" : "Not connected to the PC";
        Toast.makeText(this, result, Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onPaste(ClipStore.Item item) {
        InputConnection input = getCurrentInputConnection();
        if (input == null) return;
        if (item.image == null) {
            input.commitText(item.text, 1);
        } else {
            pasteImage(input, ClipProvider.uri(item.image));
        }
        closePanel();
    }

    private void pasteImage(InputConnection input, Uri uri) {
        ClipDescription description = new ClipDescription("image", new String[] {"image/png"});
        for (String accepted : getCurrentInputEditorInfo().contentMimeTypes == null ? new String[0]
                : getCurrentInputEditorInfo().contentMimeTypes) {
            if (ClipDescription.compareMimeTypes("image/png", accepted)
                    && input.commitContent(new InputContentInfo(uri, description),
                            InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null)) {
                return;
            }
        }
        getSystemService(ClipboardManager.class)
                .setPrimaryClip(ClipData.newUri(getContentResolver(), "Image", uri));
        Toast.makeText(this, "Image copied. This field does not accept it directly.", Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onEmoji(String emoji) {
        InputConnection input = getCurrentInputConnection();
        if (input != null) input.commitText(emoji, 1);
    }

    @Override
    public void onDelete() {
        sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL);
    }

    @Override
    public void onClosePanel() {
        closePanel();
    }
}
