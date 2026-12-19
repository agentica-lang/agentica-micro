package com.agenticalang.micro;

/**
 * Checks the turn a sprite is drawn with: its angle, its pivot, and which way it takes a corner.
 * Only the pure helper: `sprite` itself (save/restore, a non-null source, the mirror, skipping
 * a negative height) is covered on a device, not here.
 */
final class PainterCheck {
    public static void main(String[] args) {
        // (angle, pivotX, pivotY) and the top-left corner of the drawn bounds turned by it.
        check("plain, a quarter turn", 10, 20, 30, 40, 90, 90, 25, 40, 45, 25);
        check("mirrored, a quarter turn the other way", 10, 20, -30, 40, -90, -90, 25, 40, 5, 55);
        check("mirrored, a half turn", 200, 80, -140, 100, 180, 180, 270, 130, 340, 180);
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
