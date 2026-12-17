//! The GIFs the firmware embeds: each `NAME.gif` of
//! `fixtures/esp32s3/gifs/` at build time, under its file stem.

include!(concat!(env!("OUT_DIR"), "/gifs.rs"));

/// The bytes of the GIF named `name`, if the firmware has one.
pub fn find(name: &str) -> Option<&'static [u8]> {
    TABLE
        .iter()
        .find(|(stem, _)| *stem == name)
        .map(|(_, bytes)| *bytes)
}

#[cfg(test)]
mod tests {
    use super::{TABLE, find};
    use crate::gif::Gif;

    #[test]
    fn names_are_file_stems_sorted_once() {
        let names: alloc::vec::Vec<&str> = TABLE.iter().map(|(name, _)| *name).collect();
        assert!(
            names.contains(&"demo") && names.contains(&"dot"),
            "{names:?}"
        );
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
    }

    #[test]
    fn a_name_finds_its_gif_and_nothing_else() {
        for (name, size) in [("demo", (160, 190)), ("dot", (1, 1))] {
            let gif = find(name).and_then(Gif::new).expect(name);
            assert_eq!(gif.size(), size, "{name}");
        }
        for name in ["", "nope", "Demo", "demo.gif", "demo-160x190"] {
            assert!(find(name).is_none(), "{name}");
        }
    }
}
