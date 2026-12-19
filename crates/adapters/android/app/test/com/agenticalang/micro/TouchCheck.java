package com.agenticalang.micro;

import java.util.ArrayList;
import java.util.List;

/**
 * Checks that every finger is followed: its own down, moves and up, and one cancel ends them
 * all.
 */
final class TouchCheck {
    private static final List<String> seen = new ArrayList<>();
    private static final Touch touch =
            new Touch(
                    (kind, pointer, x, y) ->
                            seen.add(
                                    (kind == Touch.DOWN
                                            ? "down"
                                            : kind == Touch.MOVE ? "move" : "up")
                                            + " "
                                            + pointer
                                            + " "
                                            + x
                                            + " "
                                            + y));

    public static void main(String[] args) {
        touch.move(7, 1, 2);
        touch.up(7, 1, 2);
        check("nothing before a down");
        touch.down(7, 1, 2);
        touch.down(9, 5, 6);
        touch.move(9, 6, 6);
        touch.move(7, 2, 2);
        touch.up(9, 6, 6);
        touch.move(9, 7, 6);
        touch.up(9, 7, 6);
        touch.move(7, 3, 2);
        touch.up(7, 3, 2);
        check(
                "two fingers",
                "down 7 1.0 2.0",
                "down 9 5.0 6.0",
                "move 9 6.0 6.0",
                "move 7 2.0 2.0",
                "up 9 6.0 6.0",
                "move 7 3.0 2.0",
                "up 7 3.0 2.0");
        touch.down(3, 0, 0);
        touch.down(4, 8, 8);
        touch.cancel();
        touch.move(3, 1, 0);
        check(
                "a cancel takes every finger away",
                "down 3 0.0 0.0",
                "down 4 8.0 8.0",
                "up 3 -1.0 -1.0",
                "up 4 -1.0 -1.0");
        touch.down(7, 4, 4);
        touch.up(7, 4, 4);
        touch.down(7, 9, 9);
        check(
                "an id comes again for a new touch",
                "down 7 4.0 4.0",
                "up 7 4.0 4.0",
                "down 7 9.0 9.0");
        touch.down(7, 5, 5);
        touch.move(7, 6, 5);
        check("a second down of a finger already down is not told", "move 7 6.0 5.0");
        touch.up(7, 6, 5);
        check("its up is still told", "up 7 6.0 5.0");
    }

    private static void check(String name, String... expected) {
        List<String> want = List.of(expected);
        if (!seen.equals(want)) {
            throw new AssertionError(name + ": was " + seen + ", not " + want);
        }
        seen.clear();
    }
}
