package com.appmakers.keyboardplus;

import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.graphics.RectF;
import android.os.Handler;
import android.os.Looper;
import android.view.HapticFeedbackConstants;
import android.view.MotionEvent;
import android.view.View;
import java.util.ArrayList;
import java.util.List;

/** Draws the keys and turns touches into key presses. One view, no child objects per key. */
final class KeyboardView extends View {
    static final int TEXT = 0, SHIFT = 1, DELETE = 2, SYMBOLS = 3, LETTERS = 4, EMOJI = 5, SPACE = 6,
            ENTER = 7, LEFT = 8, RIGHT = 9, UP = 10, DOWN = 11, MORE_SYMBOLS = 12;

    interface Listener {
        void onText(String text);
        void onKey(int code);
        /** Holding shift has locked capitals. */
        void onCapsLock();
        /** Cursor movement by dragging on the space bar. */
        void onCursor(int steps);
        void onSwitchLanguage(int direction);
    }

    private static final class Key {
        final int code;
        final String label;
        String hint;
        /** What holding the key offers, the one to insert by default first. */
        String alternates = "";
        final float weight;
        final RectF area = new RectF();

        Key(int code, String label, float weight) {
            this.code = code;
            this.label = label;
            this.weight = weight;
        }
    }

    private static final class Row {
        final List<Key> keys = new ArrayList<>();
        final float height;
        /** Empty space at each side, in key widths. */
        float inset;

        Row(float height) {
            this.height = height;
        }

        Key add(int code, String label, float weight) {
            Key key = new Key(code, label, weight);
            keys.add(key);
            return key;
        }
    }

    /** The long-press symbols of a QWERTY board, row by row. */
    private static final String[] HINTS = {"%^~|[]<>{}", "@#&*-+=()", "_$\"':;/"};

    private final Listener listener;
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final List<Row> rows = new ArrayList<>();
    private final float density;
    private Palette palette;
    private SharedPreferences prefs;
    private Language language = Language.ALL[0];
    private int page; // 0 letters, 1 symbols, 2 more symbols
    private boolean shift, capsLock;
    private String spaceLabel = "";
    private String enterLabel = "⏎";

    private Key pressed;
    private int pointer = -1;
    private float downX, lastX;
    private boolean handled, dragging;
    /** Alternatives shown above a held key. */
    private String[] popup;
    private int popupChoice;
    /** Whether the finger has moved to choose, not just wobbled. */
    private boolean choosing;
    private final RectF popupArea = new RectF();

    KeyboardView(Context context, Listener listener) {
        super(context);
        this.listener = listener;
        density = context.getResources().getDisplayMetrics().density;
        paint.setTextAlign(Paint.Align.CENTER);
    }

    void configure(SharedPreferences prefs, Language language, String spaceLabel) {
        this.prefs = prefs;
        this.language = language;
        this.spaceLabel = spaceLabel;
        palette = Palette.of(getContext());
        rebuild();
    }

    void showPage(int page) {
        this.page = page;
        rebuild();
    }

    int page() {
        return page;
    }

    void setEnterLabel(String label) {
        enterLabel = label;
        rebuild();
    }

    boolean isShifted() {
        return shift;
    }

    boolean isCapsLock() {
        return capsLock;
    }

    void setShift(boolean on, boolean lock) {
        if (shift == on && capsLock == lock) return;
        shift = on;
        capsLock = lock;
        rebuild();
    }

    private float dp(float value) {
        return value * density;
    }

    private void rebuild() {
        if (prefs == null) return;
        cancel();
        rows.clear();
        float scale = Prefs.number(prefs, Prefs.HEIGHT) / 100f;
        if (Prefs.is(prefs, Prefs.NUMBER_ROW) || page != 0) {
            Row numbers = new Row(dp(46) * scale);
            for (char c : "1234567890".toCharArray()) numbers.add(TEXT, String.valueOf(c), 1);
            rows.add(numbers);
        }
        float height = dp(54) * scale;
        if (page == 0) letters(height);
        else symbols(height);

        Row bottom = new Row(height);
        bottom.add(page == 0 ? SYMBOLS : LETTERS, page == 0 ? "123" : "ABC", 1.15f);
        bottom.add(EMOJI, "", 1.15f);
        bottom.add(TEXT, language.comma, 1);
        bottom.add(SPACE, spaceLabel, 4.3f);
        Key period = bottom.add(TEXT, language.period, 1);
        // The pop-up opens to the left with the first of these moved to the end, so "!" ends up beside "?".
        period.alternates = language.code.equals("ur") ? "؟-؛:!" : "?;:'\"!";
        period.hint = language.code.equals("ur") ? "؟!-" : "!?";
        bottom.add(ENTER, enterLabel, 1.6f);
        rows.add(bottom);

        if (Prefs.is(prefs, Prefs.ARROWS)) {
            Row arrows = new Row(dp(40) * scale);
            arrows.add(UP, "", 1);
            arrows.add(DOWN, "", 1);
            arrows.add(LEFT, "", 1);
            arrows.add(RIGHT, "", 1);
            rows.add(arrows);
        }
        requestLayout();
        invalidate();
    }

    private void letters(float height) {
        String[] layer = shift && language.shifted != null && language.shifted.length > 0 ? language.shifted
                : language.rows;
        boolean hints = Prefs.is(prefs, Prefs.HINTS);
        for (int r = 0; r < 3; r++) {
            Row row = new Row(height);
            // Urdu has no second layer, so the space goes to letters.
            if (r == 2 && !language.letterHints()) row.add(SHIFT, capsLock ? "⇪" : "⇧", 1.4f);
            String[] keys = layer[r].split(" ");
            for (int i = 0; i < keys.length; i++) {
                String letter = keys[i];
                if (language.hasCapitals() && shift) letter = letter.toUpperCase();
                Key key = row.add(TEXT, letter, 1);
                if (language.letterHints()) {
                    String more = language.accents.get(keys[i]);
                    if (more != null) {
                        key.alternates = more;
                        if (hints) key.hint = more.substring(0, more.offsetByCodePoints(0, 1));
                    }
                    continue;
                }
                if (Prefs.is(prefs, Prefs.ACCENTS)) {
                    String accents = language.accents.get(keys[i]);
                    if (accents != null) {
                        key.alternates = language.hasCapitals() && shift ? accents.toUpperCase() : accents;
                    }
                }
                if (i < HINTS[r].length()) {
                    String symbol = String.valueOf(HINTS[r].charAt(i));
                    // The symbol printed on the key is what holding it gives.
                    key.alternates = symbol + key.alternates;
                    if (hints) key.hint = symbol;
                }
            }
            if (r == 1 && keys.length < 10) row.inset = 0.5f;
            if (r == 2) row.add(DELETE, "⌫", 1.4f);
            rows.add(row);
        }
    }

    private void symbols(float height) {
        String[] layer = page == 1
                ? new String[] {"@ # $ _ & - + ( ) /", "* \" ' : ; ! ? = %", "\\ | ~ < > { }"}
                : new String[] {"` • √ π ÷ × ¶ ∆ [ ]", "£ ¢ € ¥ ^ ° § © ®", "™ ✓ « » … – —"};
        for (int r = 0; r < 3; r++) {
            Row row = new Row(height);
            if (r == 2) row.add(MORE_SYMBOLS, page == 1 ? "=\\<" : "?123", 1.4f);
            String[] keys = layer[r].split(" ");
            for (String k : keys) row.add(TEXT, k, 1);
            if (r == 1) row.inset = 0.5f;
            if (r == 2) row.add(DELETE, "⌫", 1.4f);
            rows.add(row);
        }
    }

    @Override
    protected void onMeasure(int widthSpec, int heightSpec) {
        float height = dp(4);
        for (Row row : rows) height += row.height;
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), Math.round(height));
    }

    @Override
    protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
        arrange();
    }

    private void arrange() {
        float y = dp(2);
        for (Row row : rows) {
            float total = 2 * row.inset;
            for (Key key : row.keys) total += key.weight;
            float unit = getWidth() / total;
            float x = row.inset * unit;
            for (Key key : row.keys) {
                key.area.set(x, y, x + key.weight * unit, y + row.height);
                x += key.weight * unit;
            }
            y += row.height;
        }
    }

    @Override
    protected void onDraw(Canvas canvas) {
        if (palette == null) return;
        // Rows may have changed since the last layout pass.
        arrange();
        canvas.drawColor(palette.background);
        float large = Prefs.is(prefs, Prefs.LARGE_TEXT) ? 1.15f : 1f;
        RectF face = new RectF();
        for (Row row : rows) {
            for (Key key : row.keys) {
                face.set(key.area);
                face.inset(dp(2.5f), dp(3.5f));
                boolean arrow = key.code >= LEFT && key.code <= DOWN;
                boolean active = key.code == SHIFT && (shift || capsLock);
                int fill = active ? palette.accent : key == pressed ? palette.pressed
                        : key.code == TEXT || key.code == SPACE ? palette.key : palette.special;
                if (!arrow || key == pressed) {
                    paint.setColor(fill);
                    canvas.drawRoundRect(face, dp(7), dp(7), paint);
                }
                paint.setColor(active ? palette.onAccent : key.code == SPACE ? palette.muted : palette.ink);
                float size = key.code == TEXT ? 22 * large : key.code == SPACE ? 14 : key.code >= SYMBOLS
                        && key.code <= LETTERS ? 16 : 21;
                paint.setTextSize(dp(size));
                float offset = key.hint != null && page == 0 ? dp(4) : 0;
                if (arrow) drawArrow(canvas, key.code, face.centerX(), face.centerY());
                else if (key.code == EMOJI) drawEmojiIcon(canvas, face.centerX(), face.centerY());
                else if (key.code == SHIFT) drawShift(canvas, face.centerX(), face.centerY());
                else if (key.code == ENTER && key.label.equals("⏎")) drawEnter(canvas, face.centerX(), face.centerY());
                else drawCentered(canvas, key.label, face.centerX(), face.centerY() + offset);
                if (key.hint != null) {
                    paint.setColor(palette.muted);
                    paint.setTextSize(dp(11));
                    canvas.drawText(key.hint, face.centerX(), face.top + dp(12), paint);
                }
            }
        }
        drawPopup(canvas, large);
    }

    private void drawCentered(Canvas canvas, String text, float x, float y) {
        canvas.drawText(text, x, y - (paint.ascent() + paint.descent()) / 2, paint);
    }

    /** A chevron, so that all four arrows match whatever the phone's font. */
    private void drawArrow(Canvas canvas, int code, float x, float y) {
        stroke();
        Path path = new Path();
        path.moveTo(-dp(7), dp(3.5f));
        path.lineTo(0, -dp(3.5f));
        path.lineTo(dp(7), dp(3.5f));
        canvas.save();
        canvas.translate(x, y);
        canvas.rotate(code == UP ? 0 : code == RIGHT ? 90 : code == DOWN ? 180 : 270);
        canvas.drawPath(path, paint);
        canvas.restore();
        paint.setStyle(Paint.Style.FILL);
    }

    /** An arrow: hollow for small letters, solid for one capital, underlined for caps lock. */
    private void drawShift(Canvas canvas, float x, float y) {
        float lift = capsLock ? dp(2) : 0;
        Path arrow = new Path();
        arrow.moveTo(x, y - dp(9) - lift);
        arrow.lineTo(x + dp(9), y - lift);
        arrow.lineTo(x + dp(4.5f), y - lift);
        arrow.lineTo(x + dp(4.5f), y + dp(8) - lift);
        arrow.lineTo(x - dp(4.5f), y + dp(8) - lift);
        arrow.lineTo(x - dp(4.5f), y - lift);
        arrow.lineTo(x - dp(9), y - lift);
        arrow.close();
        stroke();
        if (shift || capsLock) paint.setStyle(Paint.Style.FILL_AND_STROKE);
        canvas.drawPath(arrow, paint);
        paint.setStyle(Paint.Style.FILL);
        if (capsLock) canvas.drawRect(x - dp(5.5f), y + dp(9), x + dp(5.5f), y + dp(11.5f), paint);
    }

    /** The bent arrow of a return key. */
    private void drawEnter(Canvas canvas, float x, float y) {
        Path path = new Path();
        path.moveTo(x + dp(9), y - dp(7));
        path.lineTo(x + dp(9), y + dp(2));
        path.lineTo(x - dp(8), y + dp(2));
        path.moveTo(x - dp(3), y - dp(3));
        path.lineTo(x - dp(8), y + dp(2));
        path.lineTo(x - dp(3), y + dp(7));
        stroke();
        canvas.drawPath(path, paint);
        paint.setStyle(Paint.Style.FILL);
    }

    private void stroke() {
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(dp(2));
        paint.setStrokeCap(Paint.Cap.ROUND);
        paint.setStrokeJoin(Paint.Join.ROUND);
    }

    /** A ":" and the toolbar's face: the key types the one to list the other. */
    private void drawEmojiIcon(Canvas canvas, float x, float y) {
        Drawable icon = getContext().getDrawable(R.drawable.ic_emoji);
        int size = (int) dp(22);
        // Centres what is seen: the colon's dots and the face, which fills 20 of the icon's 24 units.
        Rect dots = new Rect();
        paint.getTextBounds(":", 0, 1, dots);
        float margin = size / 12f, face = size - 2 * margin, gap = dp(4);
        float left = x - (dots.width() + gap + face) / 2;
        // The paint centres text on its advance width, so allow for that.
        canvas.drawText(":", left - dots.left + paint.measureText(":") / 2, y - dots.exactCenterY(), paint);
        int start = Math.round(left + dots.width() + gap - margin), top = Math.round(y - size / 2f);
        icon.setTint(palette.ink);
        icon.setBounds(start, top, start + size, top + size);
        icon.draw(canvas);
    }

    private void drawPopup(Canvas canvas, float large) {
        if (pressed == null) return;
        boolean preview = popup == null;
        if (preview && (pressed.code != TEXT || !Prefs.is(prefs, Prefs.POPUPS))) return;
        if (preview) place(1, 0);
        paint.setColor(palette.pressed);
        canvas.drawRoundRect(popupArea, dp(9), dp(9), paint);
        String[] shown = preview ? new String[] {pressed.label} : popup;
        float cell = popupArea.width() / shown.length;
        for (int i = 0; i < shown.length; i++) {
            float x = popupArea.left + cell * (i + 0.5f);
            if (!preview && i == popupChoice) {
                paint.setColor(palette.accent);
                canvas.drawRoundRect(x - cell / 2 + dp(2), popupArea.top + dp(3), x + cell / 2 - dp(2),
                        popupArea.bottom - dp(3), dp(7), dp(7), paint);
            }
            paint.setColor(!preview && i == popupChoice ? palette.onAccent : palette.ink);
            paint.setTextSize(dp(24 * large));
            drawCentered(canvas, shown[i], x, popupArea.centerY());
        }
    }

    /** Puts the given cell of the pop-up above the held key, or over it on the top row. */
    private void place(int cells, int above) {
        float width = Math.min(Math.max(pressed.area.width(), dp(40)), (float) getWidth() / cells);
        float total = width * cells;
        float left = Math.max(0, Math.min(pressed.area.centerX() - width * (above + 0.5f), getWidth() - total));
        float top = Math.max(0, pressed.area.top - dp(52));
        popupArea.set(left, top, left + total, top + dp(52));
    }

    private Key keyAt(float x, float y) {
        Key nearest = null;
        for (Row row : rows) {
            if (row.keys.isEmpty()) continue;
            RectF first = row.keys.get(0).area;
            if (y < first.top || y >= first.bottom) continue;
            for (Key key : row.keys) {
                nearest = key;
                // Gaps at the sides belong to the end keys.
                if (x < key.area.right) return key;
            }
        }
        return nearest;
    }

    private final Runnable longPress = this::onLongPress;
    private final Runnable repeat = new Runnable() {
        @Override
        public void run() {
            if (pressed == null) return;
            handled = true;
            listener.onKey(pressed.code);
            handler.postDelayed(this, 55);
        }
    };

    private static boolean repeats(int code) {
        return code == DELETE || (code >= LEFT && code <= DOWN);
    }

    private void onLongPress() {
        if (pressed == null || dragging) return;
        if (pressed.code == SHIFT) {
            handled = true;
            setShift(true, true);
            listener.onCapsLock();
        } else if (pressed.code == SPACE && Prefs.is(prefs, Prefs.CURSOR_CONTROL)) {
            dragging = true;
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
        } else if (pressed.code == TEXT && !pressed.alternates.isEmpty()) {
            popup = pressed.alternates.codePoints().mapToObj(c -> new String(Character.toChars(c)))
                    .toArray(String[]::new);
            popupChoice = 0;
            choosing = false;
            if (pressed.area.centerX() > getWidth() / 2f) {
                // The pop-up opens to the left here, so the default goes last to stay above the finger.
                popupChoice = popup.length - 1;
                String first = popup[0];
                System.arraycopy(popup, 1, popup, 0, popupChoice);
                popup[popupChoice] = first;
            }
            place(popup.length, popupChoice);
            downX = lastX;
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
            invalidate();
        }
    }

    private void press(float x, float y) {
        pressed = keyAt(x, y);
        handled = false;
        dragging = false;
        popup = null;
        downX = lastX = x;
        if (pressed == null) return;
        performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
        if (repeats(pressed.code)) {
            listener.onKey(pressed.code);
            handled = true;
            if (pressed != null) handler.postDelayed(repeat, 400);
        } else {
            handler.postDelayed(longPress, Prefs.number(prefs, Prefs.LONG_PRESS));
        }
        invalidate();
    }

    private void release() {
        Key key = pressed;
        String chosen = popup != null ? popup[popupChoice] : null;
        boolean done = handled || dragging;
        cancel();
        if (key == null || done) return;
        if (chosen != null) listener.onText(chosen);
        else if (key.code == TEXT) listener.onText(key.label);
        else listener.onKey(key.code);
    }

    private void cancel() {
        handler.removeCallbacks(longPress);
        handler.removeCallbacks(repeat);
        pressed = null;
        popup = null;
        dragging = false;
        invalidate();
    }

    private void move(float x) {
        if (pressed == null) return;
        if (popup != null) {
            if (!choosing && Math.abs(x - downX) < dp(12)) return;
            choosing = true;
            float cell = popupArea.width() / popup.length;
            popupChoice = Math.max(0, Math.min(popup.length - 1, (int) ((x - popupArea.left) / cell)));
            invalidate();
        } else if (dragging) {
            int steps = (int) ((x - lastX) / dp(10));
            if (steps != 0) {
                lastX += steps * dp(10);
                listener.onCursor(steps);
            }
        } else if (pressed.code == SPACE && !handled && Math.abs(x - downX) > dp(48)) {
            handled = true;
            handler.removeCallbacks(longPress);
            listener.onSwitchLanguage(x > downX ? 1 : -1);
        } else {
            lastX = x;
        }
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        int index = event.getActionIndex();
        if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_POINTER_DOWN) {
            // Fast typists press the next key before lifting from the last.
            if (pressed != null) release();
            pointer = event.getPointerId(index);
            press(event.getX(index), event.getY(index));
        } else if (action == MotionEvent.ACTION_MOVE) {
            int at = event.findPointerIndex(pointer);
            if (at >= 0) move(event.getX(at));
        } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP) {
            if (event.getPointerId(index) == pointer) {
                release();
                pointer = -1;
            }
        } else if (action == MotionEvent.ACTION_CANCEL) {
            cancel();
        }
        return true;
    }

    @Override
    protected void onDetachedFromWindow() {
        cancel();
        super.onDetachedFromWindow();
    }
}
