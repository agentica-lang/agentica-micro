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
/// numbers, also a `%` with no number after it and a second `#`: iOS 15 and 16
/// take no such link, and later ones write each `%` of it again.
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
    let mut fragment = false;
    for (at, byte) in path.bytes().enumerate() {
        let valid = match byte {
            b'%' => path
                .as_bytes()
                .get(at + 1..at + 3)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit)),
            b'#' => !std::mem::replace(&mut fragment, true),
            _ => byte.is_ascii_graphic() && !b"\"<>[\\]^`{|}".contains(&byte),
        };
        if valid {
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
            (
                "https://example.com/?q=50% off",
                "https://example.com/?q=50%25%20off",
            ),
            (
                "https://example.com/#a b#c",
                "https://example.com/#a%20b%23c",
            ),
            ("tel:1%2", "tel:1%252"),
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
