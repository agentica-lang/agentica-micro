package com.agenticalang.micro;

/** Checks which widget a click is for. */
final class PressCheck {
    private static final Press press = new Press();

    public static void main(String[] args) {
        press.down(1, 5);
        click("the tree changes under the finger", 2, 6, 1, 5);
        click("no finger", 2, 6, 2, 6);
        press.down(2, 5);
        press.cancel();
        click("a finger that left, and then no finger", 3, 6, 3, 6);
        press.down(5, 5);
        press.cancel();
        click("a button disabled under the finger, and then enabled", 7, 5, 7, 5);
        press.down(3, 5);
        press.down(4, 7);
        click("the last finger", 5, 8, 4, 7);
    }

    /** Clicks while the view shows widget `number` of `tree`. */
    private static void click(String name, int tree, int number, int forTree, int forNumber) {
        press.click(tree, number);
        if (press.tree != forTree || press.number != forNumber) {
            throw new AssertionError(name + ": tree " + press.tree + " widget " + press.number);
        }
    }
}
