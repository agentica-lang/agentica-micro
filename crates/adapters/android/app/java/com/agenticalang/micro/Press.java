package com.agenticalang.micro;

/**
 * What a click on a view is for. The click comes after the finger lifts, and the view may show another widget by
 * then: it is for the one that the finger came down on.
 */
final class Press {
    int tree;
    int number;
    private boolean touched;

    void down(int tree, int number) {
        this.tree = tree;
        this.number = number;
        touched = true;
    }

    /** The finger left the view, or the view was disabled under it: it makes no click. */
    void cancel() {
        touched = false;
    }

    /** A click with no finger, such as one of a screen reader, is for what the view shows now. */
    void click(int tree, int number) {
        if (!touched) {
            this.tree = tree;
            this.number = number;
        }
        touched = false;
    }
}
