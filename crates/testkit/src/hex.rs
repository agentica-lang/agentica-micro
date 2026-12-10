/// Bytes from hex text. `#` starts a comment and spaces and line breaks are
/// free. A token `@name` is replaced by the bytes of that macro, so a fixture
/// can say `@header` and not repeat the pinned versions.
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
    fn skips_comments_and_spaces() {
        assert_eq!(parse("41 47 # AG\n4342\n", &[]).unwrap(), b"AGCB");
    }

    #[test]
    fn expands_macros() {
        let macros = [("magic", b"AGCB".to_vec())];
        assert_eq!(parse("@magic 01 # x", &macros).unwrap(), b"AGCB\x01");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("4", &[]).is_err());
        assert!(parse("zz", &[]).is_err());
        assert!(parse("@nope", &[]).is_err());
    }
}
