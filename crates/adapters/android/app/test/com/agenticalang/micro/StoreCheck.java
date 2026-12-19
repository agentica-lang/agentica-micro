package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Checks the prefix {@code Store.exchange} reads, encoded the way
 * {@code jni.rs} writes it: little-endian name length, name, value. A
 * buffer that keeps the default big-endian order would read the length
 * of "name" as 67108864 and refuse every call.
 */
final class StoreCheck {
    public static void main(String[] args) {
        check("name and value", encoded("name", "Ada"), "name", "Ada");
        check("empty value", encoded("name", ""), "name", "");
        check("a path", encoded("sub/notes.txt", "hi"), "sub/notes.txt", "hi");

        refuse("nothing", ByteBuffer.allocate(0));
        refuse("no length", ByteBuffer.wrap(new byte[] {4, 0}));
        refuse("length past the name", framed(5, "name"));
        refuse("zero length", framed(0, ""));
        refuse("length past the limit", framed(257, repeat('n', 257)));
    }

    /** As {@code JavaStore::call} in jni.rs builds it. */
    private static ByteBuffer encoded(String name, String value) {
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        byte[] valueBytes = value.getBytes(StandardCharsets.UTF_8);
        ByteBuffer in = ByteBuffer.allocate(4 + nameBytes.length + valueBytes.length);
        in.order(ByteOrder.LITTLE_ENDIAN);
        in.putInt(nameBytes.length).put(nameBytes).put(valueBytes);
        in.flip();
        return in;
    }

    private static ByteBuffer framed(int length, String name) {
        ByteBuffer in = ByteBuffer.allocate(4 + name.length());
        in.order(ByteOrder.LITTLE_ENDIAN);
        in.putInt(length).put(name.getBytes(StandardCharsets.UTF_8));
        in.flip();
        return in;
    }

    private static String repeat(char c, int count) {
        char[] chars = new char[count];
        Arrays.fill(chars, c);
        return new String(chars);
    }

    private static void check(String what, ByteBuffer in, String name, String value) {
        Object[] parts = Store.decode(in);
        if (parts == null
                || !name.equals(parts[0])
                || !value.equals(new String((byte[]) parts[1], StandardCharsets.UTF_8))) {
            throw new AssertionError(what);
        }
    }

    private static void refuse(String what, ByteBuffer in) {
        if (Store.decode(in) != null) {
            throw new AssertionError(what);
        }
    }
}
