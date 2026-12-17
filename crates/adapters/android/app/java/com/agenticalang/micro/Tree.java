package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** A tree of widgets, from the words that src/canvas.rs writes. src/tree.rs has checked it. */
final class Tree {
    // As in boards/android/ui/wire.agc.
    static final int ROW = 0;
    static final int COL = 1;
    static final int BOX = 2;
    static final int SPACER = 3;
    static final int SCROLL = 4;
    static final int TEXT = 5;
    static final int BUTTON = 6;

    static final int ENABLED = 1;
    static final int STRONG = 2;
    static final int MIDDLE = 4;
    static final int END = 8;

    /** Takes the room that is left in its row or column. */
    static final int FILL = 16;

    private static final int START = 8;

    static final class Node {
        /** Its place in the tree, a parent before its children. */
        int number;

        int kind;
        int flags;
        int value;

        /** The words of a text or a button, or the key of a scroll. */
        String text;

        Node[] children;

        boolean has(int flag) {
            return (flags & flag) != 0;
        }

        /** Whether the view of `before` can show this one. */
        boolean follows(Node before) {
            return kind == before.kind
                    && has(FILL) == before.has(FILL)
                    && (kind != SCROLL || text.equals(before.text));
        }
    }

    final int version;
    final Node root;
    private int count;

    /** Whether the frame is a tree and not shapes. */
    static boolean in(ByteBuffer frame) {
        return frame.limit() > 0 && frame.getInt(0) == START;
    }

    Tree(ByteBuffer frame) {
        frame.position(4);
        version = frame.getInt();
        root = node(frame);
    }

    private Node node(ByteBuffer in) {
        Node node = new Node();
        node.number = count++;
        node.kind = in.getInt();
        node.flags = in.getInt();
        node.value = in.getInt();
        node.children = new Node[in.getInt()];
        if (node.kind == SCROLL || node.kind == TEXT || node.kind == BUTTON) {
            node.text = text(in);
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
