package com.agenticalang.micro;

import java.nio.ByteBuffer;

/** The VM library (src/jni.rs). Buffers are direct. */
final class Native {
    static final int DOWN = 0;
    static final int MOVE = 1;
    static final int UP = 2;
    static final int BACK = 3;

    /** `x` is how many. */
    static final int BACKSPACE = 4;

    static final int ENTER = 5;

    /** As MAX_WORDS in src/canvas.rs. */
    static final int FRAME_BYTES = (1 << 18) * 4;

    static {
        System.loadLibrary("micro_android");
    }

    private Native() {}

    static native void start(ByteBuffer program, int length);

    /** The words of the next frame, 0 for none, -1 when the program is over. */
    static native int frame(ByteBuffer out);

    /** `full` is the height with the keyboard closed. */
    static native void resize(float width, float height, float full);

    static native void pause(boolean paused);

    static native void event(int kind, float x, float y);

    /** Text that was typed, in UTF-8. */
    static native void text(ByteBuffer text, int length);

    /** 1 when the program asks for the keyboard, 0 to hide it, -1 for nothing new. */
    static native int keyboard();
}
