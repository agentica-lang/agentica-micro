//! Checks a tree of widgets while it is written, so `Tree.java` reads only
//! whole ones that Android can show.

const MAX_WIDGETS: usize = 2000;
const MAX_TEXT: usize = 256 * 1024;

/// Android measures some children twice, so each level may double the time of a
/// layout: rows and columns in turn took 53 ms at 14 levels on a phone of 2018,
/// and 361 ms at 18. It does not bound a tree that is deep and wide at once.
const MAX_LEVELS: usize = 14;

/// How many children and texts a widget has, by its kind: the numbers of
/// `pkg/ui/wire` (the package `ui`) and `Tree.java`. An option is a view too.
const KINDS: [(Children, usize); 14] = [
    (Children::Any, 0),        // row
    (Children::Any, 0),        // column
    (Children::One, 0),        // box
    (Children::None, 0),       // spacer
    (Children::One, 1),        // scroll
    (Children::None, 1),       // text
    (Children::None, 1),       // button
    (Children::None, 1),       // toggle
    (Children::None, 1),       // checkbox
    (Children::None, OPTIONS), // choice
    (Children::None, 0),       // slider
    (Children::None, 0),       // progress
    (Children::None, 3),       // field
    (Children::None, 2),       // web: key, url
];

/// Any number of texts.
const OPTIONS: usize = usize::MAX;

#[derive(Clone, Copy)]
enum Children {
    None,
    One,
    Any,
}

#[derive(Default)]
pub struct Tree {
    /// The children still to come of each widget that is open.
    open: Vec<usize>,
    widgets: usize,
    text: usize,
}

impl Tree {
    /// One that was checked before, and takes no more widgets.
    pub fn whole() -> Self {
        Self {
            widgets: 1,
            ..Self::default()
        }
    }

    pub fn is_whole(&self) -> bool {
        self.widgets > 0 && self.open.is_empty()
    }

    pub fn add<'a>(
        &mut self,
        kind: i64,
        children: i64,
        texts: impl Iterator<Item = &'a str>,
    ) -> Result<(), &'static str> {
        let shape = usize::try_from(kind).ok().and_then(|kind| KINDS.get(kind));
        let (Some((takes, words)), Ok(children)) = (shape, usize::try_from(children)) else {
            return Err("there is no such widget");
        };
        let (count, bytes) = texts.fold((0, 0), |(count, bytes), text| {
            (count + 1, bytes + text.len())
        });
        let fits = match takes {
            Children::None => children == 0,
            Children::One => children == 1,
            Children::Any => true,
        };
        let views = if *words == OPTIONS { 1 + count } else { 1 };
        if !fits || *words != OPTIONS && count != *words {
            return Err("there is no such widget");
        }
        if self.is_whole() {
            return Err("the tree has all its widgets");
        }
        if views > MAX_WIDGETS - self.widgets {
            return Err("the tree has more than 2000 widgets");
        }
        if bytes > MAX_TEXT - self.text {
            return Err("the tree has more than 256 KiB of text");
        }
        if self.open.len() == MAX_LEVELS {
            return Err("the tree has more than 14 levels");
        }
        self.widgets += views;
        self.text += bytes;
        if let Some(left) = self.open.last_mut() {
            *left -= 1;
        }
        self.open.push(children);
        while self.open.last() == Some(&0) {
            self.open.pop();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COL: i64 = 1;
    const BOX: i64 = 2;
    const TEXT: i64 = 5;
    const CHOICE: i64 = 9;
    const WEB: i64 = 13;

    fn add(tree: &mut Tree, kind: i64, children: i64, texts: &[&str]) -> bool {
        tree.add(kind, children, texts.iter().copied()).is_ok()
    }

    #[test]
    fn a_tree_takes_only_what_java_can_show() {
        let mut tree = Tree::default();
        for (kind, children, texts) in [
            (-1, 0, &[][..]),
            (KINDS.len() as i64, 0, &[]),
            (COL, -1, &[]),
            (BOX, 0, &[]),
            (BOX, 2, &[]),
            (TEXT, 1, &["a"]),
            (TEXT, 0, &[]),
            (TEXT, 0, &["a", "b"]),
            (WEB, 1, &["key", "https://example.com/"]),
            (WEB, 0, &["key"]),
            (WEB, 0, &["key", "https://example.com/", "one too many"]),
        ] {
            assert!(!add(&mut tree, kind, children, texts), "{kind} {children}");
        }
        assert!(!tree.is_whole());
        assert!(add(&mut tree, COL, 2, &[]));
        assert!(add(&mut tree, BOX, 1, &[]));
        assert!(add(&mut tree, COL, 0, &[]));
        assert!(!tree.is_whole());
        assert!(add(&mut tree, TEXT, 0, &["a"]));
        assert!(tree.is_whole());
        assert!(!add(&mut tree, TEXT, 0, &["one too many"]));
    }

    #[test]
    fn a_web_takes_a_key_and_a_url() {
        let mut tree = Tree::default();
        assert!(add(&mut tree, COL, 1, &[]));
        assert!(add(&mut tree, WEB, 0, &["key", "https://example.com/"]));
        assert!(tree.is_whole());
    }

    #[test]
    fn a_tree_has_limits() {
        let count = |kind, children, text: &str| {
            let mut tree = Tree::default();
            assert!(add(&mut tree, COL, i64::MAX, &[]));
            let texts = [text];
            let texts = if kind == TEXT { &texts[..] } else { &[] };
            (0..)
                .take_while(|_| add(&mut tree, kind, children, texts))
                .count()
        };
        assert_eq!(count(TEXT, 0, ""), MAX_WIDGETS - 1);
        assert_eq!(count(TEXT, 0, &"x".repeat(MAX_TEXT / 2)), 2);
        assert_eq!(count(BOX, 1, ""), MAX_LEVELS - 1);
        let options = [""; MAX_WIDGETS];
        let choice = |options| add(&mut Tree::default(), CHOICE, 0, options);
        assert!(choice(&[]) && choice(&options[1..]) && !choice(&options));
    }
}
