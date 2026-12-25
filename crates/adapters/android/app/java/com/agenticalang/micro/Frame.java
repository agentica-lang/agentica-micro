package com.agenticalang.micro;

import java.nio.ByteBuffer;

/** Reads a frame: the words that canvas.rs of micro-canvas writes. */
final class Frame {
    private static final int CLEAR = 1;
    private static final int RECT = 2;
    private static final int CIRCLE = 3;
    private static final int LINE = 4;
    private static final int POLYGON = 5;
    private static final int TEXT = 6;
    private static final int SPRITE = 7;

    interface Shapes {
        void clear(int color);

        void rect(float x, float y, float w, float h, float radius, int color);

        void circle(float x, float y, float radius, int color);

        void line(float x1, float y1, float x2, float y2, float width, int color);

        void polygon(float[] points, int color);

        void text(float x, float y, float size, float anchor, int color, String text);

        void sprite(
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
                int tint);
    }

    private Frame() {}

    /** Reads all of `in`, which starts at 0 and has the machine's byte order. */
    static void read(ByteBuffer in, Shapes out) {
        in.position(0);
        while (in.hasRemaining()) {
            int op = in.getInt();
            switch (op) {
                case CLEAR:
                    out.clear(in.getInt());
                    break;
                case RECT:
                    out.rect(
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getInt());
                    break;
                case CIRCLE:
                    out.circle(in.getFloat(), in.getFloat(), in.getFloat(), in.getInt());
                    break;
                case LINE:
                    out.line(
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getInt());
                    break;
                case POLYGON: {
                    int color = in.getInt();
                    float[] points = new float[in.getInt()];
                    for (int i = 0; i < points.length; i++) {
                        points[i] = in.getFloat();
                    }
                    out.polygon(points, color);
                    break;
                }
                case TEXT:
                    out.text(
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getInt(),
                            Tree.text(in));
                    break;
                case SPRITE:
                    // v2 (14 words): id, columns, rows, the source rect in pixels, x, y, w, h,
                    // the rotation in degrees clockwise around the destination centre, and
                    // the tint 0xAARRGGBB multiplied into the image (0xFFFFFFFF is the image
                    // as it is). canvas.rs of micro-canvas writes the same words.
                    out.sprite(
                            in.getInt(),
                            in.getInt(),
                            in.getInt(),
                            in.getInt(),
                            in.getInt(),
                            in.getInt(),
                            in.getInt(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getFloat(),
                            in.getInt());
                    break;
                default:
                    throw new IllegalStateException("unknown shape " + op);
            }
        }
    }
}
