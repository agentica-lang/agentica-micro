package com.agenticalang.micro;

import android.content.Context;
import android.view.Surface;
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

    private static final long STACK = 8 << 20;

    /** As MAX_WORDS in frame.rs of micro-canvas. */
    static final int FRAME_BYTES = (1 << 18) * 4;

    static {
        System.loadLibrary("micro_android");
    }

    private static long session;

    /** The sound pool of the running program, paused with the app. */
    private static Sound sound;

    /** The phone extras of the running program, paused with the app. */
    private static Extras extras;

    private Native() {}

    /** Runs a program on a thread of its own, unless one runs already. */
    static void start(ByteBuffer program, int length, Context context) {
        if (begin(session + 1)) {
            Sockets net = new Sockets(++session);
            Store store = new Store(context);
            sound = new Sound(context);
            Pictures pictures = new Pictures(context);
            extras = new Extras(context);
            new Thread(null, () -> run(program, length, net, store, sound, pictures, extras), "agentica", STACK)
                    .start();
        }
    }

    static native void news(long session, long id);
    static native boolean begin(long session);

    /** Returns when the program is over. */
    static native void run(
            ByteBuffer program, int length, Sockets net, Store store, Sound sound, Pictures pictures, Extras extras);

    /** The words of the next frame, 0 for none, -1 when the program is over. */
    static native int frame(ByteBuffer out);

    /** Copies the `pixels` colors of an image of the last frame read; false when it has no such image. */
    static native boolean image(int id, ByteBuffer out, int pixels);

    /** `full` is the height with the keyboard closed. */
    static native void resize(float width, float height, float full);

    static native void pause(boolean paused);

    // The Vulkan renderer (src/vulkan.rs, batching in gpu.rs of
    // micro-canvas). gpuGone blocks until the renderer
    // destroyed its swapchain. The intent extra "vulkan" (default true) is
    // read by MainActivity: with it false, no surface is ever handed over
    // and AndroidCanvas.vulkan keeps answering false (the forced-failure QA path).
    static native void gpuSurface(Surface surface, int width, int height, Letters letters);

    static native void gpuSize(int width, int height);

    static native void gpuGone();

    static native boolean gpuActive();

    /** Whether Vulkan waits for the frame just read: `painted` says that the window shows it. */
    static native boolean painting();

    static native void painted();

    /** Unregisters or re-registers the motion sensors, as the activity pauses. */
    static void extrasPaused(boolean paused) {
        Extras phone = extras;
        if (phone != null) {
            phone.paused(paused);
        }
    }

    /** Pauses or resumes every sound stream, as the activity pauses. */
    static void soundPaused(boolean paused) {
        Sound pool = sound;
        if (pool != null) {
            pool.setPaused(paused);
        }
    }

    /**
     * A touch (`DOWN`, `MOVE`, `UP`) carries the pointer id Android gives the finger; the
     * other kinds pass 0. `x` is how many for a backspace.
     */
    static native void event(int kind, int pointer, float x, float y);

    // The GPU surface lifecycle above is implemented by the renderer
    // (src/vulkan.rs); src/jni.rs has the same contract.

    /**
     * The use of a widget, by its number in the tree of that version. `serial` is the number of the value it sends, 0
     * for a press. The text of a field is in UTF-8.
     */
    static native void widget(int tree, int number, int serial, int value, ByteBuffer text, int length);

    /** Text that was typed, in UTF-8. */
    static native void text(ByteBuffer text, int length);

    /** 1 when the program asks for the keyboard, 0 to hide it, -1 for nothing new. */
    static native int keyboard();

    /**
     * A sensor reading from {@code Extras}: {@code kind} 0 is the accelerometer, 1 the
     * gyroscope, then the three axes as the phone gives them.
     */
    static native void sensor(int kind, float x, float y, float z);

    /** The numbers of the game controllers that are connected now. */
    static native void pads(ByteBuffer devices, int count);

    /** A key of a controller, by its {@code KeyEvent} code; whether it is a button of {@code Gamepad}. */
    static native boolean padKey(int device, int code, boolean down, boolean repeated);

    /**
     * All the axes of a controller, as {@code MotionEvent} names them, and whether it has any of the four of the
     * triggers, and RX and RY.
     */
    static native void padMoved(
            int device,
            float x,
            float y,
            float z,
            float rz,
            float rx,
            float ry,
            float leftTrigger,
            float rightTrigger,
            float brake,
            float gas,
            float hatX,
            float hatY,
            boolean hasTriggers,
            boolean hasRxRy);

    static native void padsLetGo();
}
