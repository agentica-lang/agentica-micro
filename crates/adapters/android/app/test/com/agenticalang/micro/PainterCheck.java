package com.agenticalang.micro;

/**
 * Checks the turn a sprite is drawn with: its angle, its pivot, and which way it takes a corner.
 * Also the source rect a sprite may come from, and what a tint does to a pixel. Only the pure
 * helpers: `sprite` itself (save/restore, a non-null source, the mirror, skipping a negative
 * height) is covered on a device, not here.
 */
final class PainterCheck {
    public static void main(String[] args) {
        // (angle, pivotX, pivotY) and the top-left corner of the drawn bounds turned by it.
        check("plain, a quarter turn", 10, 20, 30, 40, 90, 90, 25, 40, 45, 25);
        check("mirrored, a quarter turn the other way", 10, 20, -30, 40, -90, -90, 25, 40, 5, 55);
        check("mirrored, a half turn", 200, 80, -140, 100, 180, 180, 270, 130, 340, 180);
        rect("the whole image", true, 0, 0, 2, 3, 2, 3);
        rect("a corner of it, to the far edge", true, 1, 2, 1, 1, 2, 3);
        rect("a negative origin", false, -1, 0, 1, 1, 2, 3);
        rect("a negative origin in y", false, 0, -1, 1, 1, 2, 3);
        rect("no width", false, 0, 0, 0, 1, 2, 3);
        rect("no height", false, 0, 0, 1, 0, 2, 3);
        rect("a negative size", false, 0, 0, -1, 1, 2, 3);
        rect("starts inside and ends outside", false, 1, 0, 2, 1, 2, 3);
        rect("starts outside", false, 2, 0, 1, 1, 2, 3);
        rect("ends past the bottom", false, 0, 2, 1, 2, 2, 3);
        rect("the origin plus the size overflows", false, Integer.MAX_VALUE, 0, 2, 1, 100, 100);
        rect("a size past the image", false, 0, 0, Integer.MAX_VALUE, 1, 100, 100);
        tint("identity", 0xFFFFFFFF, 1, 1, 1, 1);
        tint("nothing left", 0x00000000, 0, 0, 0, 0);
        tint("red, half alpha", 0x80FF0000, 1, 0, 0, 128f / 255);
        tint("each channel apart", 0x80102030, 16f / 255, 32f / 255, 48f / 255, 128f / 255);
    }

    /** Checks that `srcX, srcY, srcW, srcH` is or is not inside a `width` by `height` bitmap. */
    private static void rect(
            String name,
            boolean expected,
            int srcX,
            int srcY,
            int srcW,
            int srcH,
            int width,
            int height) {
        boolean inside = Painter.inside(srcX, srcY, srcW, srcH, width, height);
        if (inside != expected) {
            throw new AssertionError(
                    name + ": inside(image " + width + "x" + height + ") was " + inside);
        }
    }

    /** Checks the scales a tint `0xAARRGGBB` multiplies red, green, blue and alpha by. */
    private static void tint(String name, int tint, float r, float g, float b, float a) {
        float[] scale = Painter.tintScale(tint);
        float[] expected = {r, g, b, a};
        for (int i = 0; i < expected.length; i++) {
            if (Math.abs(scale[i] - expected[i]) > 0.001) {
                throw new AssertionError(
                        name + ": channel " + i + " is " + scale[i] + ", not " + expected[i]);
            }
        }
    }

    /**
     * Records the turn `Painter.turned` asks for, and turns the drawn bounds' top-left
     * corner by the recorded triple: an ignored or sign-flipped rotation, or a pivot off
     * the centre, moves that corner from where it is expected.
     */
    private static void check(
            String name,
            float x,
            float y,
            float w,
            float h,
            float rotation,
            float angle,
            float pivotX,
            float pivotY,
            float cornerX,
            float cornerY) {
        float[] asked = new float[3];
        Painter.turned(
                x,
                y,
                w,
                h,
                rotation,
                (a, px, py) -> {
                    asked[0] = a;
                    asked[1] = px;
                    asked[2] = py;
                });
        double radians = Math.toRadians(asked[0]);
        double dx = x - asked[1];
        double dy = y - asked[2];
        double turnedX = asked[1] + dx * Math.cos(radians) - dy * Math.sin(radians);
        double turnedY = asked[2] + dx * Math.sin(radians) + dy * Math.cos(radians);
        boolean still = asked[0] == angle
                && asked[1] == pivotX
                && asked[2] == pivotY
                && Math.abs(turnedX - cornerX) < 0.001
                && Math.abs(turnedY - cornerY) < 0.001;
        if (!still) {
            throw new AssertionError(
                    name + ": asked " + asked[0] + "," + asked[1] + "," + asked[2] + " corner to "
                            + turnedX + "," + turnedY + " expected angle/pivot " + angle + ","
                            + pivotX + "," + pivotY + " corner " + cornerX + "," + cornerY);
        }
    }
}
