package com.agenticalang.micro;

import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
import android.os.Build;
import android.os.Bundle;
import android.view.Choreographer;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.FrameLayout;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/** Runs assets/main.agcb and shows its frames: shapes on a screen, or a tree of widgets over it. */
public final class MainActivity extends Activity implements Choreographer.FrameCallback {
    /** Frames that outlast the keyboard's opening and closing. */
    private static final int SETTLED = 60;

    private final ByteBuffer frame =
            ByteBuffer.allocateDirect(Native.FRAME_BYTES).order(ByteOrder.nativeOrder());
    /** The HUD buffer of `gpuHud`: 2048 bytes, as in vulkan.rs HUD_BYTES. */
    private final ByteBuffer hud = ByteBuffer.allocateDirect(2048);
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
        // The spike's SurfaceView goes first, under screen and widgets.
        // Skipping the extra hands over no window, so Canvas.vulkan keeps
        // answering false: the forced-failure path of the QA notes.
        boolean vulkan = getIntent() == null || getIntent().getBooleanExtra("vulkan", true);
        if (vulkan) {
            both.addView(new Gpu(this));
        }
        both.addView(screen);
        both.addView(widgets);
        setContentView(both);
        // The decor view (made by setContentView) has no insets controller until it is
        // attached, so the bars are hidden from a post, which runs once it is.
        getWindow().getDecorView().post(() -> immersive());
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
        widgets.resume();
        Native.soundPaused(false);
        Native.extrasPaused(false);
        Native.pause(false);
        Choreographer.getInstance().postFrameCallback(this);
    }

    @Override
    protected void onPause() {
        Choreographer.getInstance().removeFrameCallback(this);
        if (screen != null) {
            screen.cancelTouches();
            screen.setHud("");
        }
        Native.pause(true);
        Native.soundPaused(true);
        Native.extrasPaused(true);
        widgets.pause();
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            immersive();
        } else {
            screen.keyboard.unfocused();
        }
    }

    /** Hides the system bars; a swipe shows them for a moment, then they go again. */
    private void immersive() {
        View decor = getWindow() == null ? null : getWindow().getDecorView();
        if (decor == null) {
            return;
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            // A decor view that is not attached has no insets controller yet: ask again
            // from a post, which runs once it is, rather than touching a null window.
            WindowInsetsController bars = decor.getWindowInsetsController();
            if (bars == null) {
                if (!decor.isAttachedToWindow()) {
                    decor.post(() -> immersive());
                }
                return;
            }
            bars.setSystemBarsBehavior(
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            bars.hide(WindowInsets.Type.systemBars());
        } else {
            decor.setSystemUiVisibility(
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                            | View.SYSTEM_UI_FLAG_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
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
        boolean gpu = Native.gpuActive();
        screen.setGpu(gpu);
        // The overlay shows the last presented frame's own header words
        // (title, ball count, hub fps); off goes empty, so none outlasts
        // leaving the Vulkan case or a fallback.
        screen.setHud(gpu ? hudText() : "");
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

    /** The presented frame's HUD lines (`x y size anchor color text` each), or empty. */
    private String hudText() {
        hud.clear();
        int n = Native.gpuHud(hud);
        if (n <= 0) {
            return "";
        }
        byte[] bytes = new byte[n];
        hud.get(bytes);
        return new String(bytes, StandardCharsets.UTF_8);
    }

    @Override
    public void onBackPressed() {
        Native.event(Native.BACK, 0, 0, 0);
    }

    /** The spike's surface: under the screen, handed to Vulkan in pixels. */
    private final class Gpu extends SurfaceView implements SurfaceHolder.Callback {
        Gpu(Context context) {
            super(context);
            getHolder().addCallback(this);
        }

        @Override
        public void surfaceCreated(SurfaceHolder holder) {
            Native.gpuSurface(holder.getSurface(), getWidth(), getHeight());
        }

        @Override
        public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            Native.gpuSize(width, height);
        }

        @Override
        public void surfaceDestroyed(SurfaceHolder holder) {
            Native.gpuGone();
        }
    }

    private final class Screen extends View {
        /** Vulkan is presenting: this view is transparent but for the HUD. */
        private boolean gpu;

        /** The header words of the last presented Vulkan frame; empty draws none. */
        private String hud = "";

        private final Paint hudPaint =
                new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);

        private final Painter painter = new Painter();
        private final float density = getResources().getDisplayMetrics().density;

        /** Every finger down, by its id; each one is followed until it lifts or is taken away. */
        private final Touch fingers =
                new Touch((kind, pointer, x, y) -> Native.event(kind, pointer, x, y));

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
            if (width != oldWidth && typing()) {
                // Rotating with the keyboard open: height is reduced by the keyboard, not
                // the full height, so full is not lowered to it; settle() fixes full once
                // the keyboard is closed at the new size.
                full = Math.max(full, height);
            } else {
                full = keyboard.wanted() && width == oldWidth ? Math.max(full, height) : height;
            }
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

        /** Whether Vulkan (under this view) is presenting the frames. */
        void setGpu(boolean on) {
            if (gpu != on) {
                gpu = on;
                invalidate();
            }
        }

        /** The HUD lines to draw over the surface; empty clears the last ones. */
        void setHud(String next) {
            if (!hud.equals(next)) {
                hud = next;
                invalidate();
            }
        }

        /**
         * The hub header over the Vulkan surface: its panel and back
         * chevron, then its own texts at their places and colors, so the
         * ball count and the hub's fps read as they do on Canvas.
         * The panel height and chevron mirror `HEADER` and `header()` in
         * fixtures/android/hub.agc (64 high; chevron 28,24 to 20,32 to
         * 28,40); the texts' x, y, size, anchor and color arrive in the
         * hud lines from those same `header()` calls, title and
         * "N balls  X fps" note alike.
         */
        private void drawHud(Canvas canvas) {
            canvas.scale(density, density);
            Paint paint = hudPaint;
            paint.setStyle(Paint.Style.FILL);
            paint.setColor(0xFF1C1C26);
            canvas.drawRect(0, 0, getWidth() / density, 64, paint);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(3);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setColor(Color.WHITE);
            canvas.drawLine(28, 24, 20, 32, paint);
            canvas.drawLine(20, 32, 28, 40, paint);
            paint.setStyle(Paint.Style.FILL);
            for (String line : hud.split("\n")) {
                String[] words = line.split(" ", 6);
                if (words.length < 6) {
                    continue;
                }
                try {
                    float x = Float.parseFloat(words[0]);
                    float y = Float.parseFloat(words[1]);
                    paint.setTextSize(Float.parseFloat(words[2]));
                    float anchor = Float.parseFloat(words[3]);
                    paint.setColor((int) Long.parseLong(words[4]));
                    canvas.drawText(words[5], x - paint.measureText(words[5]) * anchor, y, paint);
                } catch (NumberFormatException bad) {
                    // A line that does not parse draws nothing.
                }
            }
        }

        @Override
        protected void onDraw(Canvas canvas) {
            if (gpu) {
                // Transparent but for the HUD: the SurfaceView under this
                // view shows through everywhere else.
                if (!hud.isEmpty()) {
                    drawHud(canvas);
                }
                return;
            }
            canvas.scale(density, density);
            canvas.drawColor(Color.BLACK);
            painter.on(canvas);
            Frame.read(frame, painter);
        }

        /**
         * Ends every finger still down, as a cancel does, so no touch outlives the pause or
         * the detach: its id cannot poison the next touch that reuses it.
         */
        void cancelTouches() {
            fingers.cancel();
        }

        @Override
        protected void onDetachedFromWindow() {
            fingers.cancel();
            super.onDetachedFromWindow();
        }

        @Override
        public boolean onTouchEvent(MotionEvent event) {
            int index = event.getActionIndex();
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    // Only the first finger may move the cursor: a later one does not restart
                    // the composition the keyboard is making.
                    keyboard.touched();
                    send(Touch.DOWN, event, index);
                    break;
                case MotionEvent.ACTION_POINTER_DOWN:
                    send(Touch.DOWN, event, index);
                    break;
                case MotionEvent.ACTION_MOVE:
                    // One move batch carries every finger down, each at its own index.
                    for (int i = 0; i < event.getPointerCount(); i++) {
                        send(Touch.MOVE, event, i);
                    }
                    break;
                case MotionEvent.ACTION_POINTER_UP:
                case MotionEvent.ACTION_UP:
                    send(Touch.UP, event, index);
                    break;
                case MotionEvent.ACTION_CANCEL:
                    fingers.cancel();
                    break;
                default:
                    break;
            }
            return true;
        }

        private void send(int kind, MotionEvent event, int index) {
            int pointer = event.getPointerId(index);
            float x = event.getX(index) / density;
            float y = event.getY(index) / density;
            if (kind == Touch.DOWN) {
                fingers.down(pointer, x, y);
            } else if (kind == Touch.MOVE) {
                fingers.move(pointer, x, y);
            } else {
                fingers.up(pointer, x, y);
            }
        }
    }
}
