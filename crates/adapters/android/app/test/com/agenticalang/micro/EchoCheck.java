package com.agenticalang.micro;

/** Checks when a widget takes the value of a tree. */
final class EchoCheck {
    public static void main(String[] args) {
        Echo field = new Echo();
        Echo other = new Echo();
        check("nothing was sent", field, 0, true);
        int first = field.send();
        int second = field.send();
        check("the answer to the first letter only", field, first, false);
        check("the answer to all", field, second, true);
        check("another widget", other, 0, true);
        int third = other.send();
        check("a later value of another widget", field, second, true);
        field.held = true;
        check("a finger on it", field, third, false);
    }

    private static void check(String name, Echo echo, int heard, boolean takes) {
        if (echo.takes(heard) != takes) {
            throw new AssertionError(name);
        }
    }
}
