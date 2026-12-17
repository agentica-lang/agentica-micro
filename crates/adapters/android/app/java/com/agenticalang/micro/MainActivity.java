package com.agenticalang.micro;

import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Rect;
import android.os.Bundle;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/** Runs assets/main.agcb and shows its frames. */
public final class MainActivity extends Activity implements Choreographer.FrameCallback {
    private final ByteBuffer frame =
            ByteBuffer.allocateDirect(Native.FRAME_BYTES).order(ByteOrder.nativeOrder());
    private Screen screen;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        frame.limit(0);
        screen = new Screen(this);
        setContentView(screen);
        byte[] program = program();
        ByteBuffer buffer = ByteBuffer.allocateDirect(program.length);
        buffer.put(program);
        Native.start(buffer, program.length);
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
        screen.keyboard.hidden(screen.covered());
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            screen.keyboard.focused();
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
            screen.invalidate();
        }
        int asked = Native.keyboard();
        if (asked >= 0) {
            screen.keyboard.ask(asked == 1);
        }
        screen.fit();
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override
    public void onBackPressed() {
        Native.event(Native.BACK, 0, 0);
    }

    private final class Screen extends View {
        private final Painter painter = new Painter();
        private final float density = getResources().getDisplayMetrics().density;

        /** The pointer that the program follows: the first one down. */
        private int finger = MotionEvent.INVALID_POINTER_ID;

        final Keyboard keyboard = new Keyboard(this);

        /** The height the program has: the keyboard covers the rest. */
        private int free;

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
            resize(height);
        }

        private void resize(int height) {
            free = height;
            Native.resize(getWidth() / density, height / density);
        }

        boolean covered() {
            return free < getHeight();
        }

        /**
         * Follows the keyboard. A full screen window is not resized for it on
         * every version, but its visible frame always ends above it.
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
                        finger = MotionEvent.INVALID_POINTER_ID;
                        Native.event(Native.UP, -1, -1);
                    }
                    break;
                default:
                    break;
            }
            return true;
        }

        private void send(int kind, MotionEvent event, int index) {
            Native.event(kind, event.getX(index) / density, event.getY(index) / density);
        }
    }
}
