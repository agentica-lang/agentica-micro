package com.agenticalang.micro;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;

/** Draws the shapes of a frame on the canvas of a view. */
final class Painter implements Frame.Shapes {
    /** Subpixel text keeps its width in proportion to its size, whatever the density. */
    private final Paint paint =
            new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG | Paint.LINEAR_TEXT_FLAG);

    private final Path path = new Path();
    final Images images = new Images();

    /** No filter, so the pixels stay sharp. */
    private final Paint sharp = new Paint();

    /** The tint `sharp` carries from one sprite to the next. */
    private final Tint tint = new Tint(sharp);

    private final RectF place = new RectF();
    private final Rect source = new Rect();
    private Canvas canvas;

    Painter() {
        paint.setStrokeCap(Paint.Cap.ROUND);
        sharp.setFilterBitmap(false);
    }

    /** Starts a frame. */
    void on(Canvas target) {
        canvas = target;
        images.next();
    }

    @Override
    public void clear(int color) {
        canvas.drawColor(color);
    }

    @Override
    public void rect(float x, float y, float w, float h, float radius, int color) {
        paint.setColor(color);
        canvas.drawRoundRect(x, y, x + w, y + h, radius, radius, paint);
    }

    @Override
    public void circle(float x, float y, float radius, int color) {
        paint.setColor(color);
        canvas.drawCircle(x, y, radius, paint);
    }

    @Override
    public void line(float x1, float y1, float x2, float y2, float width, int color) {
        paint.setStrokeWidth(width);
        paint.setColor(color);
        canvas.drawLine(x1, y1, x2, y2, paint);
    }

    @Override
    public void polygon(float[] points, int color) {
        paint.setColor(color);
        path.rewind();
        path.moveTo(points[0], points[1]);
        for (int i = 2; i < points.length; i += 2) {
            path.lineTo(points[i], points[i + 1]);
        }
        path.close();
        canvas.drawPath(path, paint);
    }

    @Override
    public void text(float x, float y, float size, float anchor, int color, String text) {
        paint.setTextSize(size);
        paint.setColor(color);
        canvas.drawText(text, x - paint.measureText(text) * anchor, y, paint);
    }

    @Override
    public void sprite(
            int image,
            int columns,
            int rows,
            int srcX,
            int srcY,
            int srcW,
            int srcH,
            float x,
            float y,
            float w,
            float h,
            float rotation,
            int tintColor) {
        Bitmap bitmap = images.get(image, columns, rows);
        if (bitmap == null
                || w == 0
                || h < 0
                || !inside(srcX, srcY, srcW, srcH, bitmap.getWidth(), bitmap.getHeight())) {
            return;
        }
        tint.apply(tintColor);
        source.set(srcX, srcY, srcX + srcW, srcY + srcH);
        boolean turned = rotation != 0;
        if (turned) {
            canvas.save();
            turned(x, y, w, h, rotation, turn);
        }
        if (w < 0) {
            place.set(0, y, -w, y + h);
            canvas.save();
            canvas.translate(x - w, 0);
            canvas.scale(-1, 1);
            canvas.drawBitmap(bitmap, source, place, sharp);
            canvas.restore();
        } else {
            place.set(x, y, x + w, y + h);
            canvas.drawBitmap(bitmap, source, place, sharp);
        }
        if (turned) {
            canvas.restore();
        }
    }

    /**
     * Whether the source rect lies in a bitmap of {@code width} by {@code height} pixels. A rect
     * the program names is checked here, before it reaches {@code drawBitmap}: a negative origin,
     * a size of nothing, or an end past the bitmap draws nothing. The sums are not made, so a
     * rect whose origin plus size would overflow an {@code int} is refused, not wrapped.
     */
    static boolean inside(int srcX, int srcY, int srcW, int srcH, int width, int height) {
        return srcX >= 0
                && srcY >= 0
                && srcW > 0
                && srcH > 0
                && srcW <= width
                && srcH <= height
                && srcX <= width - srcW
                && srcY <= height - srcH;
    }

    /**
     * What a tint {@code 0xAARRGGBB} multiplies red, green, blue and alpha by, each over 255.
     * Index 3 (alpha) is informational: alpha goes through {@code Paint.setAlpha} in {@code
     * Tint}, do not apply it twice.
     */
    static float[] tintScale(int tint) {
        return new float[] {
            ((tint >> 16) & 0xFF) / 255f,
            ((tint >> 8) & 0xFF) / 255f,
            (tint & 0xFF) / 255f,
            ((tint >>> 24) & 0xFF) / 255f
        };
    }

    /** Turns what is drawn by {@code angle} degrees around the point {@code px, py}. */
    interface Turn {
        void rotate(float angle, float px, float py);
    }

    /** The turn `sprite` draws with: the canvas's own, about the sprite's centre. */
    private final Turn turn = (angle, px, py) -> canvas.rotate(angle, px, py);

    /**
     * Asks {@code turn} for the rotation of a sprite: by its own angle, around the centre
     * of the destination it is drawn over. With a negative {@code w} the drawn bounds are
     * {@code [x, x - w]}, so the centre is {@code x + |w| / 2} for both signs.
     */
    static void turned(float x, float y, float w, float h, float rotation, Turn turn) {
        turn.rotate(rotation, centreX(x, w), centreY(y, h));
    }

    static float centreX(float x, float w) {
        return x + Math.abs(w) / 2;
    }

    static float centreY(float y, float h) {
        return y + Math.abs(h) / 2;
    }
}
