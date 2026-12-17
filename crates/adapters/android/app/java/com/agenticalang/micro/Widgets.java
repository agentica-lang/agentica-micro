package com.agenticalang.micro;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.Arrays;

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
    }

    void show(Tree tree) {
        version = tree.version;
        put(this, 0, tree.root);
        setVisibility(VISIBLE);
    }

    /** Shapes take their place. */
    void clear() {
        removeAllViews();
        setVisibility(INVISIBLE);
    }

    private int dp(float size) {
        return Math.round(size * density);
    }

    /** Makes the child of `parent` at `index` show `node`; the tag of a view is the node it shows. */
    private void put(ViewGroup parent, int index, Tree.Node node) {
        View view = parent.getChildAt(index);
        Tree.Node before = view == null ? null : (Tree.Node) view.getTag();
        if (before == null || !node.follows(before)) {
            if (view != null) {
                parent.removeViewAt(index);
            }
            before = null;
            view = make(node);
            parent.addView(view, index, place(parent, index, node));
        }
        view.setTag(node);
        update(view, before, node);
        if (view instanceof ViewGroup) {
            ViewGroup group = (ViewGroup) view;
            for (int i = 0; i < node.children.length; i++) {
                put(group, i, node.children[i]);
            }
            int extra = group.getChildCount() - node.children.length;
            group.removeViews(node.children.length, extra);
        }
    }

    private ViewGroup.LayoutParams place(ViewGroup parent, int index, Tree.Node node) {
        if (!(parent instanceof LinearLayout)) {
            return new LayoutParams(MATCH, parent == this ? MATCH : WRAP);
        }
        boolean row = parent instanceof Row;
        boolean spacer = node.kind == Tree.SPACER;
        boolean fills = spacer || !row && node.kind == Tree.SCROLL;
        LinearLayout.LayoutParams at = new LinearLayout.LayoutParams(
                spacer ? 0 : row ? WRAP : MATCH, fills ? 0 : WRAP, fills ? 1 : 0);
        int gap = index == 0 ? 0 : dp(GAP);
        at.setMargins(row ? gap : 0, row ? 0 : gap, 0, 0);
        return at;
    }

    private View make(Tree.Node node) {
        Context context = getContext();
        switch (node.kind) {
            case Tree.ROW:
                return new Row(context);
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
                button.setOnClickListener(
                        v -> Native.press(version, ((Tree.Node) v.getTag()).number));
                return oneLine(button);
            }
            default:
                throw new IllegalStateException("unknown widget " + node.kind);
        }
    }

    /** Sets what changed; `before` is null for a new view. */
    private void update(View view, Tree.Node before, Tree.Node node) {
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

    /** Where the children do not fit, the widest give way first, down to one width for all. */
    private static final class Row extends LinearLayout {
        Row(Context context) {
            super(context);
            setGravity(Gravity.CENTER_VERTICAL);
            setBaselineAligned(false);
        }

        @Override
        protected void onMeasure(int width, int height) {
            if (MeasureSpec.getMode(width) != MeasureSpec.UNSPECIFIED) {
                share(MeasureSpec.getSize(width));
            }
            super.onMeasure(width, height);
        }

        private void share(int room) {
            int[] widths = new int[getChildCount()];
            for (int i = 0; i < widths.length; i++) {
                View child = getChildAt(i);
                child.measure(MeasureSpec.UNSPECIFIED, MeasureSpec.UNSPECIFIED);
                widths[i] = child.getMeasuredWidth();
                room -= ((LayoutParams) child.getLayoutParams()).leftMargin;
            }
            int[] sorted = widths.clone();
            Arrays.sort(sorted);
            int most = Integer.MAX_VALUE;
            for (int i = 0; i < sorted.length; i++) {
                int fair = Math.max(room, 0) / (sorted.length - i);
                if (sorted[i] > fair) {
                    most = fair;
                    break;
                }
                room -= sorted[i];
            }
            for (int i = 0; i < widths.length; i++) {
                LayoutParams at = (LayoutParams) getChildAt(i).getLayoutParams();
                if (at.weight == 0) {
                    at.width = widths[i] > most ? most : WRAP;
                }
            }
        }
    }
}
