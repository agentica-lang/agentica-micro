package com.agenticalang.micro;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.IntBuffer;

/**
 * Loads a bundled PNG for {@code Canvas.load} ({@code canvas.rs} of micro-canvas).
 * The size is read from the PNG header and refused past the caps
 * before anything is decoded; only then does {@link BitmapFactory}
 * decode the picture, in {@code ARGB_8888} and unscaled. The pixels
 * are taken back with {@code Bitmap.getPixels}, which returns
 * non-premultiplied {@code 0xAARRGGBB} ints: the alpha of the file is
 * retained, and the colours of pixels with a low alpha may round on
 * the way. The bitmap is never drawn, only read, so it is decoded
 * with {@code inPremultiplied} false and no manual premultiplying or
 * unpremultiplying is done here (and {@code copyPixelsToBuffer} is
 * not used: it would hand over the raw stored layout, which is not
 * the contract above). Answers are the codes {@code canvas.rs}
 * names: a packed size, or -1 no asset, -2 not a PNG, -3 failure,
 * -4 a side past {@link #MAX_SIDE}.
 */
final class Pictures {
    /** As MAX_SIDE in image.rs of micro-canvas. */
    static final int MAX_SIDE = 2048;

    static final int NOT_THERE = -1;
    static final int NOT_PNG = -2;
    static final int FAILED = -3;
    static final int TOO_BIG = -4;

    /** Bytes of the PNG signature, chunk length, "IHDR" and the size. */
    private static final int HEADER = 24;

    private final AssetManager assets;

    Pictures(Context context) {
        // A null context (the host checks) leaves no assets: every
        // load then fails, as {@link #open} answers.
        assets = context == null ? null : context.getAssets();
    }

    /**
     * The asset under {@code name}, as a stream, or
     * null, with the refusal in {@code code} when given. A missing asset
     * ({@link FileNotFoundException}) is {@link #NOT_THERE}; any other
     * failure to open is {@link #FAILED}.
     */
    private InputStream open(String name, int[] code) {
        if (name == null || assets == null) {
            code[0] = FAILED;
            return null;
        }
        try {
            return assets.open(name);
        } catch (FileNotFoundException failure) {
            code[0] = NOT_THERE;
            return null;
        } catch (IOException | RuntimeException failure) {
            code[0] = FAILED;
            return null;
        }
    }

    /**
     * The packed size of the PNG at the head of {@code stream}, or a
     * refusal code: reads at most {@link #HEADER} bytes, however the
     * stream hands them over, so a truncated file is {@link #NOT_PNG}
     * and a failure to read is {@link #FAILED}.
     */
    static int readSize(InputStream stream) {
        byte[] head = new byte[HEADER];
        int read = 0;
        try {
            while (read < HEADER) {
                int got = stream.read(head, read, HEADER - read);
                if (got < 0) {
                    break;
                }
                read += got;
            }
        } catch (IOException failure) {
            return FAILED;
        }
        return read < HEADER ? NOT_PNG : header(head);
    }

    /**
     * The packed size {@code width << 12 | height} of the PNG in
     * {@code in} (the framing of {@link #open}), from its header alone,
     * or a refusal code. Nothing is decoded here.
     */
    int bounds(ByteBuffer in) {
        int[] code = {FAILED};
        String name = decode(in);
        InputStream stream = open(name, code);
        if (stream == null) {
            return code[0];
        }
        try (stream) {
            return readSize(stream);
        } catch (IOException failure) {
            return FAILED;
        }
    }

    /**
     * The PNG in {@code in} decoded into {@code out}, which must hold
     * exactly its pixels: the pixel count, or a refusal code. The
     * header is read and refused first, as in {@link #bounds}, and the
     * decoded size must still match it.
     */
    int pixels(ByteBuffer in, ByteBuffer out) {
        int[] code = {FAILED};
        String name = decode(in);
        InputStream stream = open(name, code);
        if (stream == null) {
            return code[0];
        }
        try (stream) {
            int size = readSize(stream);
            if (size < 0) {
                return size;
            }
            // The stream is at the first chunk after IHDR, and a PNG
            // may carry chunks before IDAT: open it again to decode.
            try (InputStream again = assets.open(name)) {
                BitmapFactory.Options options = new BitmapFactory.Options();
                options.inPreferredConfig = Bitmap.Config.ARGB_8888;
                options.inScaled = false;
                // Not drawn, only read back: unpremultiplied storage
                // keeps getPixels from rounding through a premultiply.
                options.inPremultiplied = false;
                Bitmap bitmap = BitmapFactory.decodeStream(again, null, options);
                if (bitmap == null) {
                    return NOT_PNG;
                }
                try {
                    int width = bitmap.getWidth();
                    int height = bitmap.getHeight();
                    if (width != size >> 12 || height != (size & 0xFFF)) {
                        return FAILED;
                    }
                    int count = width * height;
                    if (out.remaining() < count * 4) {
                        return FAILED;
                    }
                    out.order(ByteOrder.nativeOrder());
                    IntBuffer ints = out.asIntBuffer();
                    // One row of scratch at a time, never the picture:
                    // at most MAX_SIDE ints, whatever the height.
                    int[] row = new int[width];
                    for (int y = 0; y < height; y++) {
                        bitmap.getPixels(row, 0, width, 0, y, width, 1);
                        ints.put(row);
                    }
                    return count;
                } finally {
                    bitmap.recycle();
                }
            }
        } catch (IOException failure) {
            return FAILED;
        } catch (RuntimeException failure) {
            return FAILED;
        }
    }

    /**
     * The refusal for a size, or 0 when both sides fit the caps. The
     * sides are longs: a PNG size is an unsigned 32-bit count, and a
     * huge one (past the sign bit) is oversize, never a small or
     * negative side that slips past.
     */
    static int refusal(long width, long height) {
        if (width <= 0 || height <= 0) {
            return NOT_PNG;
        }
        if (width > MAX_SIDE || height > MAX_SIDE) {
            return TOO_BIG;
        }
        return 0;
    }

    /**
     * The packed size of the PNG whose first {@link #HEADER} bytes are
     * {@code head}, or a refusal code: the signature, the IHDR chunk
     * and its length (13, the size of its data) are checked, and the
     * size is refused past the caps, all before a decode could
     * allocate a pixel.
     */
    static int header(byte[] head) {
        if (head == null || head.length < HEADER) {
            return NOT_PNG;
        }
        int[] signature = {0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A};
        for (int i = 0; i < signature.length; i++) {
            if ((head[i] & 0xFF) != signature[i]) {
                return NOT_PNG;
            }
        }
        if (head[8] != 0 || head[9] != 0 || head[10] != 0 || head[11] != 13) {
            return NOT_PNG;
        }
        if (head[12] != 'I' || head[13] != 'H' || head[14] != 'D' || head[15] != 'R') {
            return NOT_PNG;
        }
        long width = bigEndian(head, 16);
        long height = bigEndian(head, 20);
        int refuse = refusal(width, height);
        if (refuse != 0) {
            return refuse;
        }
        return ((int) width << 12) | (int) height;
    }

    /** The unsigned big-endian 32-bit count at {@code at}. */
    private static long bigEndian(byte[] bytes, int at) {
        return ((bytes[at] & 0xFFL) << 24)
                | ((bytes[at + 1] & 0xFFL) << 16)
                | ((bytes[at + 2] & 0xFFL) << 8)
                | (bytes[at + 3] & 0xFFL);
    }

    /**
     * The framed name of {@code in}: a little-endian length (as
     * {@code jni.rs} writes it), then the name's bytes. Null when the
     * framing is malformed or the name is past 256 bytes. A buffer
     * reads big-endian by default, so the order is set here, never
     * inherited, on a duplicate that leaves {@code in} where it was.
     */
    static String decode(ByteBuffer in) {
        if (in == null || in.remaining() < 4) {
            return null;
        }
        ByteBuffer view = in.duplicate();
        view.order(ByteOrder.LITTLE_ENDIAN);
        int length = view.getInt();
        if (length <= 0 || length > 256 || length > view.remaining()) {
            return null;
        }
        byte[] bytes = new byte[length];
        view.get(bytes);
        return new String(bytes, java.nio.charset.StandardCharsets.UTF_8);
    }
}
