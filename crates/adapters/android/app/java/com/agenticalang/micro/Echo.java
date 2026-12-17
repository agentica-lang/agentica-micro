package com.agenticalang.micro;

/**
 * When a widget takes the value of a tree. The user is ahead of the program: a tree may come that has not seen the last
 * letter. Each value that a widget sends has a number, and a tree has the number of the last one that the program
 * answered.
 */
final class Echo {
    /** Of all the widgets. The program may outlive the activity. */
    private static int serial;

    private int sent;

    /** A finger is on the widget: what it shows is the user's. */
    boolean held;

    int send() {
        sent = ++serial;
        return sent;
    }

    boolean takes(int heard) {
        return !held && heard >= sent;
    }
}
