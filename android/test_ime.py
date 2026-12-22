"""Exercise the patched Makepad IME state transitions with a JDK, without a device.

Pass the patched Makepad checkout as the first argument. The harness compiles
the actual adapter methods against minimal in-memory Android and JNI stand-ins.
It tests callback ordering, not rendering or the Android keyboard service.
"""

from pathlib import Path
import subprocess
import sys
import tempfile


def section(src, start, end):
    pos = src.index(start)
    return src[pos:src.index(end, pos)]


def main(root):
    folder = root / "tools/cargo_makepad/src/android/java/dev/makepad/android"
    activity = (folder / "MakepadActivity.java").read_text(encoding="utf8")
    connection = (folder / "MakepadInputConnection.java").read_text(encoding="utf8")
    surface = section(activity, "private boolean editorActive;", "// Shared Editable buffer")
    surface += section(activity, "void retireEditor()", "public Surface getNativeSurface")
    batch = section(connection, "boolean inBatchEdit()", "public ExtractedText getExtractedText")
    batch += section(connection, "private void notifyRustOfTextState()", "public CharSequence getTextBeforeCursor")
    # A StringBuilder is sufficient for these tests. Selection and composition
    # are tracked separately below. No Android runtime classes are loaded.
    source = HARNESS.replace("/* SURFACE */", surface).replace("/* BATCH */", batch)
    source = source.replace("SpannableStringBuilder", "StringBuilder").replace("@Override", "")
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "ImeCheck.java"
        path.write_text(source, encoding="utf8")
        subprocess.run(["java", "-ea", "-Dfile.encoding=UTF-8", str(path)], check=True)


HARNESS = r"""
class ImeCheck {
    class MakepadInputConnection {
        final ImeCheck mSurface = ImeCheck.this;
        final StringBuilder buffer = mEditable;
        int mBatchEditNestCount, mExtractedTextToken;
        Object mExtractedTextRequest;
        void notifyImeOfSelectionUpdate() {}
        /* BATCH */
    }
    static class BaseInputConnection {
        static int composing = -1;
        static int getComposingSpanStart(Object b) { return composing; }
        static int getComposingSpanEnd(Object b) { return composing < 0 ? -1 : Selection.end; }
        static void removeComposingSpans(Object b) { composing = -1; }
    }
    static class Context {
        static final int INPUT_METHOD_SERVICE = 1;
        Object getSystemService(int id) { return new InputMethodManager(); }
    }
    static class InputMethodManager {
        void restartInput(Object view) {}
        void updateExtractedText(Object view, int token, ExtractedText text) {}
        void updateSelection(Object view, int a, int b, int c, int d) {}
    }
    static class ExtractedText { String text; int startOffset, selectionStart, selectionEnd; }
    static class Selection {
        static int start, end;
        static int getSelectionStart(Object b) { return start; }
        static int getSelectionEnd(Object b) { return end; }
        static void setSelection(StringBuilder b, int x) { setSelection(b, x, x); }
        static void setSelection(StringBuilder b, int x, int y) {
            assert x >= 0 && y >= x && y <= b.length();
            start = x;
            end = y;
        }
    }
    static class MakepadNative {
        static int count;
        static long epoch, revision;
        static void onImeTextStateChanged(String s, int x, int y, int a, int b, long e, long r) {
            count++;
            epoch = e;
            revision = r;
        }
    }

    Context getContext() { return new Context(); }
    StringBuilder mEditable = new StringBuilder();
    MakepadInputConnection mInputConnection;
    /* SURFACE */

    void run() {
        updateImeTextState("a", 1, 1, 1, 0);
        MakepadInputConnection first = mInputConnection = new MakepadInputConnection();
        first.notifyRustOfTextState();
        assert first.beginBatchEdit() && first.beginBatchEdit();
        mEditable.append("n");
        Selection.setSelection(mEditable, 2);
        BaseInputConnection.composing = 1;
        assert first.endBatchEdit();
        // The previous cursor reply arrives during the outer batch.
        updateImeTextState("a", 0, 0, 1, 1);
        assert "an".contentEquals(mEditable) && BaseInputConnection.composing == 1;
        assert Selection.end == 2 && MakepadNative.count == 1;
        assert !first.endBatchEdit();
        first.notifyRustOfTextState();
        assert MakepadNative.count == 2 && MakepadNative.revision == 2;
        updateImeTextState("a", 0, 0, 1, 1);
        assert "an".contentEquals(mEditable);

        // An identical new draft must detach even without composing spans.
        BaseInputConnection.composing = -1;
        updateImeTextState("an", 2, 2, 2, 0);
        assert !currentConnection(first);
        MakepadInputConnection second = mInputConnection = new MakepadInputConnection();
        first.buffer.append("x");
        first.notifyRustOfTextState();
        assert "an".contentEquals(mEditable) && MakepadNative.count == 2;
        updateImeTextState("late", 4, 4, 1, 2);
        assert "an".contentEquals(mEditable);

        // Sending locks the editor. Neither success nor rejection may replay
        // a queued callback from the previous input connection.
        retireEditor();
        assert !currentConnection(second);
        second.buffer.append("x");
        second.notifyRustOfTextState();
        updateImeTextState("an", 2, 2, 2, 0);
        assert mEditable.length() == 0 && MakepadNative.count == 2;
        updateImeTextState("an", 2, 2, 3, 0);
        mInputConnection = new MakepadInputConnection();
        mEditable.append("🎉");
        Selection.setSelection(mEditable, 4);
        mInputConnection.notifyRustOfTextState();
        assert "an🎉".contentEquals(mEditable);
        assert MakepadNative.epoch == 3 && MakepadNative.revision == 1;
        assert MakepadNative.count == 3;
        System.out.println("PASS: nested batch, stale selection, epoch, lock and reconnect");
    }
    public static void main(String[] args) { new ImeCheck().run(); }
}
"""


if __name__ == "__main__":
    main(Path(sys.argv[1]))
