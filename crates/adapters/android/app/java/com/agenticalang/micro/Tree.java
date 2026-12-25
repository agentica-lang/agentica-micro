package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** A tree of widgets, from the words that src/android_canvas.rs writes. src/tree.rs has checked it. */
final class Tree {
    // As in src/wire.agc of the package ui.
    static final int ROW = 0;
    static final int COL = 1;
    static final int BOX = 2;
    static final int SPACER = 3;
    static final int SCROLL = 4;
    static final int TEXT = 5;
    static final int BUTTON = 6;
    static final int TOGGLE = 7;
    static final int CHECKBOX = 8;
    static final int CHOICE = 9;
    static final int SLIDER = 10;
    static final int PROGRESS = 11;
    static final int FIELD = 12;
    static final int WEB = 13;

    static final int ENABLED = 1;
    static final int STRONG = 2;
    static final int MIDDLE = 4;
    static final int END = 8;

    /** Takes the room that is left in its row or column. */
    static final int FILL = 16;

    static final int PASSWORD = 32;

    /** The page of a web widget may run JavaScript (and use the bridge). */
    static final int SCRIPT = 64;

    private static final int START = 8;

    static final class Node {
        /** Its place in the tree, a parent before its children. */
        int number;

        int kind;
        int flags;
        int value;

        /** The words, or first the key of a scroll, a field or a web widget; the options of a choice. */
        String[] texts;

        Node[] children;

        boolean has(int flag) {
            return (flags & flag) != 0;
        }

        /**
         * Whether the view of `before` can show this one. Emptying a web page cannot: a new view takes its place,
         * without its history or scripts.
         */
        boolean follows(Node before) {
            return kind == before.kind
                    && has(FILL) == before.has(FILL)
                    && (kind != SCROLL && kind != FIELD && kind != WEB
                            || texts[0].equals(before.texts[0]))
                    && (kind != WEB || !texts[1].isEmpty() || before.texts[1].isEmpty());
        }
    }

    final int version;

    /** The number of the last value that the program has answered. */
    final int heard;

    final Node root;
    private int count;

    /** Whether the frame is a tree and not shapes. */
    static boolean in(ByteBuffer frame) {
        return frame.limit() > 0 && frame.getInt(0) == START;
    }

    Tree(ByteBuffer frame) {
        frame.position(4);
        version = frame.getInt();
        heard = frame.getInt();
        root = node(frame);
    }

    private Node node(ByteBuffer in) {
        Node node = new Node();
        node.number = count++;
        node.kind = in.getInt();
        node.flags = in.getInt();
        node.value = in.getInt();
        node.children = new Node[in.getInt()];
        node.texts = new String[in.getInt()];
        for (int i = 0; i < node.texts.length; i++) {
            node.texts[i] = text(in);
        }
        for (int i = 0; i < node.children.length; i++) {
            node.children[i] = node(in);
        }
        return node;
    }

    static String text(ByteBuffer in) {
        byte[] bytes = new byte[in.getInt()];
        in.get(bytes);
        in.position((in.position() + 3) & ~3);
        return new String(bytes, StandardCharsets.UTF_8);
    }
}
