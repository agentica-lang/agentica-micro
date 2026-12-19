package com.agenticalang.micro;

import android.content.Context;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.TextAttribute;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** The phone's keyboard, and the keys of a hardware one, as events. */
final class Keyboard implements Typed.Program {
    /** Frames to ask again when the system refuses to show it. */
    private static final int TRIES = 60;

    private final View view;
    private final InputMethodManager manager;
    private final Typed typed = new Typed(this);
    private Connection connection;
    private boolean wanted;

    /** Above 0 while it waits to be shown. */
    private int tries;

    /** Whether it was on the screen when the window last had the focus. */
    private boolean shown;

    /** The accent of a dead key, for the next letter. */
    private int accent;

    Keyboard(View view) {
        this.view = view;
        manager = (InputMethodManager) view.getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    /** Whether the program asked for it; the user may have closed it. */
    boolean wanted() {
        return wanted;
    }

    void ask(boolean open) {
        wanted = open;
        restart();
        tries = open ? TRIES : 0;
        if (!open) {
            manager.hideSoftInputFromWindow(view.getWindowToken(), 0);
        }
    }

    /**
     * Once a frame. The system may ignore a request before the window has the
     * focus, or while the focus arrives.
     */
    void follow(boolean visible) {
        if (!view.hasWindowFocus()) {
            return;
        }
        shown = visible;
        if (tries > 0) {
            view.requestFocus();
            tries = manager.showSoftInput(view, 0) ? 0 : tries - 1;
        }
    }

    /** The system closes it with the focus: it comes back when that does. */
    void unfocused() {
        if (wanted && shown) {
            tries = TRIES;
        }
    }

    /** A touch may move the cursor: the word being composed stays as it is. */
    void touched() {
        if (typed.composing()) {
            restart();
        }
    }

    private void restart() {
        typed.forget();
        connection = null;
        manager.restartInput(view);
    }

    InputConnection connect(EditorInfo info) {
        if (!wanted) {
            return null;
        }
        typed.forget();
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions =
                EditorInfo.IME_ACTION_DONE
                        | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                        | EditorInfo.IME_FLAG_NO_FULLSCREEN
                        | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        info.initialSelStart = 0;
        info.initialSelEnd = 0;
        connection = new Connection();
        return connection;
    }

    /** Whether the key types something. */
    boolean key(int code, KeyEvent event) {
        switch (code) {
            case KeyEvent.KEYCODE_DEL:
                accent = 0;
                typed.backspace();
                break;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER:
                accent = 0;
                typed.enter();
                break;
            default:
                int letter = event.getUnicodeChar();
                if (event.isCtrlPressed() || (letter >= 0 && letter < ' ')) {
                    return false;
                }
                letter(letter);
        }
        told();
        return true;
    }

    private void letter(int letter) {
        if ((letter & KeyCharacterMap.COMBINING_ACCENT) != 0) {
            accent = letter & KeyCharacterMap.COMBINING_ACCENT_MASK;
            return;
        }
        int both = accent == 0 ? 0 : KeyCharacterMap.getDeadChar(accent, letter);
        String alone = accent == 0 ? "" : new String(Character.toChars(accent));
        accent = 0;
        typed.finish();
        typed.commit(both != 0
                ? new String(Character.toChars(both))
                : alone + new String(Character.toChars(letter)));
    }

    /** Tells the keyboard where the cursor is in the text it sees. */
    private void told() {
        int cursor = typed.text().length();
        manager.updateSelection(view, cursor, cursor, typed.start(), typed.end());
    }

    @Override
    public void erase(int count) {
        Native.event(Native.BACKSPACE, 0, count, 0);
    }

    @Override
    public void add(String text) {
        byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
        ByteBuffer buffer = ByteBuffer.allocateDirect(bytes.length);
        buffer.put(bytes);
        Native.text(buffer, bytes.length);
    }

    @Override
    public void enter() {
        Native.event(Native.ENTER, 0, 0, 0);
    }

    /** Every edit goes to `typed`; the inherited reads see a copy of it. */
    private final class Connection extends BaseInputConnection {
        Connection() {
            super(view, true);
        }

        /** Applies an edit, unless this connection was replaced. */
        private boolean edit(Runnable change) {
            if (connection != this) {
                return false;
            }
            change.run();
            told();
            return true;
        }

        @Override
        public Editable getEditable() {
            Editable copy = Editable.Factory.getInstance().newEditable(typed.text());
            Selection.setSelection(copy, copy.length());
            return copy;
        }

        @Override
        public boolean commitText(CharSequence text, int cursor) {
            return edit(() -> typed.commit(text.toString()));
        }

        @Override
        public boolean setComposingText(CharSequence text, int cursor) {
            return edit(() -> typed.compose(text.toString()));
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            return edit(() -> typed.region(start, end));
        }

        @Override
        public boolean finishComposingText() {
            return edit(typed::finish);
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            return edit(() -> typed.erase(before));
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return edit(() -> typed.erasePoints(before));
        }

        @Override
        public boolean replaceText(int start, int end, CharSequence text, int cursor, TextAttribute attribute) {
            return edit(() -> {
                typed.region(start, end);
                typed.commit(text.toString());
            });
        }

        /** The cursor is the program's. */
        @Override
        public boolean setSelection(int start, int end) {
            return edit(() -> {});
        }

        @Override
        public boolean performEditorAction(int action) {
            return edit(typed::enter);
        }
    }
}
