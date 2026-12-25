package com.agenticalang.micro;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/**
 * Writes the texts that Vulkan draws, with the letters of {@link Painter}, for
 * {@code letters.rs} of micro-canvas. Only its render thread calls this.
 */
final class Letters {
    private final Paint paint =
            new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG | Paint.LINEAR_TEXT_FLAG);

    private final Canvas canvas = new Canvas();
    private final Rect bounds = new Rect();
    private Bitmap bitmap;
    private int[] colors = new int[0];
    private String text = "";

    /**
     * Puts in {@code out} the left, the top, the width and the height of the pixels of a text
     * around its start on the baseline, and how far it goes, as a float.
     */
    int measure(ByteBuffer in, float size, int color, ByteBuffer out) {
        text = StandardCharsets.UTF_8.decode(in).toString();
        paint.setTextSize(size);
        paint.setColor(color);
        paint.getTextBounds(text, 0, text.length(), bounds);
        if (!bounds.isEmpty()) {
            // The soft edge of a letter may be out of its bounds.
            bounds.inset(-1, -1);
        }
        out.order(ByteOrder.nativeOrder());
        out.putInt(bounds.left).putInt(bounds.top);
        out.putInt(bounds.width()).putInt(bounds.height());
        out.putFloat(paint.measureText(text));
        return 0;
    }

    /** Puts in {@code out} the pixels of the text measured last, as `0xAARRGGBB`. */
    int pixels(ByteBuffer out) {
        int width = bounds.width();
        int height = bounds.height();
        if (bitmap == null || bitmap.getWidth() < width || bitmap.getHeight() < height) {
            int wide = bitmap == null ? 0 : bitmap.getWidth();
            int high = bitmap == null ? 0 : bitmap.getHeight();
            bitmap =
                    Bitmap.createBitmap(
                            Math.max(wide, width),
                            Math.max(high, height),
                            Bitmap.Config.ARGB_8888);
            canvas.setBitmap(bitmap);
        }
        bitmap.eraseColor(0);
        canvas.drawText(text, -bounds.left, -bounds.top, paint);
        if (colors.length < width * height) {
            colors = new int[width * height];
        }
        bitmap.getPixels(colors, 0, width, 0, 0, width, height);
        out.order(ByteOrder.nativeOrder());
        out.asIntBuffer().put(colors, 0, width * height);
        return 0;
    }
}
