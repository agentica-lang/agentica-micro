package com.agenticalang.micro;

import android.graphics.ColorMatrix;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.Paint;

/**
 * The tint of a sprite on one paint: its RGB multiplies the image and its A is the alpha it is
 * drawn with ({@code 0xFFFFFFFF} is the image as it is). Kept apart from {@code Painter} so that
 * checking Painter's pure helpers on a host does not load the colour filter classes. The filter
 * is made new on each change of tint: a {@code ColorMatrixColorFilter} copies its matrix when
 * made, so setting new values on a shared {@code ColorMatrix} afterwards would not retint; the
 * same tint in a row is put on the paint once, so the allocation is only on a change.
 */
final class Tint {
    private final Paint paint;

    /** The tint the paint has now, so the same one in a row is put on it once. */
    private int last = 0xFFFFFFFF;

    Tint(Paint paint) {
        this.paint = paint;
    }

    void apply(int tint) {
        if (tint == last) {
            return;
        }
        last = tint;
        // The alpha goes on the paint, not in the matrix, so the two multiply apart: the
        // matrix scales the colours and leaves the alpha, the paint scales the alpha.
        paint.setAlpha((tint >>> 24) & 0xFF);
        if ((tint & 0x00FFFFFF) == 0x00FFFFFF) {
            paint.setColorFilter(null);
            return;
        }
        float[] scale = Painter.tintScale(tint);
        paint.setColorFilter(
                new ColorMatrixColorFilter(
                        new ColorMatrix(
                                new float[] {
                                    scale[0], 0, 0, 0, 0,
                                    0, scale[1], 0, 0, 0,
                                    0, 0, scale[2], 0, 0,
                                    0, 0, 0, 1, 0
                                })));
    }
}
