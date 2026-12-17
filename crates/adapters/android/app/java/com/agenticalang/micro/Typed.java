package com.agenticalang.micro;

/**
 * The last text a keyboard sent. A keyboard edits that text (it corrects the
 * word it is composing, for one), and the program only knows erasures at the
 * cursor and new text: this turns one into the other.
 */
final class Typed {
    interface Program {
        /** Removes `count` characters (code points) before the cursor. */
        void erase(int count);

        void add(String text);

        void enter();
    }

    /** Past this the text is forgotten: a keyboard looks back a word or two. */
    static final int MAX_LENGTH = 4096;

    private final Program program;
    private String text = "";

    /** The part being composed, which the next text replaces; empty for none. */
    private int start;

    private int end;

    Typed(Program program) {
        this.program = program;
    }

    String text() {
        return text;
    }

    boolean composing() {
        return start < end;
    }

    int start() {
        return composing() ? start : -1;
    }

    int end() {
        return composing() ? end : -1;
    }

    /** The cursor is somewhere else now. */
    void forget() {
        text = "";
        finish();
    }

    void finish() {
        region(0, 0);
        if (text.length() > MAX_LENGTH) {
            text = "";
        }
    }

    void region(int from, int to) {
        start = clamp(Math.min(from, to), text.length());
        end = clamp(Math.max(from, to), text.length());
    }

    void compose(String word) {
        int from = put(word);
        region(from, from + word.length());
    }

    void commit(String added) {
        if (added.equals("\n")) {
            enter();
            return;
        }
        put(added);
        finish();
    }

    void enter() {
        forget();
        program.enter();
    }

    /** Erases `count` chars before the composed part, or before the end. */
    void erase(int count) {
        int to = composing() ? start : text.length();
        int from = to - clamp(count, to);
        if (from > 0 && from < to && Character.isLowSurrogate(text.charAt(from))) {
            from--;
        }
        int before = clamp(count, MAX_LENGTH) - to;
        if (before > 0) {
            String rest = text.substring(to);
            program.erase(text.codePointCount(0, text.length()) + before);
            text = "";
            rewrite(rest);
        } else {
            rewrite(text.substring(0, from) + text.substring(to));
        }
        if (composing()) {
            region(start - (to - from), end - (to - from));
        }
    }

    void erasePoints(int count) {
        int to = composing() ? start : text.length();
        int known = text.codePointCount(0, to);
        int points = clamp(count, MAX_LENGTH);
        erase(points <= known ? to - text.offsetByCodePoints(to, -points) : points - known + to);
    }

    /** One press of a hardware backspace. */
    void backspace() {
        finish();
        erase(1);
    }

    /** Puts `added` over the composed part, or at the end; returns where. */
    private int put(String added) {
        int from = composing() ? start : text.length();
        int to = composing() ? end : text.length();
        rewrite(text.substring(0, from) + added + text.substring(to));
        return from;
    }

    private void rewrite(String next) {
        int same = 0;
        int most = Math.min(text.length(), next.length());
        while (same < most && text.charAt(same) == next.charAt(same)) {
            same++;
        }
        if (same > 0 && Character.isHighSurrogate(text.charAt(same - 1))) {
            same--;
        }
        int erased = text.codePointCount(same, text.length());
        if (erased > 0) {
            program.erase(erased);
        }
        if (same < next.length()) {
            program.add(next.substring(same));
        }
        text = next;
    }

    private static int clamp(int value, int most) {
        return Math.max(0, Math.min(value, most));
    }
}
