package com.agenticalang.micro;

import android.graphics.Paint;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** The VM library (src/jni.rs). Buffers are direct. */
final class Native {
    static final int DOWN = 0;
    static final int MOVE = 1;
    static final int UP = 2;
    static final int BACK = 3;

    /** `x` is how many. */
    static final int BACKSPACE = 4;

    static final int ENTER = 5;

    private static final long STACK = 8 << 20;

    /** As MAX_WORDS in src/canvas.rs. */
    static final int FRAME_BYTES = (1 << 18) * 4;

    /** The longest text that is measured, in bytes of UTF-8. */
    static final int TEXT_BYTES = 64 * 1024;

    private static final ByteBuffer measured = ByteBuffer.allocateDirect(TEXT_BYTES);

    /** The program's thread is the only one that uses it. */
    private static final Paint paint = Painter.paint();

    static {
        System.loadLibrary("micro_android");
    }

    private Native() {}

    /** Runs a program on a thread of its own, unless one runs already. */
    static void start(ByteBuffer program, int length) {
        if (begin()) {
            new Thread(null, () -> run(program, length, measured, TEXT_BYTES), "agentica", STACK).start();
        }
    }

    private static native boolean begin();

    /** Returns when the program is over. `text` is where `width` finds its text. */
    private static native void run(ByteBuffer program, int length, ByteBuffer text, int room);

    /** Called by the library inside `run`: the width of the first `length` bytes of `measured`. */
    private static float width(int length, float size) {
        byte[] text = new byte[length];
        measured.position(0);
        measured.get(text);
        paint.setTextSize(Math.max(size, 0));
        return paint.measureText(new String(text, StandardCharsets.UTF_8));
    }

    /** The words of the next frame, 0 for none, -1 when the program is over. */
    static native int frame(ByteBuffer out);

    /** `full` is the height with the keyboard closed. */
    static native void resize(float width, float height, float full);

    static native void pause(boolean paused);

    static native void event(int kind, float x, float y);

    /**
     * The use of a widget, by its number in the tree of that version. `serial` is the number of the value it sends, 0
     * for a press. The text of a field is in UTF-8.
     */
    static native void widget(int tree, int number, int serial, int value, ByteBuffer text, int length);

    /** Text that was typed, in UTF-8. */
    static native void text(ByteBuffer text, int length);

    /** 1 when the program asks for the keyboard, 0 to hide it, -1 for nothing new. */
    static native int keyboard();
}
