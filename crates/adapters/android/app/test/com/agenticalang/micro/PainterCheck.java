package com.agenticalang.micro;

/** Checks that a sprite turns around the centre of where it is drawn, mirrored or not. */
final class PainterCheck {
    public static void main(String[] args) {
        // The sprite-rot rows, and the same rect without the mirror.
        check("plain, a quarter turn", 10, 20, 30, 40, 90);
        check("mirrored, a quarter turn the other way", 10, 20, -30, 40, -90);
        check("plain, no turn", 1, 2, 30, 40, 0);
        check("mirrored, a half turn", 200, 80, -140, 100, 180);
    }

    /**
     * The pivot is the centre of the drawn bounds ({@code [x, x + w]} plain, {@code [x, x - w]}
     * mirrored, as `sprite` draws it), so the drawn centre turned about the pivot by
     * {@code rotation} is itself.
     */
    private static void check(String name, float x, float y, float w, float h, float rotation) {
        float pivotX = Painter.centreX(x, w);
        float pivotY = Painter.centreY(y, h);
        float centreX = (x + (w < 0 ? x - w : x + w)) / 2;
        float centreY = (y + (y + h)) / 2;
        double radians = Math.toRadians(rotation);
        double dx = centreX - pivotX;
        double dy = centreY - pivotY;
        double turnedX = pivotX + dx * Math.cos(radians) - dy * Math.sin(radians);
        double turnedY = pivotY + dx * Math.sin(radians) + dy * Math.cos(radians);
        if (Math.abs(turnedX - centreX) > 0.001 || Math.abs(turnedY - centreY) > 0.001) {
            throw new AssertionError(
                    name + ": pivot " + pivotX + "," + pivotY + " drawn centre " + centreX + ","
                            + centreY + " turned to " + turnedX + "," + turnedY);
        }
    }
}
