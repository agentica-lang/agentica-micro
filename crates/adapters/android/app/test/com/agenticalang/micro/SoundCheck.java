package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Checks the limits and the name framing of {@code Sound} without a phone:
 * the byte order {@code jni.rs} writes, and which sizes and durations
 * {@code Sound.refusal} refuses. The pool itself needs a device.
 */
final class SoundCheck {
    public static void main(String[] args) {
        // The caps of boards/android/sound.agc, pinned to literals so a
        // drift on either side is a failed check, not a silent change.
        if (Sound.MAX_BYTES != 1 << 20
                || Sound.MAX_MS != 10_000
                || Sound.MAX_STREAMS != 8
                || Sound.MAX_NAME != 256
                || Music.MAX_BYTES != 8 << 20) {
            throw new AssertionError("caps");
        }
        waiterIgnoresStaleIds();

        check("a name", encoded("beep.wav"), "beep.wav");
        check("a nested name", encoded("fx/jump.ogg"), "fx/jump.ogg");

        refuse("nothing", ByteBuffer.allocate(0));
        refuse("no length", ByteBuffer.wrap(new byte[] {4, 0}));
        refuse("length past the name", framed(9, "beep.wav"));
        refuse("zero length", framed(0, ""));
        refuse("length past the limit", framed(257, repeat('n', 257)));

        checkRefusal("at both caps", Sound.MAX_BYTES, Sound.MAX_MS, 0);
        checkRefusal("a short clip", 2_444, 150, 0);
        checkRefusal("past the byte cap", Sound.MAX_BYTES + 1L, 150, -2);
        checkRefusal("past the duration cap", 2_444, Sound.MAX_MS + 1L, -4);
        checkRefusal("a long file is too big first", Sound.MAX_BYTES + 1L, Long.MAX_VALUE, -2);
        checkRefusal("no duration", 2_444, -1, -5);
        checkRefusal("no bytes", 0, 150, -5);
    }

    /**
     * A load answer for the wrong sound wakes nobody; the awaited
     * sound's answer does. The pool itself needs a device, so this
     * drives the waiter's matching directly.
     */
    private static void waiterIgnoresStaleIds() {
        Sound.Waiter waiter = new Sound.Waiter();
        if (waiter.accept(7, 0) || waiter.latch.getCount() != 1) {
            throw new AssertionError("an answer before the id is set counts");
        }
        waiter.expectedId = 7;
        if (waiter.accept(3, 0) || waiter.latch.getCount() != 1) {
            throw new AssertionError("a stale id wakes the waiter");
        }
        if (!waiter.accept(7, 1) || waiter.latch.getCount() != 0 || waiter.status != 1) {
            throw new AssertionError("the awaited id does not answer");
        }
    }

    /** As {@code JavaSound::load} in jni.rs writes it. */
    private static ByteBuffer encoded(String name) {
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        ByteBuffer in = ByteBuffer.allocate(4 + nameBytes.length);
        in.order(ByteOrder.LITTLE_ENDIAN);
        in.putInt(nameBytes.length).put(nameBytes);
        in.flip();
        return in;
    }

    private static ByteBuffer framed(int length, String name) {
        ByteBuffer in = ByteBuffer.allocate(4 + name.getBytes(StandardCharsets.UTF_8).length);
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

    private static void check(String what, ByteBuffer in, String name) {
        if (!name.equals(Sound.decode(in))) {
            throw new AssertionError(what);
        }
    }

    private static void refuse(String what, ByteBuffer in) {
        if (Sound.decode(in) != null) {
            throw new AssertionError(what);
        }
    }

    private static void checkRefusal(String what, long bytes, long durationMs, int want) {
        if (Sound.refusal(bytes, durationMs) != want) {
            throw new AssertionError(what);
        }
    }
}
