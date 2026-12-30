package com.agenticalang.micro;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Locale;

/**
 * Checks {@code Extras.boundedUtf8}: the clipboard text is cut at the byte
 * limit at a whole character, and nothing past the limit is encoded; and
 * {@code Extras.tag}, the language that a program reads.
 * The recipe {@code android-java-check} runs it, with the platform jar on the
 * classpath.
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

    private static void checkTag(String expected, Locale first) {
        String got = Extras.tag(first);
        if (!expected.equals(got)) {
            throw new AssertionError("tag(" + first + ") = \"" + got + "\", want \"" + expected + "\"");
        }
    }

    public static void main(String[] args) {
        for (String same : new String[] {
            "pt-BR", "tr", "zh-Hans-CN", "es-419", "ar-EG-u-nu-latn", "x-private", "und", "und-ES"
        }) {
            checkTag(same, Locale.forLanguageTag(same));
        }
        // Java may keep an old code of a language; its tag has the new one.
        checkTag("he-IL", Locale.forLanguageTag("iw-IL"));
        checkTag("id-ID", Locale.forLanguageTag("in-ID"));
        checkTag("und", Locale.ROOT);
        // The first of an empty list.
        checkTag("und", null);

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
        // A lone surrogate (in either half, or a reversed pair) has no
        // UTF-8: it reads '?' wherever it stands, cut or whole.
        check("a?b?c", "a\uD800b\uDC00c", 64);
        check("a?", "a\uD800b", 2);
        check("a", "a\uD800b", 1);
    }
}
