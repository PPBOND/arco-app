package dev.arco.probe;

import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.inputmethodservice.InputMethodService;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.text.BreakIterator;
import java.util.Random;

/**
 * A scriptable keyboard for the emulator. It replays the calls real keyboards make on an editor and
 * compares the editor's text with a plain Android editor that received the same calls.
 *
 * am broadcast -a arco.probe --es ops '[["compose","ni"],["commit","你"]]'
 * am broadcast -a arco.probe --es onStart '[["all"]]'          replayed whenever the view starts
 * am broadcast -a arco.probe --ei fuzz 200 --ei seed 7 --ei gap 15
 */
public class ProbeIme extends InputMethodService {
    static final String TAG = "PROBE";
    final Handler main = new Handler(Looper.getMainLooper());
    JSONArray onStart;
    int height = 300;
    View keyboard;

    final BroadcastReceiver receiver = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            try {
                if (intent.hasExtra("height")) {
                    height = intent.getIntExtra("height", height);
                    if (keyboard != null) setInputView(onCreateInputView());
                }
                if (intent.hasExtra("onStart")) onStart = new JSONArray(intent.getStringExtra("onStart"));
                if (intent.hasExtra("ops")) run("cmd", new JSONArray(intent.getStringExtra("ops")));
                if (intent.hasExtra("fuzz")) {
                    new Fuzz(intent.getIntExtra("fuzz", 100), intent.getIntExtra("seed", 1),
                            intent.getIntExtra("gap", 15)).start();
                }
            } catch (JSONException e) {
                Log.e(TAG, "bad command", e);
            }
        }
    };

    @Override public void onCreate() {
        super.onCreate();
        registerReceiver(receiver, new IntentFilter("arco.probe"));
        Log.i(TAG, "ready on " + Build.VERSION.SDK_INT);
    }

    @Override public void onDestroy() {
        unregisterReceiver(receiver);
        super.onDestroy();
    }

    @Override public View onCreateInputView() {
        // The window gives its input view WRAP_CONTENT, so the height has to come from onMeasure.
        int px = Math.round(height * getResources().getDisplayMetrics().density);
        keyboard = new View(this) {
            @Override protected void onMeasure(int width, int unused) {
                setMeasuredDimension(MeasureSpec.getSize(width), px);
            }
        };
        keyboard.setBackgroundColor(0xff335577);
        return keyboard;
    }

    @Override public boolean onEvaluateFullscreenMode() { return false; }

    @Override public boolean onEvaluateInputViewShown() {
        super.onEvaluateInputViewShown();
        return true;
    }

    @Override public void onStartInput(EditorInfo info, boolean restarting) {
        Log.i(TAG, "startInput restarting=" + restarting + " type=0x" + Integer.toHexString(info.inputType)
                + " sel=" + info.initialSelStart + ".." + info.initialSelEnd + " " + info.packageName);
    }

    @Override public void onStartInputView(EditorInfo info, boolean restarting) {
        Log.i(TAG, "startInputView restarting=" + restarting);
        if (onStart != null) run("start", onStart);
    }

    @Override public void onFinishInputView(boolean finishing) {
        Log.i(TAG, "finishInputView finishing=" + finishing);
        super.onFinishInputView(finishing);
    }

    @Override public void onUpdateSelection(int oldStart, int oldEnd, int start, int end, int from, int to) {
        super.onUpdateSelection(oldStart, oldEnd, start, end, from, to);
        Log.i(TAG, "updateSelection " + start + ".." + end + " composing " + from + ".." + to);
    }

    // Each call is logged first, so the last line before a crash names its cause.
    void run(String source, JSONArray ops) {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null) {
            Log.w(TAG, source + ": no connection");
            return;
        }
        try {
            for (int i = 0; i < ops.length(); i++) {
                JSONArray op = ops.getJSONArray(i);
                Log.i(TAG, source + ": " + op);
                Object result = apply(ic, op);
                if (result != null) Log.i(TAG, source + ": = " + result);
            }
        } catch (JSONException e) {
            Log.e(TAG, "bad operation", e);
        }
    }

    Object apply(InputConnection ic, JSONArray op) throws JSONException {
        String text = op.optString(1);
        int a = op.optInt(1), b = op.optInt(2);
        switch (op.getString(0)) {
            case "commit": return ic.commitText(text, op.optInt(2, 1));
            case "compose": return ic.setComposingText(text, op.optInt(2, 1));
            case "region": return ic.setComposingRegion(a, b);
            case "finish": return ic.finishComposingText();
            case "del": return ic.deleteSurroundingText(a, b);
            case "delcp": return ic.deleteSurroundingTextInCodePoints(a, b);
            case "key": sendDownUpKeyEvents(a); return null;
            case "char": sendKeyChar(text.charAt(0)); return null;
            case "sel": return ic.setSelection(a, b);
            case "begin": return ic.beginBatchEdit();
            case "end": return ic.endBatchEdit();
            case "cursor": return ic.requestCursorUpdates(a);
            case "menu": return ic.performContextMenuAction(a);
            case "action": return ic.performEditorAction(a);
            case "private": return ic.performPrivateCommand(text, null);
            case "meta": return ic.clearMetaKeyStates(a);
            case "text": return JSONObject.quote(ic.getTextBeforeCursor(4096, 0) + "|"
                    + ic.getSelectedText(0) + "|" + ic.getTextAfterCursor(4096, 0));
            case "extract": {
                ExtractedTextRequest request = new ExtractedTextRequest();
                request.token = 7;
                request.hintMaxChars = 4096;
                ExtractedText et = ic.getExtractedText(request, a);
                return et == null ? "null" : JSONObject.quote("" + et.text) + " " + et.selectionStart + ".." + et.selectionEnd;
            }
            case "around":
                return Build.VERSION.SDK_INT >= 31 ? "" + ic.getSurroundingText(1024, 1024, 0) : "n/a";
            case "hide": requestHideSelf(0); return null;
            case "clip":
                getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("probe", text));
                return null;
            case "all": all(ic); return null;
            default: return "unknown op";
        }
    }

    // What keyboards ask on start, including the calls Gboard does not make.
    void all(InputConnection ic) throws JSONException {
        String[] calls = {
            "[\"text\"]", "[\"extract\",1]", "[\"extract\",0]", "[\"around\"]", "[\"cursor\",1]", "[\"cursor\",2]",
            "[\"cursor\",3]", "[\"meta\",2147483647]", "[\"private\",\"com.sohu.inputmethod.sogou.query\"]",
            "[\"begin\"]", "[\"finish\"]", "[\"end\"]", "[\"region\",0,0]", "[\"compose\",\"\"]", "[\"commit\",\"\"]",
            "[\"sel\",0,0]", "[\"sel\",-1,-1]", "[\"sel\",99999,99999]", "[\"region\",-5,99999]", "[\"finish\"]",
            "[\"end\"]", "[\"del\",0,0]", "[\"menu\",16908319]", "[\"text\"]",
        };
        for (String call : calls) {
            Log.i(TAG, "all: " + call);
            Object result = apply(ic, new JSONArray(call));
            if (result != null) Log.i(TAG, "all: = " + result);
        }
    }

    /** What a plain Android editor holds after the same calls. */
    static final class Model extends BaseInputConnection {
        final SpannableStringBuilder text = new SpannableStringBuilder();
        Model(View view, CharSequence initial, int start, int end) {
            super(view, true);
            text.append(initial);
            Selection.setSelection(text, start, end);
        }
        @Override public Editable getEditable() { return text; }
        boolean composing() { return getComposingSpanStart(text) >= 0; }
        int caret() { return Selection.getSelectionEnd(text); }
        void erase() {
            int at = caret();
            if (at == 0) return;
            BreakIterator characters = BreakIterator.getCharacterInstance();
            characters.setText(text.toString());
            text.delete(characters.preceding(at), at);
        }
    }

    /** Types like a person with a Pinyin keyboard: compose, pick, digits, emoji, erase, move. */
    final class Fuzz implements Runnable {
        final String[][] words = {
            {"n", "ni", "ni'h", "ni'ha", "ni'hao", "你好"}, {"zh", "zhong", "zhong'w", "zhong'wen", "中文"},
            {"s", "sh", "shu", "shu'ru", "输入"}, {"c", "ce", "ce'shi", "测试"}, {"w", "wo", "我"}, {"h", "he", "hel", "hello", "hello "},
        };
        final String[] bits = {"，", "。", "？", "🎉", "👨‍👩‍👧", "𠮷", "é", "A", "-", " "};
        final Random random;
        final int gap;
        int left;
        Model model;
        String[] word;
        int at;

        Fuzz(int steps, long seed, int gap) {
            random = new Random(seed);
            left = steps;
            this.gap = gap;
        }

        void start() {
            InputConnection ic = getCurrentInputConnection();
            if (ic == null) { Log.w(TAG, "RESULT no connection"); return; }
            ic.finishComposingText();
            ExtractedText et = ic.getExtractedText(new ExtractedTextRequest(), 0);
            if (et == null) { Log.w(TAG, "RESULT no text field is open"); return; }
            model = new Model(new View(ProbeIme.this), et.text, et.selectionStart, et.selectionEnd);
            run();
        }

        @Override public void run() {
            InputConnection ic = getCurrentInputConnection();
            if (ic == null) { Log.w(TAG, "RESULT lost the connection, " + left + " steps left"); return; }
            if (left-- <= 0) {
                if (model.composing()) { ic.finishComposingText(); model.finishComposingText(); }
                main.postDelayed(this::check, 1500);
                return;
            }
            step(ic);
            main.postDelayed(this, gap == 0 ? 0 : random.nextInt(gap * 2));
        }

        void both(InputConnection ic, Edit edit) { edit.on(ic); edit.on(model); }

        void step(InputConnection ic) {
            if (word != null) {
                String next = word[at];
                boolean pick = ++at == word.length;
                if (pick && random.nextBoolean()) {
                    both(ic, c -> { c.beginBatchEdit(); c.commitText(next, 1); c.endBatchEdit(); });
                } else if (pick) {
                    both(ic, c -> c.commitText(next, 1));
                } else {
                    both(ic, c -> c.setComposingText(next, 1));
                }
                if (pick) word = null;
                return;
            }
            int length = model.text.length();
            switch (random.nextInt(12)) {
                case 0: case 1: {
                    // Keyboards send digits as key events; an editor inserts them at the caret.
                    char digit = (char) ('0' + random.nextInt(10));
                    sendKeyChar(digit);
                    model.commitText(String.valueOf(digit), 1);
                    break;
                }
                case 2: case 3: {
                    String bit = bits[random.nextInt(bits.length)];
                    both(ic, c -> c.commitText(bit, 1));
                    break;
                }
                case 4: {
                    // A backspace key takes a whole emoji, as in Android's own text fields.
                    sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL);
                    model.erase();
                    break;
                }
                case 5: both(ic, c -> c.deleteSurroundingTextInCodePoints(1, 0)); break;
                case 6: {
                    int to = boundary(length == 0 ? 0 : random.nextInt(length + 1));
                    both(ic, c -> c.setSelection(to, to));
                    break;
                }
                case 7: both(ic, c -> c.setSelection(length, length)); break;
                default: word = words[random.nextInt(words.length)]; at = 0; step(ic);
            }
        }

        int boundary(int index) {
            return index > 0 && index < model.text.length() && Character.isLowSurrogate(model.text.charAt(index)) ? index - 1 : index;
        }

        void check() {
            InputConnection ic = getCurrentInputConnection();
            ExtractedText et = ic == null ? null : ic.getExtractedText(new ExtractedTextRequest(), 0);
            String expected = model.text.toString();
            boolean same = et != null && expected.contentEquals(et.text) && et.selectionEnd == model.caret();
            Log.i(TAG, "EXPECTED " + JSONObject.quote(expected));
            if (!same) Log.i(TAG, "ACTUAL " + (et == null ? "null" : JSONObject.quote("" + et.text) + " caret " + et.selectionEnd + " expected " + model.caret()));
            Log.i(TAG, "RESULT " + (same ? "same" : "DIFFERENT"));
        }
    }

    interface Edit { void on(InputConnection connection); }
}
