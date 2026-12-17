package com.agenticalang.micro;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;

/** Draws the shapes of a frame on the canvas of a view. */
final class Painter implements Frame.Shapes {
    private final Paint paint = paint();
    private final Path path = new Path();
    private Canvas canvas;

    /** The canvas state with no clip of the frame. */
    private int whole;

    Painter() {
        paint.setStrokeCap(Paint.Cap.ROUND);
    }

    /**
     * The paint of every text, here and where it is measured. Subpixel text
     * keeps its width in proportion to its size, whatever the density.
     */
    static Paint paint() {
        return new Paint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG | Paint.LINEAR_TEXT_FLAG);
    }

    void on(Canvas target) {
        canvas = target;
        whole = canvas.save();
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
    public void clip(float x, float y, float w, float h) {
        canvas.restoreToCount(whole);
        canvas.save();
        canvas.clipRect(x, y, x + Math.max(w, 0), y + Math.max(h, 0));
    }

    @Override
    public void text(float x, float y, float size, float anchor, int color, String text) {
        paint.setTextSize(size);
        paint.setColor(color);
        canvas.drawText(text, x - paint.measureText(text) * anchor, y, paint);
    }
}
