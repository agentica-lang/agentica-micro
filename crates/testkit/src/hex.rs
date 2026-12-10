/// Bytes from hex text. `#` starts a comment; spaces and newlines are ignored.
pub fn parse(text: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<char> = text
        .lines()
        .flat_map(|line| line.split('#').next().unwrap_or("").chars())
        .filter(|c| !c.is_whitespace())
        .collect();
    if !digits.len().is_multiple_of(2) {
        return Err("odd number of hex digits".to_string());
    }
    digits
        .chunks(2)
        .map(|pair| {
            let s: String = pair.iter().collect();
            u8::from_str_radix(&s, 16).map_err(|_| format!("bad hex byte {s:?}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn skips_comments_and_spaces() {
        assert_eq!(parse("41 47 # AG\n4342\n").unwrap(), b"AGCB");
    }

    #[test]
    fn rejects_bad_input() {
        assert!(parse("4").is_err());
        assert!(parse("zz").is_err());
    }
}
