package com.agenticalang.micro;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.CompoundButton;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.RadioButton;
import android.widget.RadioGroup;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.regex.Pattern;

/** Shows a tree as Android's own widgets. A view stays while a tree has the same kind in its place. */
final class Widgets extends FrameLayout {
    private static final int BACKGROUND = 0xFF0E0E14;
    private static final int PANEL = 0xFF1C1C26;
    private static final int ACCENT = 0xFF22D3EE;
    private static final int ON_ACCENT = 0xFF06222A;
    private static final int QUIET = 0xFF3A3A4C;
    private static final int DISABLED = 0xFF272733;
    private static final int WORDS = 0xFFFFFFFF;
    private static final int MUTED = 0xFFA0A0B0;
    private static final int RIPPLE = 0x33FFFFFF;

    // In dp, and the words in sp: they follow the size the user chose for the phone.
    private static final int TOUCH = 48;
    private static final int GAP = 12;
    private static final int PADDING = 16;
    private static final int RADIUS = 12;
    private static final int BODY_SIZE = 16;
    private static final int TITLE_SIZE = 22;
    private static final int NOTE_SIZE = 13;

    /** What a slider and a progress bar count to, as STEPS in wire.agc. */
    private static final int STEPS = 1000;

    /** More options than these are a list. */
    private static final int SIDE_BY_SIDE = 4;

    private static final int FADE_MS = 150;
    private static final int MAX_TYPED = 8000;
    private static final Pattern CONTROL = Pattern.compile("\\p{Cc}");

    /** The text on its way to the program; UTF-8 has 3 bytes at most for a character of Java. */
    private static final ByteBuffer typed = ByteBuffer.allocateDirect(MAX_TYPED * 3);

    /** Half the typed budget, less the joining newline: two halves join to no more than MAX_TYPED. */
    private static final int HALF_TYPED = (MAX_TYPED - 1) / 2;

    // The news of a web page, in the value of its widget event, as in wire.agc.
    private static final int WEB_LOADED = 0;
    private static final int WEB_FAILED = 1;
    private static final int WEB_MESSAGE = 2;
    private static final int WEB_TITLE = 3;

    private static final int MATCH = LayoutParams.MATCH_PARENT;
    private static final int WRAP = LayoutParams.WRAP_CONTENT;

    private final float density = getResources().getDisplayMetrics().density;
    private final Rect window = new Rect();
    private final int[] place = new int[2];
    private int version;
    private int heard;

    /** While a tree is put on the screen: what the widgets say then is not from the user. */
    private boolean showing;

    Widgets(Context context) {
        super(context);
        setBackgroundColor(BACKGROUND);
        setVisibility(INVISIBLE);
        // A touch beside the widgets is not for the screen under them.
        setClickable(true);
        // It takes the first focus, so a field does not open the keyboard by itself.
        setFocusableInTouchMode(true);
    }

    void show(Tree tree) {
        version = tree.version;
        heard = tree.heard;
        showing = true;
        put(this, 0, tree.root);
        showing = false;
        setVisibility(VISIBLE);
    }

    boolean shown() {
        return getVisibility() == VISIBLE;
    }

    /** Shapes take their place. */
    void clear() {
        if (getVisibility() == INVISIBLE) {
            return;
        }
        View[] gone = new View[getChildCount()];
        for (int i = 0; i < gone.length; i++) {
            gone[i] = getChildAt(i);
        }
        removeAllViews();
        for (View view : gone) {
            destroy(view);
        }
        setVisibility(INVISIBLE);
    }

    /** Pauses the web pages on the screen, as the activity pauses. */
    void pause() {
        visit(this, true);
    }

    /** Resumes the web pages on the screen, as the activity resumes. */
    void resume() {
        visit(this, false);
    }

    private static void visit(View view, boolean pause) {
        if (view instanceof WebView) {
            if (pause) {
                ((WebView) view).onPause();
            } else {
                ((WebView) view).onResume();
            }
        } else if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                visit(group.getChildAt(i), pause);
            }
        }
    }

    /** When there is no field to type in any more. */
    private void hideKeyboard() {
        if (!(findFocus() instanceof EditText)) {
            getContext()
                    .getSystemService(InputMethodManager.class)
                    .hideSoftInputFromWindow(getWindowToken(), 0);
        }
    }

    /** Once a frame: the keyboard covers the bottom of a full screen window. */
    void fit() {
        if (getVisibility() == INVISIBLE) {
            return;
        }
        getWindowVisibleDisplayFrame(window);
        getLocationOnScreen(place);
        int covered = Math.max(place[1] + getHeight() - window.bottom, 0);
        if (covered != getPaddingBottom()) {
            setPadding(0, 0, 0, covered);
        }
    }

    private int dp(float size) {
        return Math.round(size * density);
    }

    /** The tag of a view. */
    private static final class Shown {
        Tree.Node node;
        final Press press = new Press();
        final Echo echo = new Echo();

        /** A finger is on it, as far as it heard: one that is disabled hears nothing. */
        boolean touched;

        /** A web widget's bridge to its page; null for the other views. */
        Bridge bridge;

        /** The node and its tree's version, paired when put on the screen. Volatile for the bridge thread. */
        volatile At at;

        /** Its view left the screen: news from it, queued or not, goes nowhere. Volatile for the bridge thread. */
        volatile boolean gone;
    }

    /** A node with the version of the tree that showed it. */
    private static final class At {
        final Tree.Node node;
        final int tree;

        At(Tree.Node node, int tree) {
            this.node = node;
            this.tree = tree;
        }
    }

    /** Makes the child of `parent` at `index` show `node`. */
    private void put(ViewGroup parent, int index, Tree.Node node) {
        View view = parent.getChildAt(index);
        Shown shown = view == null ? null : (Shown) view.getTag();
        Tree.Node before = shown == null ? null : shown.node;
        // A view whose renderer went away is replaced too, not reused.
        if (before == null || shown.gone || !node.follows(before)) {
            if (view != null) {
                parent.removeViewAt(index);
                destroy(view);
            }
            before = null;
            shown = new Shown();
            view = make(node, shown);
            view.setTag(shown);
            parent.addView(view, index, place(parent, index, node));
        }
        shown.node = node;
        if (node.kind == Tree.WEB) {
            shown.at = new At(node, version);
        }
        update(view, before, shown);
        // A choice and a web view keep their own children: they are not in the tree.
        if (view instanceof ViewGroup && node.kind != Tree.CHOICE && node.kind != Tree.WEB) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < node.children.length; i++) {
                put(group, i, node.children[i]);
            }
            int extra = group.getChildCount() - node.children.length;
            // It asks for a layout, also when it has nothing to remove.
            if (extra > 0) {
                View[] gone = new View[extra];
                for (int i = 0; i < extra; i++) {
                    gone[i] = group.getChildAt(node.children.length + i);
                }
                group.removeViews(node.children.length, extra);
                for (View lost : gone) {
                    destroy(lost);
                }
            }
        }
    }

    private ViewGroup.LayoutParams place(ViewGroup parent, int index, Tree.Node node) {
        if (!(parent instanceof LinearLayout)) {
            // A web view in a frame takes the frame, as the root takes this screen.
            return new LayoutParams(MATCH, node.kind == Tree.WEB || parent == this ? MATCH : WRAP);
        }
        boolean row = ((LinearLayout) parent).getOrientation() == LinearLayout.HORIZONTAL;
        boolean wide = node.kind == Tree.SLIDER
                || node.kind == Tree.PROGRESS
                || node.kind == Tree.FIELD
                || node.kind == Tree.WEB;
        boolean fills = node.has(Tree.FILL) || row && wide || node.kind == Tree.WEB;
        // A spacer that takes the height of its row would take all there is.
        int height = fills && !row || node.kind == Tree.SPACER ? 0 : WRAP;
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(
                !row ? MATCH : fills ? 0 : WRAP, height, fills ? 1 : 0);
        int gap = index == 0 ? 0 : dp(GAP);
        at.setMargins(row ? gap : 0, row ? 0 : gap, 0, 0);
        return at;
    }

    private View make(Tree.Node node, Shown shown) {
        Context context = getContext();
        switch (node.kind) {
            case Tree.ROW: {
                LinearLayout row = new LinearLayout(context);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBaselineAligned(false);
                return row;
            }
            case Tree.COL: {
                LinearLayout column = new LinearLayout(context);
                column.setOrientation(LinearLayout.VERTICAL);
                return column;
            }
            case Tree.BOX: {
                FrameLayout box = new FrameLayout(context);
                box.setPadding(dp(PADDING), dp(PADDING), dp(PADDING), dp(PADDING));
                box.setBackground(shape(PANEL));
                return box;
            }
            case Tree.SPACER:
                return new View(context);
            case Tree.SCROLL: {
                ScrollView scroll = new ScrollView(context);
                scroll.setFillViewport(true);
                return scroll;
            }
            case Tree.TEXT:
                return oneLine(new TextView(context));
            case Tree.BUTTON: {
                Button button = new Button(context);
                button.setAllCaps(false);
                button.setMinimumHeight(dp(TOUCH));
                button.setPadding(dp(PADDING), 0, dp(PADDING), 0);
                button.setTextSize(TypedValue.COMPLEX_UNIT_SP, BODY_SIZE);
                tellPresses(button, shown);
                return oneLine(button);
            }
            case Tree.TOGGLE:
                return checked(new Switch(context), shown);
            case Tree.CHECKBOX:
                return checked(new CheckBox(context), shown);
            case Tree.CHOICE: {
                RadioGroup group = new RadioGroup(context);
                group.setMinimumHeight(dp(TOUCH));
                group.setOnCheckedChangeListener((g, option) -> {
                    if (option >= 0) {
                        tellValue(shown, option);
                    }
                });
                return group;
            }
            case Tree.SLIDER: {
                SeekBar bar = new SeekBar(context);
                bar.setMax(STEPS);
                bar.setMinimumHeight(dp(TOUCH));
                keepFinger(bar, shown);
                bar.setOnSeekBarChangeListener(slides(shown));
                return bar;
            }
            case Tree.PROGRESS: {
                ProgressBar bar =
                        new ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal);
                bar.setMax(STEPS);
                return bar;
            }
            case Tree.FIELD: {
                EditText field = new EditText(context);
                InputFilter plain = (text, start, end, into, from, to) ->
                        plain(text.subSequence(start, end).toString());
                field.setFilters(
                        new InputFilter[] {plain, new InputFilter.LengthFilter(MAX_TYPED)});
                field.setOnFocusChangeListener((v, focused) -> {
                    if (!focused) {
                        // Another field may get it now.
                        post(this::hideKeyboard);
                    }
                });
                field.setMinimumHeight(dp(TOUCH));
                field.addTextChangedListener(types(shown));
                return field;
            }
            case Tree.WEB: {
                WebView web = new WebView(context);
                web.setFocusableInTouchMode(true);
                web.setWebViewClient(client(shown));
                web.setOnKeyListener((v, keyCode, event) -> {
                    // Back goes to the page while it can go back and has the focus; holding it does not go again.
                    if (keyCode == KeyEvent.KEYCODE_BACK
                            && event.getAction() == KeyEvent.ACTION_DOWN
                            && web.canGoBack()) {
                        if (event.getRepeatCount() == 0) {
                            web.goBack();
                        }
                        return true;
                    }
                    return false;
                });
                shown.bridge = new Bridge(shown, web);
                script(web, shown, node.has(Tree.SCRIPT));
                return web;
            }
            default:
                throw new IllegalStateException("unknown widget " + node.kind);
        }
    }

    /** Sets what changed; `before` is null for a new view. */
    private void update(View view, Tree.Node before, Shown shown) {
        Tree.Node node = shown.node;
        boolean renamed = before == null || !Arrays.equals(before.texts, node.texts);
        boolean flagged = before == null || before.flags != node.flags;
        boolean enabled = node.has(Tree.ENABLED);
        if (flagged && node.kind >= Tree.BUTTON && node.kind != Tree.PROGRESS && node.kind != Tree.WEB) {
            view.setEnabled(enabled);
            if (!enabled) {
                // A finger on it makes no click, and the view does not hear it lift.
                view.setPressed(false);
                shown.press.cancel();
                shown.echo.held = false;
                shown.touched = false;
            }
        }
        boolean takes = shown.echo.takes(heard);
        switch (node.kind) {
            case Tree.TEXT:
                if (renamed) {
                    ((TextView) view).setText(node.texts[0]);
                }
                if (flagged || before.value != node.value) {
                    look((TextView) view, node);
                }
                break;
            case Tree.BUTTON: {
                Button button = (Button) view;
                if (renamed) {
                    button.setText(node.texts[0]);
                }
                if (flagged) {
                    boolean strong = node.has(Tree.STRONG);
                    button.setTextColor(!enabled ? MUTED : strong ? ON_ACCENT : WORDS);
                    button.setBackground(new RippleDrawable(
                            ColorStateList.valueOf(RIPPLE),
                            shape(!enabled ? DISABLED : strong ? ACCENT : QUIET),
                            null));
                }
                break;
            }
            case Tree.TOGGLE:
            case Tree.CHECKBOX: {
                CompoundButton button = (CompoundButton) view;
                if (renamed) {
                    button.setText(node.texts[0]);
                }
                // It starts the animation of the thumb again, also with the same state.
                if (takes && button.isChecked() != (node.value != 0)) {
                    button.setChecked(node.value != 0);
                }
                break;
            }
            case Tree.CHOICE: {
                RadioGroup group = (RadioGroup) view;
                if (renamed) {
                    options(group, node.texts, shown);
                }
                if (renamed || flagged) {
                    for (int i = 0; i < group.getChildCount(); i++) {
                        group.getChildAt(i).setEnabled(enabled);
                    }
                }
                if (takes || renamed) {
                    group.check(node.value);
                }
                break;
            }
            case Tree.SLIDER:
            case Tree.PROGRESS: {
                ProgressBar bar = (ProgressBar) view;
                if (takes && bar.getProgress() != node.value) {
                    bar.setProgress(node.value, before != null);
                }
                break;
            }
            case Tree.FIELD: {
                EditText field = (EditText) view;
                if (renamed) {
                    field.setHint(node.texts[2]);
                }
                boolean password = node.has(Tree.PASSWORD);
                if (before == null || before.has(Tree.PASSWORD) != password) {
                    int start = field.getSelectionStart();
                    int end = field.getSelectionEnd();
                    field.setInputType(InputType.TYPE_CLASS_TEXT
                            | (password ? InputType.TYPE_TEXT_VARIATION_PASSWORD : 0));
                    // A password would show its hint in another type.
                    field.setTypeface(Typeface.DEFAULT);
                    field.setSelection(Math.max(start, 0), Math.max(end, 0));
                }
                String text = takes ? cut(node.texts[1]) : null;
                if (takes && !field.getText().toString().equals(text)) {
                    int after = field.length() - field.getSelectionEnd();
                    field.setText(text);
                    field.setSelection(Math.max(field.length() - after, 0));
                }
                break;
            }
            case Tree.WEB: {
                WebView web = (WebView) view;
                if (before == null
                        || before.has(Tree.SCRIPT) != node.has(Tree.SCRIPT)) {
                    script(web, shown, node.has(Tree.SCRIPT));
                }
                // Another key makes another view (see Tree.Node.follows); the same key
                // with another url loads it, and the same key and url never reload.
                if (renamed && !node.texts[1].isEmpty()) {
                    web.loadUrl(node.texts[1]);
                }
                break;
            }
            default:
                break;
        }
    }

    /** What a field takes of `text`: null for all, as a filter says it. */
    private static String plain(String text) {
        String plain = CONTROL.matcher(text).replaceAll(" ");
        return plain.equals(text) ? null : plain;
    }

    /** As the filters of a field leave it. */
    private static String cut(String text) {
        return cut(text, MAX_TYPED);
    }

    private static String cut(String text, int limit) {
        String plain = CONTROL.matcher(text).replaceAll(" ");
        if (plain.length() <= limit) {
            return plain;
        }
        boolean half = Character.isHighSurrogate(plain.charAt(limit - 1));
        return plain.substring(0, half ? limit - 1 : limit);
    }

    /**
     * A web page's settings and bridge. Off by default: JavaScript, DOM storage and {@code Agentica} are there
     * only while the tree asks for them in the node's flag. File and content access and mixed content stay off
     * either way.
     */
    private void script(WebView web, Shown shown, boolean on) {
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(on);
        // DOM storage is of no use to a page whose JavaScript does not run.
        settings.setDomStorageEnabled(on);
        settings.setAllowFileAccess(false);
        settings.setAllowFileAccessFromFileURLs(false);
        settings.setAllowUniversalAccessFromFileURLs(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        if (on) {
            web.addJavascriptInterface(shown.bridge, "Agentica");
        } else {
            web.removeJavascriptInterface("Agentica");
        }
    }

    /** A web page's news, as the codes above: loaded, the page itself failed, a posted message, the title. */
    private WebViewClient client(Shown shown) {
        return new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView web, WebResourceRequest request) {
                String scheme = request.getUrl() == null ? null : request.getUrl().getScheme();
                // A page navigating by itself (a tapped link, a script) may only load a web page: http, https,
                // data or about. Anything else (a number to dial, a file, another app) does not load. Urls the
                // program loads are not gated here.
                return !("http".equalsIgnoreCase(scheme)
                        || "https".equalsIgnoreCase(scheme)
                        || "data".equalsIgnoreCase(scheme)
                        || "about".equalsIgnoreCase(scheme));
            }

            @Override
            public void onPageFinished(WebView web, String url) {
                tellWeb(shown, WEB_LOADED, cut(url == null ? "" : url));
                // The title it had on loading: WebViewClient has no title callback of its own.
                String title = web.getTitle();
                if (title != null && !title.isEmpty()) {
                    tellWeb(shown, WEB_TITLE, cut(title));
                }
            }

            @Override
            public void onReceivedError(
                    WebView web, WebResourceRequest request, WebResourceError error) {
                // Only the page itself failing is news; a missing picture is not.
                if (request.isForMainFrame()) {
                    String url = request.getUrl() == null ? "" : request.getUrl().toString();
                    String failed =
                            error.getDescription() == null ? "" : error.getDescription().toString();
                    // Each half gets half the budget, so both survive the joining.
                    tellWeb(shown, WEB_FAILED, cut(url, HALF_TYPED) + "\n" + cut(failed, HALF_TYPED));
                }
            }

            @Override
            public boolean onRenderProcessGone(WebView web, RenderProcessGoneDetail detail) {
                // The renderer went away (crashed or killed for memory): say so once, drop the view, keep going.
                At at = shown.at;
                if (at != null && !shown.gone) {
                    tellWeb(at.tree, at.node.number, WEB_FAILED,
                            cut(at.node.texts[1], HALF_TYPED)
                                    + "\n"
                                    + cut("the web page's renderer went away", HALF_TYPED));
                }
                destroy(web);
                return true;
            }
        };
    }

    /** The page's one way to speak, there only while its JavaScript is on; it answers on this thread. */
    private final class Bridge {
        /** Posts waiting for the UI thread; past this, a post is dropped until the queue drains. */
        private static final int MAX_POSTS = 64;

        private final Shown shown;
        private final WebView web;
        private final AtomicInteger pending = new AtomicInteger();

        Bridge(Shown shown, WebView web) {
            this.shown = shown;
            this.web = web;
        }

        @JavascriptInterface
        public void postMessage(String text) {
            // The pair (tree, node) is taken as the page posts it: one read, on this thread.
            At at = shown.at;
            String message = cut(text == null ? "" : text);
            if (pending.incrementAndGet() > MAX_POSTS) {
                pending.decrementAndGet();
                return;
            }
            try {
                web.post(() -> {
                    try {
                        if (at != null && !shown.gone) {
                            tellWeb(at.tree, at.node.number, WEB_MESSAGE, message);
                        }
                    } finally {
                        pending.decrementAndGet();
                    }
                });
            } catch (RuntimeException e) {
                pending.decrementAndGet();
                throw e;
            }
        }
    }

    private void tellWeb(Shown shown, int code, String text) {
        At at = shown.at;
        if (at == null || shown.gone) {
            return;
        }
        tellWeb(at.tree, at.node.number, code, text);
    }

    /** Serial 0, as a press: the news is not a value the tree echoes, and none in a row is dropped for the last. */
    private void tellWeb(int tree, int number, int code, String text) {
        byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
        ByteBuffer buffer = ByteBuffer.allocateDirect(bytes.length);
        buffer.put(bytes);
        Native.widget(tree, number, 0, code, buffer, bytes.length);
    }

    /** Frees a web view that is leaving the screen, and the web views under it. A freed web view is not freed again. */
    private static void destroy(View view) {
        Object tag = view.getTag();
        boolean gone = tag instanceof Shown && ((Shown) tag).gone;
        if (tag instanceof Shown) {
            ((Shown) tag).gone = true;
        }
        if (view instanceof WebView) {
            if (!gone) {
                ((WebView) view).destroy();
            }
        } else if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < group.getChildCount(); i++) {
                destroy(group.getChildAt(i));
            }
        }
    }

    private static void look(TextView text, Tree.Node node) {
        // The number of the look: body, title, note.
        int size = node.value == 1 ? TITLE_SIZE : node.value == 2 ? NOTE_SIZE : BODY_SIZE;
        text.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
        text.setTextColor(node.value == 2 ? MUTED : WORDS);
        text.setGravity(node.has(Tree.MIDDLE)
                ? Gravity.CENTER_HORIZONTAL
                : node.has(Tree.END) ? Gravity.END : Gravity.START);
    }

    private void tellPresses(View view, Shown shown) {
        keepFinger(view, shown);
        view.setOnClickListener(v -> {
            shown.press.click(version, shown.node.number);
            Native.widget(shown.press.tree, shown.press.number, 0, 0, typed, 0);
        });
    }

    private void tellValue(Shown shown, int value) {
        if (!showing) {
            shown.press.click(version, shown.node.number);
            Native.widget(shown.press.tree, shown.press.number, shown.echo.send(), value, typed, 0);
        }
    }

    private void keepFinger(View view, Shown shown) {
        Press press = shown.press;
        float slop = ViewConfiguration.get(getContext()).getScaledTouchSlop();
        view.setOnTouchListener((v, event) -> {
            float x = event.getX();
            float y = event.getY();
            int action = event.getActionMasked();
            shown.touched = action != MotionEvent.ACTION_UP && action != MotionEvent.ACTION_CANCEL;
            if (action == MotionEvent.ACTION_DOWN) {
                press.down(version, shown.node.number);
            } else if (action == MotionEvent.ACTION_CANCEL
                    || x < -slop
                    || y < -slop
                    || x >= v.getWidth() + slop
                    || y >= v.getHeight() + slop) {
                press.cancel();
            }
            return false;
        });
    }

    private View checked(CompoundButton button, Shown shown) {
        button.setMinimumHeight(dp(TOUCH));
        button.setTextSize(TypedValue.COMPLEX_UNIT_SP, BODY_SIZE);
        keepFinger(button, shown);
        button.setOnCheckedChangeListener((b, on) -> tellValue(shown, on ? 1 : 0));
        return oneLine(button);
    }

    /** A drag is for the slider that the finger came down on, however many trees come meanwhile. */
    private SeekBar.OnSeekBarChangeListener slides(Shown shown) {
        return new SeekBar.OnSeekBarChangeListener() {
            private int tree;
            private int number;

            @Override
            public void onStartTrackingTouch(SeekBar bar) {
                shown.press.click(version, shown.node.number);
                tree = shown.press.tree;
                number = shown.press.number;
                shown.echo.held = true;
            }

            @Override
            public void onProgressChanged(SeekBar bar, int value, boolean user) {
                if (!user) {
                    return;
                }
                if (shown.touched && !shown.echo.held) {
                    // It was disabled under the finger, and enabled again.
                    onStartTrackingTouch(bar);
                }
                if (shown.echo.held) {
                    Native.widget(tree, number, shown.echo.send(), value, typed, 0);
                } else {
                    // A key.
                    tellValue(shown, value);
                }
            }

            @Override
            public void onStopTrackingTouch(SeekBar bar) {
                if (!shown.echo.held) {
                    tellValue(shown, bar.getProgress());
                    return;
                }
                shown.echo.held = false;
                // Its answer puts the thumb where the program has it.
                Native.widget(tree, number, shown.echo.send(), bar.getProgress(), typed, 0);
            }
        };
    }

    private TextWatcher types(Shown shown) {
        return new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence text, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence text, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable text) {
                if (showing) {
                    return;
                }
                byte[] bytes = text.toString().getBytes(StandardCharsets.UTF_8);
                typed.clear();
                typed.put(bytes);
                Native.widget(
                        version, shown.node.number, shown.echo.send(), 0, typed, bytes.length);
            }
        };
    }

    /** A few side by side, and more as a list of radio buttons. The number of each is its place. */
    private void options(RadioGroup group, String[] texts, Shown shown) {
        boolean list = texts.length > SIDE_BY_SIDE;
        group.clearCheck();
        group.removeAllViews();
        group.setOrientation(list ? LinearLayout.VERTICAL : LinearLayout.HORIZONTAL);
        group.setBackground(list ? null : shape(DISABLED));
        for (int i = 0; i < texts.length; i++) {
            RadioButton option = new RadioButton(getContext());
            option.setId(i);
            option.setText(texts[i]);
            option.setTextSize(TypedValue.COMPLEX_UNIT_SP, BODY_SIZE);
            oneLine(option);
            keepFinger(option, shown);
            if (!list) {
                option.setButtonDrawable(new ColorDrawable(0));
                option.setGravity(Gravity.CENTER);
                option.setPadding(dp(GAP) / 2, 0, dp(GAP) / 2, 0);
                option.setBackground(segment());
                option.setTextColor(new ColorStateList(
                        new int[][] {
                            {-android.R.attr.state_enabled}, {android.R.attr.state_checked}, {}
                        },
                        new int[] {MUTED, ON_ACCENT, WORDS}));
            }
            group.addView(
                    option,
                    new RadioGroup.LayoutParams(list ? MATCH : 0, dp(TOUCH), list ? 0 : 1));
        }
    }

    private Drawable segment() {
        StateListDrawable states = new StateListDrawable();
        states.setEnterFadeDuration(FADE_MS);
        states.setExitFadeDuration(FADE_MS);
        states.addState(
                new int[] {android.R.attr.state_checked, -android.R.attr.state_enabled},
                shape(QUIET));
        states.addState(new int[] {android.R.attr.state_checked}, shape(ACCENT));
        states.addState(new int[] {}, shape(0));
        return new RippleDrawable(ColorStateList.valueOf(RIPPLE), states, shape(ACCENT));
    }

    private static TextView oneLine(TextView text) {
        text.setSingleLine();
        text.setEllipsize(TextUtils.TruncateAt.END);
        return text;
    }

    private GradientDrawable shape(int color) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(RADIUS));
        return shape;
    }
}
