use core::fmt::{self, Write};

/// A stack buffer for the digits of one Float: `{:e}` of a finite `f64` is at
/// most 24 bytes.
struct Buf {
    bytes: [u8; 32],
    len: usize,
}

impl Write for Buf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len.saturating_add(s.len());
        let room = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The text of a Float (`docs/vm/02-reference-behavior.md` 2.2): the shortest
/// digits that read back, in positional form, or in exponent form when that is
/// shorter and the positional text is past 16 characters, or the value is
/// below 1e-4.
pub(crate) fn write_float(out: &mut impl Write, x: f64) -> fmt::Result {
    if x.is_nan() {
        return out.write_str("+nan.0");
    }
    if x.is_infinite() {
        return out.write_str(if x > 0.0 { "+inf.0" } else { "-inf.0" });
    }
    if x.is_sign_negative() {
        out.write_char('-')?;
    }
    let x = x.abs();
    if x == 0.0 {
        return out.write_str("0.0");
    }
    let mut buf = Buf {
        bytes: [0; 32],
        len: 0,
    };
    write!(buf, "{x:e}")?;
    let text = buf.bytes.get(..buf.len).ok_or(fmt::Error)?;
    let (mantissa, exponent) = split(text)?;
    let mut digits = [0u8; 24];
    let mut n = 0;
    for &b in mantissa.iter().filter(|b| b.is_ascii_digit()) {
        *digits.get_mut(n).ok_or(fmt::Error)? = b;
        n = n.saturating_add(1);
    }
    layout(out, digits.get(..n).ok_or(fmt::Error)?, exponent)
}

/// `d.ddde-5` into its digits and its exponent.
fn split(text: &[u8]) -> Result<(&[u8], i32), fmt::Error> {
    let at = text.iter().position(|b| *b == b'e').ok_or(fmt::Error)?;
    let (mantissa, tail) = text.split_at(at);
    let tail = tail.get(1..).ok_or(fmt::Error)?;
    let (negative, digits) = match tail.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, tail),
    };
    let mut value: i32 = 0;
    for b in digits {
        value = value
            .saturating_mul(10)
            .saturating_add(i32::from(b.saturating_sub(b'0')));
    }
    Ok((
        mantissa,
        if negative {
            value.saturating_neg()
        } else {
            value
        },
    ))
}

fn write_digits(out: &mut impl Write, digits: &[u8]) -> fmt::Result {
    digits
        .iter()
        .try_for_each(|b| out.write_char(char::from(*b)))
}

fn write_zeros(out: &mut impl Write, count: usize) -> fmt::Result {
    (0..count).try_for_each(|_| out.write_char('0'))
}

/// `digits` (no trailing zero) times 10^(e - n + 1).
fn layout(out: &mut impl Write, digits: &[u8], e: i32) -> fmt::Result {
    let n = digits.len();
    let n_i = i32::try_from(n).map_err(|_| fmt::Error)?;
    let magnitude = e.unsigned_abs();
    let exponent_digits = match magnitude {
        100.. => 3,
        10.. => 2,
        _ => 1,
    };
    let positional = if n_i > e.saturating_add(1) {
        n_i.saturating_add(1)
    } else {
        e.saturating_add(3)
    };
    let scientific = n_i
        .saturating_add(i32::from(n > 1))
        .saturating_add(2)
        .saturating_add(exponent_digits);
    if e < -4 || (e >= 0 && positional > 16 && positional > scientific) {
        let (first, rest) = digits.split_first().ok_or(fmt::Error)?;
        out.write_char(char::from(*first))?;
        if !rest.is_empty() {
            out.write_char('.')?;
            write_digits(out, rest)?;
        }
        out.write_char('e')?;
        out.write_char(if e < 0 { '-' } else { '+' })?;
        return write!(out, "{magnitude}");
    }
    if e < 0 {
        out.write_str("0.")?;
        write_zeros(
            out,
            usize::try_from(e.saturating_neg().saturating_sub(1)).map_err(|_| fmt::Error)?,
        )?;
        return write_digits(out, digits);
    }
    let whole = usize::try_from(e)
        .map_err(|_| fmt::Error)?
        .saturating_add(1);
    if n > whole {
        let (int, frac) = digits.split_at(whole);
        write_digits(out, int)?;
        out.write_char('.')?;
        return write_digits(out, frac);
    }
    write_digits(out, digits)?;
    write_zeros(out, whole.saturating_sub(n))?;
    out.write_str(".0")
}
