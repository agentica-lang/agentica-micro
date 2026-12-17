package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.Scanner;

/** Prints the tree whose words, in hexadecimal, come on the standard input. */
final class TreeCheck {
    public static void main(String[] args) {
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

    private static void print(Tree.Node node, String in) {
        System.out.println(in + node.number + ": kind " + node.kind + " flags " + node.flags + " value "
                + node.value + " " + Arrays.toString(node.texts));
        for (Tree.Node child : node.children) {
            print(child, in + "  ");
        }
    }
}
