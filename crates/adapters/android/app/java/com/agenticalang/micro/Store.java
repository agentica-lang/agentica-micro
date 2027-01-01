package com.agenticalang.micro;

import android.content.Context;
import android.content.SharedPreferences;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.StandardOpenOption;

/**
 * The Java side of the {@code Store} host module ({@code boards/android/store.agc},
 * {@code store.rs} of micro-hosted): key-value pairs in the app's SharedPreferences, private
 * files under its filesDir and bundled assets read-only. Every size is bounded
 * here as in Rust, and a failure is a negative answer, never an exception
 * across JNI. The activity passes its application context through
 * {@code Native.start}, where this store is made, like {@code Sockets}.
 */
final class Store {
    // Operation numbers, as in store.rs of micro-hosted.
    private static final int KV_GET = 0;
    private static final int KV_SET = 1;
    private static final int KV_DELETE = 2;
    private static final int READ_FILE = 3;
    private static final int WRITE_FILE = 4;
    private static final int READ_ASSET = 5;

    // The limits of boards/android/store.agc, in bytes.
    private static final int MAX_NAME = 256;
    private static final int MAX_VALUE = 64 << 10;
    private static final int MAX_FILE = 1 << 20;

    private static final int NOT_THERE = -1;
    private static final int TOO_BIG = -2;
    private static final int FAILED = -3;

    private final Context app;

    Store(Context context) {
        app = context == null ? null : context.getApplicationContext();
        if (app != null) {
            // A hard kill between the write and the rename leaves its
            // temporary behind; sweep those at startup (only that
            // pattern, never a file the program named).
            sweepTemps(app.getFilesDir());
        }
    }

    /** Deletes every {@code .store-*.tmp} under {@code root}, recursively. */
    static void sweepTemps(File root) {
        File[] files = root.listFiles();
        if (files == null) {
            return;
        }
        for (File file : files) {
            if (file.isDirectory()) {
                sweepTemps(file);
            } else if (file.getName().startsWith(".store-")
                    && file.getName().endsWith(".tmp")) {
                file.delete();
            }
        }
    }

    /**
     * {@code in} holds a little-endian name length, the name and then the
     * value; the answer is how many bytes were written to {@code out}, or a
     * negative {@link #NOT_THERE}/{@link #TOO_BIG}/{@link #FAILED}.
     */
    synchronized int exchange(int op, ByteBuffer in, ByteBuffer out) {
        try {
            if (app == null) {
                return FAILED;
            }
            Object[] parts = decode(in);
            if (parts == null) {
                return FAILED;
            }
            String name = (String) parts[0];
            byte[] value = (byte[]) parts[1];
            switch (op) {
                case KV_GET:
                    return get(name, out);
                case KV_SET:
                    return set(name, value);
                case KV_DELETE:
                    return delete(name);
                case READ_FILE:
                    return readFile(name, out);
                case WRITE_FILE:
                    return writeFile(name, value);
                case READ_ASSET:
                    return readAsset(name, out);
                default:
                    return FAILED;
            }
        } catch (Throwable failure) {
            return FAILED;
        }
    }

    /**
     * The name and value of {@code in}: a little-endian name length (as
     * {@code jni.rs} writes it), the name and then the value. Null when
     * the prefix is malformed or the name is past {@link #MAX_NAME}. A
     * buffer reads big-endian by default, so the order is set here,
     * never inherited from whoever filled it.
     */
    static Object[] decode(ByteBuffer in) {
        if (in == null || in.remaining() < 4) {
            return null;
        }
        ByteBuffer view = in.duplicate();
        view.order(ByteOrder.LITTLE_ENDIAN);
        int nameLength = view.getInt();
        if (nameLength < 1
                || nameLength > MAX_NAME
                || nameLength > view.remaining()) {
            return null;
        }
        byte[] nameBytes = new byte[nameLength];
        view.get(nameBytes);
        byte[] value = new byte[view.remaining()];
        view.get(value);
        return new Object[] {
            new String(nameBytes, StandardCharsets.UTF_8), value
        };
    }

    private int get(String name, ByteBuffer out) {
        if (out == null || badKey(name)) {
            return FAILED;
        }
        String value = preferences().getString(name, null);
        if (value == null) {
            return NOT_THERE;
        }
        byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
        return put(bytes, MAX_VALUE, out);
    }

    private int set(String name, byte[] value) {
        if (badKey(name)) {
            return FAILED;
        }
        if (value.length > MAX_VALUE) {
            return TOO_BIG;
        }
        String text = new String(value, StandardCharsets.UTF_8);
        return preferences().edit().putString(name, text).commit() ? 0 : FAILED;
    }

    private int delete(String name) {
        if (badKey(name)) {
            return FAILED;
        }
        return preferences().edit().remove(name).commit() ? 0 : FAILED;
    }

    private int readFile(String name, ByteBuffer out) {
        if (out == null) {
            return FAILED;
        }
        File file = confined(name);
        if (file == null) {
            return FAILED;
        }
        if (!file.isFile()) {
            return NOT_THERE;
        }
        try (InputStream in = new FileInputStream(file)) {
            byte[] bytes = readUpTo(in, MAX_FILE);
            return bytes == null ? TOO_BIG : put(bytes, MAX_FILE, out);
        } catch (IOException failure) {
            return FAILED;
        }
    }

    private int writeFile(String name, byte[] value) {
        if (value.length > MAX_FILE) {
            return TOO_BIG;
        }
        File file = confined(name);
        if (file == null) {
            return FAILED;
        }
        return writeAtomically(file, value) ? 0 : FAILED;
    }

    /**
     * Writes {@code value} to a fresh temporary beside {@code file} and
     * renames it over, so a failure never leaves a partial file under
     * the name. The temporary is unique per write (never a name the
     * program can hold) and is cleaned up when the rename does not
     * happen.
     */
    static boolean writeAtomically(File file, byte[] value) {
        File parent = file.getParentFile();
        File temp = null;
        try {
            if (parent != null) {
                parent.mkdirs();
            }
            temp = File.createTempFile(".store-", ".tmp", parent);
            try (FileOutputStream out = new FileOutputStream(temp)) {
                out.write(value);
                out.getFD().sync();
            }
            if (!temp.renameTo(file)) {
                return false;
            }
            temp = null;
            syncDir(parent);
            return true;
        } catch (IOException failure) {
            return false;
        } finally {
            if (temp != null) {
                temp.delete();
            }
        }
    }

    /** Syncs a directory after a rename in it, best effort. */
    private static void syncDir(File parent) {
        if (parent == null) {
            return;
        }
        try (FileChannel channel =
                FileChannel.open(parent.toPath(), StandardOpenOption.READ)) {
            channel.force(true);
        } catch (Throwable ignored) {
            // Some filesystems refuse to sync a directory; the rename
            // already happened, so this only hardens against power loss.
        }
    }

    private int readAsset(String name, ByteBuffer out) {
        if (out == null || !goodPath(name)) {
            return FAILED;
        }
        try {
            // A directory lists its members; like readFile, that is
            // "not there", not a failure to open.
            String[] listed = app.getAssets().list(name);
            if (listed != null && listed.length > 0) {
                return NOT_THERE;
            }
        } catch (IOException failure) {
            return FAILED;
        }
        try (InputStream in = app.getAssets().open(name)) {
            byte[] bytes = readUpTo(in, MAX_FILE);
            return bytes == null ? TOO_BIG : put(bytes, MAX_FILE, out);
        } catch (FileNotFoundException failure) {
            return NOT_THERE;
        } catch (IOException failure) {
            return FAILED;
        }
    }

    private SharedPreferences preferences() {
        return app.getSharedPreferences("store", Context.MODE_PRIVATE);
    }

    /** The file of {@code name} under filesDir, or null when it escapes it. */
    private File confined(String name) {
        if (!goodPath(name)) {
            return null;
        }
        try {
            File root = app.getFilesDir().getCanonicalFile();
            File file = new File(root, name).getCanonicalFile();
            String path = file.getPath();
            if (!path.startsWith(root.getPath() + File.separator)) {
                return null;
            }
            return file;
        } catch (IOException failure) {
            return null;
        }
    }

    private static int put(byte[] bytes, int max, ByteBuffer out) {
        if (bytes.length > max || bytes.length > out.remaining()) {
            return TOO_BIG;
        }
        out.clear();
        out.put(bytes);
        return bytes.length;
    }

    /** All of {@code in}, or null when there is more than {@code max} bytes. */
    private static byte[] readUpTo(InputStream in, int max) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.min(max, 8192) + 1);
        byte[] chunk = new byte[8192];
        int total = 0;
        for (int n = in.read(chunk); n >= 0; n = in.read(chunk)) {
            total += n;
            if (total > max) {
                return null;
            }
            out.write(chunk, 0, n);
        }
        return out.toByteArray();
    }

    private static boolean badKey(String name) {
        // The limit is in UTF-8 bytes, as decode() measures the name.
        return name == null
                || name.isEmpty()
                || name.getBytes(StandardCharsets.UTF_8).length > MAX_NAME
                || name.indexOf('\0') >= 0;
    }

    static boolean goodPath(String name) {
        if (badKey(name) || name.startsWith("/") || name.indexOf('\\') >= 0) {
            return false;
        }
        for (String part : name.split("/", -1)) {
            if (part.isEmpty()
                    || part.equals(".")
                    || part.equals("..")
                    || part.getBytes(StandardCharsets.UTF_8).length > 255) {
                return false;
            }
        }
        return true;
    }
}
