package com.agenticalang.micro;

import java.io.ByteArrayInputStream;
import java.io.FilterInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Checks the caps and the header reading of {@code Pictures} without a phone:
 * the byte order {@code jni.rs} writes, which PNG headers are refused before
 * a decode, and the packed size of the ones that pass. Decoding a real PNG
 * needs the phone's {@code BitmapFactory}.
 */
final class PicturesCheck {
    public static void main(String[] args) {
        // The cap of image.rs of micro-canvas, pinned so a drift on either side is a
        // failed check, not a silent change.
        if (Pictures.MAX_SIDE != 2048) {
            throw new AssertionError("cap");
        }

        check("a name", encoded("tiles.png"), "tiles.png");
        check("a nested name", encoded("fx/tiles.png"), "fx/tiles.png");

        refuseName("nothing", ByteBuffer.allocate(0));
        refuseName("no length", ByteBuffer.wrap(new byte[] {4, 0}));
        refuseName("length past the name", framed(10, "tiles.png"));
        refuseName("zero length", framed(0, ""));
        refuseName("length past the limit", framed(257, repeat('n', 257)));

        checkSize("the fixture atlas", header(64, 48), (64 << 12) | 48);
        checkSize("one pixel", header(1, 1), (1 << 12) | 1);
        checkSize("at both caps", header(2048, 2048), (2048 << 12) | 2048);

        refuseHeader("a JPEG", headerWith("JFIF", 64, 48), Pictures.NOT_PNG);
        refuseHeader("no signature", new byte[24], Pictures.NOT_PNG);
        refuseHeader("truncated", Arrays.copyOf(header(64, 48), 10), Pictures.NOT_PNG);
        // The header reader over a stream: whole, one byte at a time,
        // cut short and empty reads.
        checkStream("a whole header stream", header(64, 48), (64 << 12) | 48);
        checkStream("one byte at a time", oneAtATime(header(64, 48)), (64 << 12) | 48);
        refuseStream("a truncated header stream", Arrays.copyOf(header(64, 48), 10), Pictures.NOT_PNG);
        refuseStream("one byte short", oneAtATime(Arrays.copyOf(header(64, 48), 23)), Pictures.NOT_PNG);
        refuseStream("an empty stream", new byte[0], Pictures.NOT_PNG);
        refuseHeader("wide zeros", header(0, 48), Pictures.NOT_PNG);
        refuseHeader("tall zeros", header(64, 0), Pictures.NOT_PNG);
        refuseHeader("too wide", header(2049, 48), Pictures.TOO_BIG);
        refuseHeader("too tall", header(64, 2049), Pictures.TOO_BIG);
        refuseHeader("a long file is too big first", header(99999, 99999), Pictures.TOO_BIG);
        // A PNG size is unsigned: past the sign bit it is oversize,
        // never a negative side that reads as small or empty.
        refuseHeader("unsigned huge width", header(-1, 48), Pictures.TOO_BIG);
        refuseHeader("unsigned huge height", header(64, -1), Pictures.TOO_BIG);
        refuseHeader("past the sign bit", header(0x8000_0000, 48), Pictures.TOO_BIG);
        byte[] shortChunk = header(64, 48);
        shortChunk[11] = 12;
        refuseHeader("IHDR length 12", shortChunk, Pictures.NOT_PNG);
        byte[] longChunk = header(64, 48);
        longChunk[11] = 14;
        refuseHeader("IHDR length 14", longChunk, Pictures.NOT_PNG);

        if (Pictures.refusal(0, 0) != Pictures.NOT_PNG
                || Pictures.refusal(2049, 1) != Pictures.TOO_BIG
                || Pictures.refusal(2048, 2048) != 0
                || Pictures.refusal(0xFFFF_FFFFL, 1) != Pictures.TOO_BIG
                || Pictures.refusal(1, 0x8000_0000L) != Pictures.TOO_BIG) {
            throw new AssertionError("refusal");
        }
    }

    /** The first 24 bytes of a PNG: signature, IHDR length, size. */
    private static byte[] header(int width, int height) {
        return headerWith("IHDR", width, height);
    }

    private static byte[] headerWith(String chunk, int width, int height) {
        byte[] head = new byte[24];
        byte[] signature = {(byte) 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A};
        System.arraycopy(signature, 0, head, 0, signature.length);
        head[11] = 13;
        byte[] type = chunk.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(type, 0, head, 12, Math.min(4, type.length));
        head[16] = (byte) (width >>> 24);
        head[17] = (byte) (width >>> 16);
        head[18] = (byte) (width >>> 8);
        head[19] = (byte) width;
        head[20] = (byte) (height >>> 24);
        head[21] = (byte) (height >>> 16);
        head[22] = (byte) (height >>> 8);
        head[23] = (byte) height;
        return head;
    }

    /** As {@code JavaPictures} in jni.rs writes it. */
    private static ByteBuffer encoded(String name) {
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        ByteBuffer in = ByteBuffer.allocate(4 + nameBytes.length);
        in.order(ByteOrder.LITTLE_ENDIAN);
        in.putInt(nameBytes.length).put(nameBytes);
        in.flip();
        return in;
    }

    private static ByteBuffer framed(int length, String name) {
        byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
        ByteBuffer in = ByteBuffer.allocate(4 + nameBytes.length);
        in.order(ByteOrder.LITTLE_ENDIAN);
        in.putInt(length).put(nameBytes);
        in.flip();
        return in;
    }

    private static String repeat(char c, int count) {
        StringBuilder out = new StringBuilder(count);
        for (int i = 0; i < count; i++) {
            out.append(c);
        }
        return out.toString();
    }

    private static void check(String what, ByteBuffer in, String want) {
        String got = Pictures.decode(in);
        if (!want.equals(got)) {
            throw new AssertionError(what + ": " + got);
        }
    }

    private static void refuseName(String what, ByteBuffer in) {
        if (Pictures.decode(in) != null) {
            throw new AssertionError(what);
        }
    }

    private static void checkSize(String what, byte[] head, int want) {
        int got = Pictures.header(head);
        if (got != want) {
            throw new AssertionError(what + ": " + got);
        }
    }

    private static void refuseHeader(String what, byte[] head, int want) {
        int got = Pictures.header(head);
        if (got != want) {
            throw new AssertionError(what + ": " + got);
        }
    }

    /** A stream that hands its bytes over one at a time. */
    private static InputStream oneAtATime(byte[] bytes) {
        return new FilterInputStream(new ByteArrayInputStream(bytes)) {
            @Override
            public int read(byte[] buffer, int offset, int length) throws IOException {
                return super.read(buffer, offset, Math.min(length, 1));
            }
        };
    }

    private static void checkStream(String what, byte[] bytes, int want) {
        checkStream(what, new ByteArrayInputStream(bytes), want);
    }

    private static void checkStream(String what, InputStream stream, int want) {
        int got = Pictures.readSize(stream);
        if (got != want) {
            throw new AssertionError(what + ": " + got);
        }
    }

    private static void refuseStream(String what, byte[] bytes, int want) {
        refuseStream(what, new ByteArrayInputStream(bytes), want);
    }

    private static void refuseStream(String what, InputStream stream, int want) {
        int got = Pictures.readSize(stream);
        if (got != want) {
            throw new AssertionError(what + ": " + got);
        }
    }
}
