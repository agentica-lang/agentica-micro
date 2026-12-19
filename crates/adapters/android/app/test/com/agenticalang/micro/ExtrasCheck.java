package com.agenticalang.micro;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/**
 * Checks {@code Extras.boundedUtf8}: the clipboard text is cut at the byte
 * limit at a whole character, and nothing past the limit is encoded.
 * Run by hand (or as one more line in the {@code android} recipe, with the
 * platform jar on both classpaths, as {@code StoreCheck} runs):
 * {@code java -cp <classes>:<test>:<platform> com.agenticalang.micro.ExtrasCheck}
 */
final class ExtrasCheck {
    private static void check(String expected, String value, int limit) {
        byte[] got = Extras.boundedUtf8(value, limit);
        byte[] want = expected.getBytes(StandardCharsets.UTF_8);
        if (!Arrays.equals(want, got)) {
            throw new AssertionError(
                    "boundedUtf8(\"" + value + "\", " + limit + ") = \"" + new String(got, StandardCharsets.UTF_8)
                            + "\", want \"" + expected + "\"");
        }
    }

    public static void main(String[] args) {
        check("hello", "hello", 64);
        check("hel", "hello", 3);
        check("", "hello", 0);
        check("", "", 64);
        // ñ is two bytes: cut before it, not through it.
        check("a", "añb", 2);
        check("añ", "añb", 3);
        // An emoji is one code point of four bytes, one surrogate pair:
        // it is in whole or not at all.
        check("a", "a😀b", 4);
        check("a😀", "a😀b", 5);
        check("", "😀", 3);
        check("ñandú 😀", "ñandú 😀 y más", 12);
    }
}
