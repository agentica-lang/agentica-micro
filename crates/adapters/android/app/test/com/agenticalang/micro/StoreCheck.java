package com.agenticalang.micro;

import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Set;
import java.util.TreeSet;

/**
 * Checks the prefix {@code Store.exchange} reads, encoded the way
 * {@code jni.rs} writes it: little-endian name length, name, value. A
 * buffer that keeps the default big-endian order would read the length
 * of "name" as 67108864 and refuse every call.
 */
final class StoreCheck {
    public static void main(String[] args) throws IOException {
        check("name and value", encoded("name", "Ada"), "name", "Ada");
        check("empty value", encoded("name", ""), "name", "");
        check("a path", encoded("sub/notes.txt", "hi"), "sub/notes.txt", "hi");

        for (String bad : new String[] {".", "./a.txt", "a/./b.txt", "../up.txt", "/root.txt"}) {
            if (Store.goodPath(bad)) {
                throw new AssertionError("path " + bad);
            }
        }
        if (Store.goodPath(repeat('n', 256)) || !Store.goodPath(repeat('n', 255))) {
            throw new AssertionError("part of 255 bytes");
        }
        for (String good : new String[] {".store-tmp", "a.txt", "sub/notes.txt"}) {
            if (!Store.goodPath(good)) {
                throw new AssertionError("path " + good);
            }
        }

        File dir = Files.createTempDirectory("store-check").toFile();
        try {
            writes(dir);
        } finally {
            delete(dir);
        }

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

    /**
     * A file the program names {@code .store-tmp} survives a later
     * write, and no temporary is left behind in the directory.
     */
    private static void writes(File dir) {
        try {
            File kept = new File(dir, ".store-tmp");
            File other = new File(dir, "other.txt");
            File nested = new File(dir, "sub/inner.txt");
            byte[] keep = "keep".getBytes(StandardCharsets.UTF_8);
            if (!Store.writeAtomically(kept, keep)
                    || !Store.writeAtomically(other, new byte[] {7})
                    || !Store.writeAtomically(nested, new byte[] {8, 9})) {
                throw new AssertionError("write");
            }
            if (!Arrays.equals(keep, Files.readAllBytes(kept.toPath()))) {
                throw new AssertionError("kept");
            }
            // The same path again: the new content replaces the old.
            byte[] second = "second".getBytes(StandardCharsets.UTF_8);
            if (!Store.writeAtomically(other, second)
                    || !Arrays.equals(second, Files.readAllBytes(other.toPath()))) {
                throw new AssertionError("overwritten");
            }
            // Orphans of a hard kill are swept at startup; a file the
            // program named .store-tmp is not one of them.
            Files.write(new File(dir, ".store-123.tmp").toPath(), new byte[] {1});
            Files.write(new File(dir, "sub/.store-9.tmp").toPath(), new byte[] {2});
            Store.sweepTemps(dir);
            if (!Arrays.equals(keep, Files.readAllBytes(kept.toPath()))) {
                throw new AssertionError("swept a program file");
            }
            Set<String> names = new TreeSet<>();
            for (File file : dir.listFiles()) {
                names.add(file.getName());
            }
            if (!names.equals(Set.of(".store-tmp", "other.txt", "sub"))) {
                throw new AssertionError("leftovers " + names);
            }
            if (new File(dir, "sub/.store-9.tmp").exists()) {
                throw new AssertionError("nested orphan");
            }
        } catch (IOException failure) {
            throw new AssertionError("write", failure);
        }
    }

    private static void delete(File file) {
        File[] inside = file.listFiles();
        if (inside != null) {
            for (File one : inside) {
                delete(one);
            }
        }
        if (!file.delete()) {
            throw new AssertionError("still there " + file);
        }
    }

    private static void refuse(String what, ByteBuffer in) {
        if (Store.decode(in) != null) {
            throw new AssertionError(what);
        }
    }
}
