package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Scanner;

/** Prints the tree whose words, in hexadecimal, come on the standard input. */
final class TreeCheck {
    public static void main(String[] args) {
        checkFollows();
        ByteBuffer frame = ByteBuffer.allocate(Native.FRAME_BYTES).order(ByteOrder.nativeOrder());
        Scanner words = new Scanner(System.in);
        while (words.hasNext()) {
            frame.putInt(Integer.parseUnsignedInt(words.next(), 16));
        }
        frame.flip();
        if (!Tree.in(frame)) {
            throw new AssertionError("not a tree");
        }
        Tree tree = new Tree(frame);
        System.out.println("version " + tree.version + " heard " + tree.heard);
        print(tree.root, "");
    }

    /** A web view is reused by key and url, except when emptied: then a fresh view takes its place. */
    private static void checkFollows() {
        Tree.Node page = web("key", "https://example.com/");
        check(page.follows(web("key", "https://example.com/")), "same key and url");
        check(web("key", "https://example.net/").follows(page), "same key, another url");
        check(!web("other", "https://example.com/").follows(page), "another key");
        check(web("key", "").follows(web("key", "")), "blank follows blank");
        check(!web("key", "").follows(page), "emptied url follows the old page");
        check(web("key", "https://example.com/").follows(web("key", "")), "blank, then a url");
    }

    private static Tree.Node web(String key, String url) {
        Tree.Node node = new Tree.Node();
        node.kind = Tree.WEB;
        node.texts = new String[] {key, url};
        node.children = new Tree.Node[0];
        return node;
    }

    private static void check(boolean ok, String name) {
        if (!ok) {
            throw new AssertionError(name);
        }
    }

    private static void print(Tree.Node node, String in) {
        System.out.println(in + node.number + ": kind " + node.kind + " flags " + node.flags + " value "
                + node.value + " " + Arrays.toString(node.texts));
        for (Tree.Node child : node.children) {
            print(child, in + "  ");
        }
    }
}
