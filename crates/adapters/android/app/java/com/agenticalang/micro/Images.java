package com.agenticalang.micro;

import android.graphics.Bitmap;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.HashMap;
import java.util.Map;

/** The bitmaps of the images in the last two frames: one that no frame shows goes away. */
final class Images {
    private Map<Integer, Bitmap> last = new HashMap<>();
    private Map<Integer, Bitmap> shown = new HashMap<>();
    private ByteBuffer pixels = ByteBuffer.allocateDirect(0);

    /** Forgets them all; false when there was none. */
    boolean clear() {
        boolean some = !last.isEmpty() || !shown.isEmpty();
        last.clear();
        shown.clear();
        pixels = ByteBuffer.allocateDirect(0);
        return some;
    }

    /** Starts a frame. */
    void next() {
        Map<Integer, Bitmap> old = last;
        last = shown;
        shown = old;
        shown.clear();
    }

    Bitmap get(int id, int columns, int rows) {
        Bitmap bitmap = shown.get(id);
        if (bitmap == null) {
            bitmap = last.get(id);
            if (bitmap == null) {
                bitmap = load(id, columns, rows);
            }
            shown.put(id, bitmap);
        }
        return bitmap;
    }

    private Bitmap load(int id, int columns, int rows) {
        int count = columns * rows;
        if (pixels.capacity() < count * 4) {
            pixels = ByteBuffer.allocateDirect(count * 4).order(ByteOrder.nativeOrder());
        }
        if (!Native.image(id, pixels, count)) {
            return null;
        }
        int[] colors = new int[count];
        pixels.asIntBuffer().get(colors);
        return Bitmap.createBitmap(colors, columns, rows, Bitmap.Config.ARGB_8888);
    }
}
