package com.agenticalang.micro;

import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.FrameLayout;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** Runs assets/main.agcb and shows its frames: shapes on a screen, or a tree of widgets over it. */
public final class MainActivity extends Activity implements Choreographer.FrameCallback {
    /** Frames that outlast the keyboard's opening and closing. */
    private static final int SETTLED = 60;

    private final ByteBuffer frame =
            ByteBuffer.allocateDirect(Native.FRAME_BYTES).order(ByteOrder.nativeOrder());
    private Screen screen;
    private Widgets widgets;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        frame.limit(0);
        screen = new Screen(this);
        widgets = new Widgets(this);
        FrameLayout both = new FrameLayout(this);
        // The GPU lane puts its SurfaceView first, under screen and widgets.
        both.addView(screen);
        both.addView(widgets);
        setContentView(both);
        byte[] program = program();
        ByteBuffer buffer = ByteBuffer.allocateDirect(program.length);
        buffer.put(program);
        Native.start(buffer, program.length, getApplicationContext());
    }

    private byte[] program() {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] chunk = new byte[8192];
        try (InputStream in = getAssets().open("main.agcb")) {
            for (int n = in.read(chunk); n >= 0; n = in.read(chunk)) {
                out.write(chunk, 0, n);
            }
        } catch (IOException e) {
            throw new IllegalStateException("the app has no program", e);
        }
        return out.toByteArray();
    }

    @Override
    protected void onResume() {
        super.onResume();
        Native.pause(false);
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override
    protected void onPause() {
        Choreographer.getInstance().removeFrameCallback(this);
        Native.pause(true);
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) {
            screen.keyboard.unfocused();
        }
    }

    @Override
    public void doFrame(long time) {
        int words = Native.frame(frame);
        if (words < 0) {
            finishAndRemoveTask();
            return;
        }
        if (words > 0) {
            frame.limit(words * 4);
            if (Tree.in(frame)) {
                widgets.show(new Tree(frame));
                // The screen under them has nothing to draw.
                frame.limit(0);
                if (screen.painter.images.clear()) {
                    screen.invalidate();
                }
            } else {
                widgets.clear();
                screen.invalidate();
            }
        }
        int asked = Native.keyboard();
        if (asked >= 0) {
            screen.keyboard.ask(asked == 1);
        }
        boolean typing = screen.typing();
        screen.keyboard.follow(typing);
        screen.fit();
        screen.settle(typing);
        widgets.fit();
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override
    public void onBackPressed() {
        Native.event(Native.BACK, 0, 0, 0);
    }

    private final class Screen extends View {
        private final Painter painter = new Painter();
        private final float density = getResources().getDisplayMetrics().density;

        /** The pointer that the program follows: the first one down. */
        private int finger = MotionEvent.INVALID_POINTER_ID;

        final Keyboard keyboard = new Keyboard(this);

        /** The height the program has: the keyboard covers the rest. */
        private int free;

        /** The height with the keyboard closed. */
        private int full;

        /** Frames with the keyboard closed and another height than `full`. */
        private int lower;

        private final Rect window = new Rect();
        private final int[] place = new int[2];

        Screen(Context context) {
            super(context);
            setFocusable(true);
            setFocusableInTouchMode(true);
            setDefaultFocusHighlightEnabled(false);
        }

        @Override
        protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
            // The system may be resizing the window for the keyboard.
            full = keyboard.wanted() && width == oldWidth ? Math.max(full, height) : height;
            resize(height);
        }

        private void resize(int height) {
            free = height;
            Native.resize(getWidth() / density, height / density, full / density);
        }

        private boolean covered() {
            return free < getHeight();
        }

        /** Whether the keyboard is on the screen. */
        boolean typing() {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                return covered();
            }
            WindowInsets insets = getRootWindowInsets();
            return insets != null && insets.isVisible(WindowInsets.Type.ime());
        }

        /**
         * Follows the keyboard. From Android 11 the system may resize the view
         * for it; before that it does not resize a full screen window. The
         * visible frame ends above the keyboard in both.
         */
        void fit() {
            if (!keyboard.wanted() && !covered()) {
                return;
            }
            getWindowVisibleDisplayFrame(window);
            getLocationOnScreen(place);
            int above = window.bottom - place[1];
            int height = above > 0 ? Math.min(above, getHeight()) : getHeight();
            if (height != free) {
                resize(height);
            }
        }

        /** Takes a window made lower, once no keyboard can be moving. */
        void settle(boolean typing) {
            lower = typing || covered() || getHeight() == full ? 0 : lower + 1;
            if (lower > SETTLED) {
                full = getHeight();
                resize(free);
            }
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return keyboard.wanted();
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo info) {
            return keyboard.connect(info);
        }

        @Override
        public boolean onKeyDown(int code, KeyEvent event) {
            return keyboard.key(code, event) || super.onKeyDown(code, event);
        }

        @Override
        protected void onDraw(Canvas canvas) {
            canvas.scale(density, density);
            canvas.drawColor(Color.BLACK);
            painter.on(canvas);
            Frame.read(frame, painter);
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int index = event.getActionIndex();
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    finger = event.getPointerId(index);
                    keyboard.touched();
                    send(Native.DOWN, event, index);
                    break;
                case MotionEvent.ACTION_MOVE:
                    index = event.findPointerIndex(finger);
                    if (index >= 0) {
                        send(Native.MOVE, event, index);
                    }
                    break;
                case MotionEvent.ACTION_POINTER_UP:
                case MotionEvent.ACTION_UP:
                    if (event.getPointerId(index) == finger) {
                        finger = MotionEvent.INVALID_POINTER_ID;
                        send(Native.UP, event, index);
                    }
                    break;
                case MotionEvent.ACTION_CANCEL:
                    if (finger != MotionEvent.INVALID_POINTER_ID) {
                        int gone = finger;
                        finger = MotionEvent.INVALID_POINTER_ID;
                        Native.event(Native.UP, gone, -1, -1);
                    }
                    break;
                default:
                    break;
            }
            return true;
        }

        private void send(int kind, MotionEvent event, int index) {
            Native.event(
                    kind,
                    event.getPointerId(index),
                    event.getX(index) / density,
                    event.getY(index) / density);
        }
    }
}
