package com.agenticalang.micro;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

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

    private static final int MATCH = LayoutParams.MATCH_PARENT;
    private static final int WRAP = LayoutParams.WRAP_CONTENT;

    private final float density = getResources().getDisplayMetrics().density;
    private int version;

    Widgets(Context context) {
        super(context);
        setBackgroundColor(BACKGROUND);
        setVisibility(INVISIBLE);
        // A touch beside the widgets is not for the screen under them.
        setClickable(true);
    }

    void show(Tree tree) {
        version = tree.version;
        put(this, 0, tree.root);
        setVisibility(VISIBLE);
    }

    /** Shapes take their place. */
    void clear() {
        if (getVisibility() == INVISIBLE) {
            return;
        }
        removeAllViews();
        setVisibility(INVISIBLE);
    }

    private int dp(float size) {
        return Math.round(size * density);
    }

    /** The tag of a view. */
    private static final class Shown {
        Tree.Node node;
        final Press press = new Press();
    }

    /** Makes the child of `parent` at `index` show `node`. */
    private void put(ViewGroup parent, int index, Tree.Node node) {
        View view = parent.getChildAt(index);
        Shown shown = view == null ? null : (Shown) view.getTag();
        Tree.Node before = shown == null ? null : shown.node;
        if (before == null || !node.follows(before)) {
            if (view != null) {
                parent.removeViewAt(index);
            }
            before = null;
            shown = new Shown();
            view = make(node, shown);
            view.setTag(shown);
            parent.addView(view, index, place(parent, index, node));
        }
        shown.node = node;
        update(view, before, shown);
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < node.children.length; i++) {
                put(group, i, node.children[i]);
            }
            int extra = group.getChildCount() - node.children.length;
            // It asks for a layout, also when it has nothing to remove.
            if (extra > 0) {
                group.removeViews(node.children.length, extra);
            }
        }
    }

    private ViewGroup.LayoutParams place(ViewGroup parent, int index, Tree.Node node) {
        if (!(parent instanceof LinearLayout)) {
            return new LayoutParams(MATCH, parent == this ? MATCH : WRAP);
        }
        boolean row = ((LinearLayout) parent).getOrientation() == LinearLayout.HORIZONTAL;
        boolean fills = node.has(Tree.FILL);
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
            default:
                throw new IllegalStateException("unknown widget " + node.kind);
        }
    }

    /** Sets what changed; `before` is null for a new view. */
    private void update(View view, Tree.Node before, Shown shown) {
        Tree.Node node = shown.node;
        if (!(view instanceof TextView)) {
            return;
        }
        TextView text = (TextView) view;
        if (before == null || !before.text.equals(node.text)) {
            text.setText(node.text);
        }
        if (before != null && before.flags == node.flags && before.value == node.value) {
            return;
        }
        if (node.kind == Tree.BUTTON) {
            boolean enabled = node.has(Tree.ENABLED);
            boolean strong = node.has(Tree.STRONG);
            text.setEnabled(enabled);
            if (!enabled) {
                // A finger on it makes no click, and the view does not hear it lift.
                text.setPressed(false);
                shown.press.cancel();
            }
            text.setTextColor(!enabled ? MUTED : strong ? ON_ACCENT : WORDS);
            text.setBackground(new RippleDrawable(
                    ColorStateList.valueOf(RIPPLE),
                    shape(!enabled ? DISABLED : strong ? ACCENT : QUIET),
                    null));
            return;
        }
        // The number of the look: body, title, note.
        int size = node.value == 1 ? TITLE_SIZE : node.value == 2 ? NOTE_SIZE : BODY_SIZE;
        text.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
        text.setTextColor(node.value == 2 ? MUTED : WORDS);
        text.setGravity(node.has(Tree.MIDDLE)
                ? Gravity.CENTER_HORIZONTAL
                : node.has(Tree.END) ? Gravity.END : Gravity.START);
    }

    private void tellPresses(View view, Shown shown) {
        Press press = shown.press;
        float slop = ViewConfiguration.get(getContext()).getScaledTouchSlop();
        view.setOnTouchListener((v, event) -> {
            float x = event.getX();
            float y = event.getY();
            int action = event.getActionMasked();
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
        view.setOnClickListener(v -> {
            press.click(version, shown.node.number);
            Native.press(press.tree, press.number);
        });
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
