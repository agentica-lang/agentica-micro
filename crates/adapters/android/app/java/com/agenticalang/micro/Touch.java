package com.agenticalang.micro;

import java.util.Arrays;

/**
 * The fingers on the screen, each by the id Android gives it. A program hears of a finger from
 * its down until its up, or until a cancel takes every finger away at once (each with {@code
 * Up(id, -1, -1)}); a move or an up of a finger it has not heard down is not told, so what it
 * gets comes in down, moves, up for each id. The kinds are the ones {@code Native.event} takes.
 */
final class Touch {
    // Native's kinds, tied here so the two cannot drift apart: these are compile-time
    // constants, inlined by javac, so naming them does not load Native (whose static
    // initialiser loads the VM library) — TouchCheck still runs on a plain host.
    static final int DOWN = Native.DOWN;
    static final int MOVE = Native.MOVE;
    static final int UP = Native.UP;

    /** Where a touch goes: the screen sends it to {@code Native.event}. */
    interface Sink {
        void event(int kind, int pointer, float x, float y);
    }

    private final Sink sink;

    /** The ids of the fingers down, in the order they came down. */
    private int[] fingers = new int[0];

    Touch(Sink sink) {
        this.sink = sink;
    }

    void down(int pointer, float x, float y) {
        // A second down of a finger already down is not told: a program hears one down per
        // touch, then its moves, then its up.
        if (index(pointer) >= 0) {
            return;
        }
        fingers = Arrays.copyOf(fingers, fingers.length + 1);
        fingers[fingers.length - 1] = pointer;
        sink.event(DOWN, pointer, x, y);
    }

    void move(int pointer, float x, float y) {
        if (index(pointer) >= 0) {
            sink.event(MOVE, pointer, x, y);
        }
    }

    void up(int pointer, float x, float y) {
        int at = index(pointer);
        if (at >= 0) {
            int[] left = new int[fingers.length - 1];
            System.arraycopy(fingers, 0, left, 0, at);
            System.arraycopy(fingers, at + 1, left, at, left.length - at);
            fingers = left;
            sink.event(UP, pointer, x, y);
        }
    }

    /** The system took the touches away: every finger still down ends where it is not. */
    void cancel() {
        for (int pointer : fingers) {
            sink.event(UP, pointer, -1, -1);
        }
        fingers = new int[0];
    }

    private int index(int pointer) {
        for (int i = 0; i < fingers.length; i++) {
            if (fingers[i] == pointer) {
                return i;
            }
        }
        return -1;
    }
}
