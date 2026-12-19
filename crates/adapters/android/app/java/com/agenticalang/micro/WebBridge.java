package com.agenticalang.micro;

import android.webkit.JavascriptInterface;
import java.util.function.Consumer;

/**
 * A web page's one way to speak, there only while its JavaScript is on. Public, so the web view's reflection can
 * call into it from any page it shows; the text goes to the sink as it arrived.
 */
public final class WebBridge {
    private final Consumer<String> onMessage;

    WebBridge(Consumer<String> onMessage) {
        this.onMessage = onMessage;
    }

    @JavascriptInterface
    public void postMessage(String text) {
        // On the bridge thread: hands the text over without touching the screen.
        onMessage.accept(text == null ? "" : text);
    }
}
