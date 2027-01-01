//! What `Phone.open_url` may open.

/// Android has no app for these. The last one is the settings of this app.
const NOT_LINKS: [&str; 7] = [
    "about",
    "blob",
    "data",
    "file",
    "filesystem",
    "javascript",
    "app-settings",
];

/// Whether it starts with a scheme that an app may take, in small letters as
/// Android asks.
pub fn is_link(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    let letter = |byte: &u8| byte.is_ascii_lowercase();
    let other = |byte: &u8| letter(byte) || byte.is_ascii_digit() || b"+.-".contains(byte);
    scheme.as_bytes().first().is_some_and(letter)
        && scheme.as_bytes().iter().all(other)
        && !NOT_LINKS.contains(&scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_has_a_scheme_for_another_app() {
        for url in [
            "https://example.com/?q=ñ",
            "mailto:a@example.com",
            "tel:1",
            "a+b.c-1:x",
        ] {
            assert!(is_link(url), "{url}");
        }
        for url in [
            "javascript:a",
            "JavaScript:a",
            "HTTPS://example.com",
            " https://example.com",
            "java\tscript:a",
            "data:text/html,a",
            "file:///a",
            "about:blank",
            "app-settings:",
            "page.html",
            "//example.com",
            "1a:b",
            ":",
        ] {
            assert!(!is_link(url), "{url:?}");
        }
    }
}
