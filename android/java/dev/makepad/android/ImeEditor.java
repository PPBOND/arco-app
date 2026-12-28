package dev.makepad.android;

import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

import java.text.BreakIterator;

/**
 * The text field the keyboard edits. Every method runs on the UI thread.
 *
 * While a field is open this class holds its text. Keyboards and key events both change it here,
 * and each finished edit reaches Rust as one snapshot. Rust changes it in two ways only:
 * {@link #open} starts a session with new text and {@link #select} moves the caret. A session is
 * never reused, so whatever a keyboard still does to an earlier field cannot reach this one.
 */
final class ImeEditor {
    private static final long SHOW_CHECK_MS = 400;
    private static final long BATCH_LIMIT_MS = 200;

    private final View view;
    private final InputMethodManager keyboards;
    private Session session;
    private int accent;

    ImeEditor(View view) {
        this.view = view;
        keyboards = view.getContext().getSystemService(InputMethodManager.class);
    }

    boolean isOpen() {
        return session != null;
    }

    // --- Rust to the keyboard -----------------------------------------------------------------

    void open(long id, String text, int start, int end, Field field) {
        session = new Session(id, text, start, end, field);
        keyboards.restartInput(view);
    }

    /** Moves the caret, unless the user typed since Rust saw snapshot {@code edits}. */
    void select(long id, long edits, int start, int end) {
        if (session == null || session.id != id || session.edits != edits) return;
        if (session.batch > 0) {
            // The keyboard is in the middle of an edit: its result decides where the caret goes.
            session.overdue = true;
            return;
        }
        // As in Android's own editors, a tap ends the composition.
        BaseInputConnection.removeComposingSpans(session.text);
        session.setSelection(start, end);
        session.remember();
        session.tellKeyboard();
    }

    void close() {
        view.removeCallbacks(showAgain);
        session = null;
        keyboards.hideSoftInputFromWindow(view.getWindowToken(), 0);
    }

    /** Asks for the keyboard once: a second request while it slides in makes some of them flicker. */
    void show() {
        if (!view.hasFocus()) view.requestFocus();
        keyboards.showSoftInput(view, 0);
        view.removeCallbacks(showAgain);
        view.postDelayed(showAgain, SHOW_CHECK_MS);
    }

    /** The user put the keyboard away, so a request that is still being checked is over. */
    void onHidden() {
        view.removeCallbacks(showAgain);
    }

    private final Runnable showAgain = this::showIfHidden;

    // The first request is lost when the window or the view is not yet the keyboard's target.
    private void showIfHidden() {
        WindowInsets insets = view.getRootWindowInsets();
        boolean visible = insets != null && insets.isVisible(WindowInsets.Type.ime());
        if (session != null && !visible) keyboards.showSoftInput(view, 0);
    }

    // --- the keyboard to Rust -----------------------------------------------------------------

    /**
     * Connects a keyboard to the open field. Android also calls this and drops the result, when it
     * finds that the field is already connected, so a new connection must not retire an older one:
     * the older may be the one the keyboard holds. All of them edit the same text until Android
     * closes them or the session ends.
     */
    InputConnection connect(EditorInfo info) {
        if (session == null) return null;
        info.inputType = session.field.inputType;
        info.imeOptions = session.field.imeOptions;
        info.initialSelStart = Selection.getSelectionStart(session.text);
        info.initialSelEnd = Selection.getSelectionEnd(session.text);
        return new Connection(session);
    }

    /** Puts pasted text at the caret. */
    boolean insert(String text) {
        if (session == null) return false;
        session.insert(text);
        return true;
    }

    /**
     * Types a key from a hardware keyboard, or from a soft one that sends digits as keys. Returns
     * false for the keys Rust handles: shortcuts, arrows, Escape, and Enter in a single line.
     */
    @SuppressWarnings("deprecation") // getCharacters: some keyboards still send whole words as a key
    boolean type(KeyEvent event) {
        if (session == null) return false;
        int code = event.getKeyCode();
        if (event.getAction() == KeyEvent.ACTION_MULTIPLE) {
            return code == KeyEvent.KEYCODE_UNKNOWN && event.getCharacters() != null
                    && insert(event.getCharacters());
        }
        if (event.isCtrlPressed() || event.isMetaPressed() || code == KeyEvent.KEYCODE_TAB) return false;
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        switch (code) {
            case KeyEvent.KEYCODE_DEL:
            case KeyEvent.KEYCODE_FORWARD_DEL:
                if (down) session.erase(code == KeyEvent.KEYCODE_FORWARD_DEL);
                return true;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
                if (!session.field.multiline) return false;
                if (down) session.insert("\n");
                return true;
            default:
        }
        int typed = event.getUnicodeChar();
        if (typed == 0) return false;
        if (down) {
            if ((typed & KeyCharacterMap.COMBINING_ACCENT) != 0) {
                accent = typed & KeyCharacterMap.COMBINING_ACCENT_MASK;
                return true;
            }
            int combined = accent == 0 ? 0 : KeyEvent.getDeadChar(accent, typed);
            accent = 0;
            session.insert(new String(Character.toChars(combined == 0 ? typed : combined)));
        }
        return true;
    }

    /** One field from the moment it gained focus, or its text was replaced, until the next one. */
    private final class Session {
        final long id;
        final Field field;
        final SpannableStringBuilder text;
        /** Batches the connections have open. An edit is finished when none is. */
        int batch;
        /** The keyboard follows the whole text with this request. */
        ExtractedTextRequest monitored;
        /** Snapshots sent to Rust. */
        long edits;
        /** Rust moved its caret during an edit and needs the outcome, even an unchanged one. */
        boolean overdue;
        // The last state both sides know.
        private String known;
        private int start, end, from, to;

        Session(long id, String initial, int start, int end, Field field) {
            this.id = id;
            this.field = field;
            text = new SpannableStringBuilder(initial);
            text.setFilters(field.filters);
            setSelection(start, end);
            remember();
        }

        void setSelection(int start, int end) {
            int length = text.length();
            Selection.setSelection(text, Math.max(0, Math.min(start, length)), Math.max(0, Math.min(end, length)));
        }

        void insert(CharSequence typed) {
            BaseInputConnection.removeComposingSpans(text);
            int a = Selection.getSelectionStart(text), b = Selection.getSelectionEnd(text);
            // The caret stands at the end of the replaced range, so it moves behind the new text.
            Selection.setSelection(text, Math.max(a, b));
            text.replace(Math.min(a, b), Math.max(a, b), typed);
            settle();
        }

        /** Erases the selection, or the character next to the caret as the user sees it. */
        void erase(boolean forward) {
            BaseInputConnection.removeComposingSpans(text);
            int a = Math.min(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
            int b = Math.max(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
            if (a == b) {
                BreakIterator characters = BreakIterator.getCharacterInstance();
                characters.setText(text.toString());
                if (forward && b < text.length()) b = characters.following(b);
                if (!forward && a > 0) a = characters.preceding(a);
            }
            text.delete(a, b);
            settle();
        }

        void remember() {
            if (known == null || !known.contentEquals(text)) known = text.toString();
            start = Selection.getSelectionStart(text);
            end = Selection.getSelectionEnd(text);
            from = BaseInputConnection.getComposingSpanStart(text);
            to = BaseInputConnection.getComposingSpanEnd(text);
        }

        /** Reports a finished edit once, to the keyboard and to Rust. A past session reports nothing. */
        void settle() {
            if (batch > 0 || ImeEditor.this.session != this) return;
            if (!overdue && known.contentEquals(text) && start == Selection.getSelectionStart(text)
                    && end == Selection.getSelectionEnd(text)
                    && from == BaseInputConnection.getComposingSpanStart(text)
                    && to == BaseInputConnection.getComposingSpanEnd(text)) return;
            overdue = false;
            remember();
            tellKeyboard();
            MakepadNative.onImeTextStateChanged(known, start, end, from, to, id, ++edits);
        }

        /** Shows what a keyboard typed that forgot to end its batch, as Android's own fields do. */
        private final Runnable settleLate = () -> {
            int open = batch;
            batch = 0;
            settle();
            batch = open;
        };

        void tellKeyboard() {
            keyboards.updateSelection(view, start, end, from, to);
            if (monitored != null) keyboards.updateExtractedText(view, monitored.token, extract());
        }

        ExtractedText extract() {
            ExtractedText all = new ExtractedText();
            all.text = text.toString();
            all.partialStartOffset = all.partialEndOffset = -1; // the whole text, not a change to it
            all.selectionStart = Selection.getSelectionStart(text);
            all.selectionEnd = Selection.getSelectionEnd(text);
            if (!field.multiline) all.flags = ExtractedText.FLAG_SINGLE_LINE;
            return all;
        }
    }

    /**
     * What the keyboard holds. {@link BaseInputConnection} brackets each change with a batch, and
     * the end of the last open one settles the session.
     */
    private final class Connection extends BaseInputConnection {
        private final Session session;
        private boolean closed;
        private int batch;

        Connection(Session session) {
            super(view, true);
            this.session = session;
        }

        /** Whether the keyboard still edits the field on screen. */
        private boolean live() {
            return !closed && ImeEditor.this.session == session;
        }

        @Override public void closeConnection() {
            super.closeConnection(); // finishes the composition
            closed = true;
            // A keyboard that died in the middle of an edit leaves its batches open.
            session.batch -= batch;
            batch = 0;
            session.settle();
        }

        @Override public Editable getEditable() {
            return session.text;
        }

        @Override public boolean beginBatchEdit() {
            if (closed) return false;
            batch++;
            session.batch++;
            return true;
        }

        @Override public boolean endBatchEdit() {
            if (batch == 0) return false;
            batch--;
            session.batch--;
            session.settle();
            view.removeCallbacks(session.settleLate);
            if (session.batch > 0) view.postDelayed(session.settleLate, BATCH_LIMIT_MS);
            return batch > 0;
        }

        @Override public boolean commitText(CharSequence typed, int caret) {
            return super.commitText(typed == null ? "" : typed, caret);
        }

        @Override public boolean setSelection(int start, int end) {
            // The only change BaseInputConnection makes outside a batch.
            beginBatchEdit();
            boolean moved = super.setSelection(start, end);
            endBatchEdit();
            return moved;
        }

        @Override public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
            if (request != null && (flags & GET_EXTRACTED_TEXT_MONITOR) != 0) session.monitored = request;
            return session.extract();
        }

        @Override public boolean sendKeyEvent(KeyEvent event) {
            if (!live()) return false;
            // Typed here and now: through the view, a digit could land behind the next commit.
            return type(event) || super.sendKeyEvent(event);
        }

        @Override public boolean performEditorAction(int action) {
            if (!live()) return false;
            if (session.field.multiline && action <= EditorInfo.IME_ACTION_NONE) {
                session.insert("\n");
            } else {
                MakepadNative.onImeEditorAction(action);
            }
            return true;
        }
    }

    /** The kind of text a field takes, from the numbers of Rust's {@code TextInputConfig}. */
    static final class Field {
        private static final int ASCII = 1, URL = 2, NUMERIC = 3, TEL = 4, EMAIL = 5, DECIMAL = 6, SEARCH = 7;

        final int inputType, imeOptions;
        final boolean multiline;
        final InputFilter[] filters;

        Field(int mode, int capitalize, int correct, int returnKey, boolean multiline, boolean secure) {
            this.multiline = multiline;
            int type = type(mode);
            if ((type & InputType.TYPE_MASK_CLASS) == InputType.TYPE_CLASS_TEXT) {
                if (capitalize == 1) type |= InputType.TYPE_TEXT_FLAG_CAP_WORDS;
                if (capitalize == 2) type |= InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
                if (capitalize == 3) type |= InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS;
                type |= correct == 2 ? InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS : InputType.TYPE_TEXT_FLAG_AUTO_CORRECT;
                if (multiline) type |= InputType.TYPE_TEXT_FLAG_MULTI_LINE;
                if (secure) type = type & ~InputType.TYPE_MASK_VARIATION | InputType.TYPE_TEXT_VARIATION_PASSWORD;
            }
            inputType = type;
            int options = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI | action(returnKey, multiline);
            if (secure) options |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
            if (mode == ASCII) options |= EditorInfo.IME_FLAG_FORCE_ASCII;
            imeOptions = options;
            filters = filters(mode);
        }

        private static int type(int mode) {
            switch (mode) {
                // The visible password variation brings up a plain ASCII keyboard.
                case ASCII: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
                case URL: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI;
                case NUMERIC: return InputType.TYPE_CLASS_NUMBER;
                case TEL: return InputType.TYPE_CLASS_PHONE;
                case EMAIL: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS;
                case DECIMAL: return InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL | InputType.TYPE_NUMBER_FLAG_SIGNED;
                case SEARCH: return InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT;
                default: return InputType.TYPE_CLASS_TEXT;
            }
        }

        private static int action(int returnKey, boolean multiline) {
            switch (returnKey) {
                case 1: return EditorInfo.IME_ACTION_GO;
                case 2: return EditorInfo.IME_ACTION_SEARCH;
                case 3: return EditorInfo.IME_ACTION_SEND;
                case 4: return EditorInfo.IME_ACTION_NEXT;
                case 5: return EditorInfo.IME_ACTION_DONE;
                default: return multiline ? EditorInfo.IME_ACTION_UNSPECIFIED : EditorInfo.IME_ACTION_DONE;
            }
        }

        private static InputFilter[] filters(int mode) {
            switch (mode) {
                case ASCII: return only((c, before) -> c < 128);
                case NUMERIC: return only((c, before) -> Character.isDigit(c));
                case TEL: return only((c, before) -> Character.isDigit(c) || "+- ()*#".indexOf(c) >= 0);
                case DECIMAL:
                    return only((c, before) -> Character.isDigit(c) || c == '-' || c == '+' || c == '.' && before.indexOf(".") < 0);
                default: return new InputFilter[0];
            }
        }

        private interface Rule {
            /** Whether the field takes {@code c} next to the text it keeps. */
            boolean takes(char c, String before);
        }

        private static InputFilter[] only(Rule rule) {
            return new InputFilter[] {(source, start, end, old, from, to) -> {
                String rest = keep(old, from, to);
                StringBuilder kept = new StringBuilder();
                for (int i = start; i < end; i++) {
                    char c = source.charAt(i);
                    if (rule.takes(c, rest + kept)) kept.append(c);
                }
                // Null takes the source as it is, with the spans that mark a composition.
                return kept.length() == end - start ? null : kept;
            }};
        }

        private static String keep(Spanned old, int from, int to) {
            return old.subSequence(0, from).toString() + old.subSequence(to, old.length());
        }
    }
}
