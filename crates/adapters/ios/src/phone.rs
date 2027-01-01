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

/// The link for iOS, when it starts with a scheme that an app may take, in small
/// letters as Android asks. After the host, what a URL cannot have is in
/// numbers: iOS 15 and 16 take no such link, and later ones may write the `%` of
/// the others again.
pub fn link(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once(':')?;
    let letter = |byte: &u8| byte.is_ascii_lowercase();
    let other = |byte: &u8| letter(byte) || byte.is_ascii_digit() || b"+.-".contains(byte);
    let links = scheme.as_bytes().first().is_some_and(letter)
        && scheme.as_bytes().iter().all(other)
        && !NOT_LINKS.contains(&scheme);
    let host = rest.strip_prefix("//").map_or(0, |rest| {
        2 + rest.find(['/', '?', '#']).unwrap_or(rest.len())
    });
    let (host, path) = rest.split_at(host);
    let mut link = format!("{scheme}:{host}");
    for byte in path.bytes() {
        if byte.is_ascii_graphic() && !b"\"<>[\\]^`{|}".contains(&byte) {
            link.push(char::from(byte));
        } else {
            link += &format!("%{byte:02X}");
        }
    }
    links.then_some(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_has_a_scheme_for_another_app() {
        for (url, to) in [
            (
                "https://example.com/a b?a=1%20b&q=ñ#[",
                "https://example.com/a%20b?a=1%20b&q=%C3%B1#%5B",
            ),
            ("https://ñ.example?ñ", "https://ñ.example?%C3%B1"),
            ("https://ñ.example", "https://ñ.example"),
            (
                "mailto:a@example.com?body=a b",
                "mailto:a@example.com?body=a%20b",
            ),
            ("https://", "https://"),
            ("tel:1", "tel:1"),
            ("a+b.c-1:x", "a+b.c-1:x"),
        ] {
            assert_eq!(link(url).as_deref(), Some(to));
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
            assert_eq!(link(url), None, "{url:?}");
        }
    }
}
