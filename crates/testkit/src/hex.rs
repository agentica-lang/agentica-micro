/// Bytes from hex text. `#` starts a comment; spaces and line breaks are free.
/// A token `@name` expands to the bytes of that macro.
pub fn parse(text: &str, macros: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for token in text
        .lines()
        .flat_map(|line| line.split('#').next().unwrap_or("").split_whitespace())
    {
        if let Some(name) = token.strip_prefix('@') {
            let (_, bytes) = macros
                .iter()
                .find(|(n, _)| *n == name)
                .ok_or_else(|| format!("unknown macro @{name}"))?;
            out.extend_from_slice(bytes);
        } else if token.len() % 2 == 0 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            for pair in token.as_bytes().chunks(2) {
                let digits = std::str::from_utf8(pair).map_err(|e| e.to_string())?;
                out.push(u8::from_str_radix(digits, 16).map_err(|e| e.to_string())?);
            }
        } else {
            return Err(format!("bad hex token {token:?}"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn comments_spaces_and_macros() {
        let macros = [("m", b"AG".to_vec())];
        assert_eq!(parse("@m 43 # C\n42", &macros).unwrap(), b"AGCB");
        assert!(parse("4", &[]).is_err() && parse("@nope", &[]).is_err());
    }
}
