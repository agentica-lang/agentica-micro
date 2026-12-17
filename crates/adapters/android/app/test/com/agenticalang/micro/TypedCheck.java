package com.agenticalang.micro;

import java.util.function.Consumer;

/** Plays what keyboards do and checks the text that a program ends with. */
final class TypedCheck implements Typed.Program {
    private static final String WOMAN = "\uD83D\uDC69";
    private static final String MAN = "\uD83D\uDC68";

    private final StringBuilder program = new StringBuilder();
    private final Typed typed = new Typed(this);

    public static void main(String[] args) {
        check("swipe typing", "hello you ", t -> {
            t.compose("hel");
            t.compose("hello");
            t.commit("hello");
            t.commit(" ");
            t.compose("yiu");
            t.compose("you");
            t.finish();
            t.commit(" ");
        });
        check("a corrected word", "the cat", t -> {
            t.commit("teh cat");
            t.region(0, 3);
            t.commit("the");
        });
        check("a dropped word", "a ", t -> {
            t.commit("a ");
            t.compose("word");
            t.compose("");
        });
        check("accents and emoji", "\u00F1e\u0301" + WOMAN, t -> {
            t.compose("n");
            t.compose("\u00F1");
            t.finish();
            t.commit("e\u0301");
            t.commit(MAN);
            t.erase(2);
            t.compose(MAN);
            t.compose(WOMAN);
        });
        check("a character at a time", "e", t -> {
            t.commit("e\u0301" + WOMAN);
            t.erasePoints(1);
            t.backspace();
        });
        check("an erasure inside a pair", "a", t -> {
            t.commit("a" + WOMAN);
            t.erase(1);
        });
        check("text before the composed part", "ac", t -> {
            t.commit("ab");
            t.compose("c");
            t.erase(1);
            t.compose("c");
        });
        check("text the keyboard does not know", "ow", t -> {
            t.commit("old ");
            t.forget();
            t.compose("w");
            t.erase(3);
            t.compose("w");
        });
        check("points the keyboard does not know", "o", t -> {
            t.commit("old");
            t.forget();
            t.commit("x");
            t.erasePoints(3);
        });
        check("a moved cursor", "onetwo", t -> {
            t.compose("one");
            t.forget();
            t.compose("t");
            t.compose("two");
        });
        check("enter", "one|two|", t -> {
            t.compose("one");
            t.enter();
            t.commit("two");
            t.commit("\n");
        });
        check("a word corrected after enter", "one|tri", t -> {
            t.commit("one");
            t.enter();
            t.commit("two");
            t.region(0, 3);
            t.commit("tri");
        });
        check("all points and more", "", t -> {
            t.commit(WOMAN);
            t.erasePoints(Integer.MAX_VALUE);
        });
        check("a long text composed, then forgotten", "x".repeat(5_000) + "y", t -> {
            t.compose("x".repeat(5_000));
            t.finish();
            t.region(0, 3);
            t.commit("y");
        });
        check("an empty field", "", t -> {
            t.backspace();
            t.erase(Integer.MAX_VALUE);
            t.erase(-1);
            t.erasePoints(-1);
            t.region(-5, 9);
            t.commit("");
        });
        check("a long paste", "x".repeat(9_999), t -> {
            t.commit("x".repeat(10_000));
            t.erase(1);
        });
    }

    private static void check(String name, String expected, Consumer<Typed> keys) {
        TypedCheck check = new TypedCheck();
        keys.accept(check.typed);
        if (!expected.contentEquals(check.program)) {
            throw new AssertionError(name + ": " + check.program);
        }
    }

    @Override
    public void erase(int count) {
        int known = program.codePointCount(0, program.length());
        program.setLength(program.offsetByCodePoints(program.length(), -Math.min(count, known)));
    }

    @Override
    public void add(String text) {
        program.append(text);
    }

    @Override
    public void enter() {
        program.append('|');
    }
}
