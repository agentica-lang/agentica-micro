package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Scanner;

/** Prints the shapes of the frame whose hex words are on standard input. */
final class FrameCheck implements Frame.Shapes {
    public static void main(String[] args) {
        ByteBuffer words = ByteBuffer.allocate(4096).order(ByteOrder.nativeOrder());
        Scanner in = new Scanner(System.in);
        while (in.hasNext()) {
            words.putInt(Integer.parseUnsignedInt(in.next(), 16));
        }
        words.flip();
        Frame.read(words, new FrameCheck());
    }

    private static void print(String shape, Object... values) {
        System.out.print(shape);
        for (Object value : values) {
            System.out.print(" " + (value instanceof Integer ? Integer.toHexString((Integer) value) : value));
        }
        System.out.println();
    }

    @Override
    public void clear(int color) {
        print("clear", color);
    }

    @Override
    public void rect(float x, float y, float w, float h, float radius, int color) {
        print("rect", x, y, w, h, radius, color);
    }

    @Override
    public void circle(float x, float y, float radius, int color) {
        print("circle", x, y, radius, color);
    }

    @Override
    public void line(float x1, float y1, float x2, float y2, float width, int color) {
        print("line", x1, y1, x2, y2, width, color);
    }

    @Override
    public void polygon(float[] points, int color) {
        print("polygon", Arrays.toString(points), color);
    }

    @Override
    public void text(float x, float y, float size, float anchor, int color, String text) {
        print("text", x, y, size, anchor, color, text);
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
            int tint) {
        print("sprite", image, columns, rows, srcX, srcY, srcW, srcH, x, y, w, h, rotation, tint);
    }

}
