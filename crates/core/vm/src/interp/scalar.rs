//! What the scalar opcodes read and compute; the loop of `local` stores it.
//! `*_U` run here. An operand of the wrong kind is `WRONG_TAG`, as in the C
//! VM; an overflow or a zero divisor is reported at the instruction's span.

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::Value;

use super::local::get;
use super::{Fault, INTERNAL, Vm, WRONG_TAG};

#[inline(always)]
pub(super) fn overflow<T>(n: Option<T>) -> Result<T, Code> {
    n.ok_or(Code::RuntimeIntegerOverflow)
}

pub(super) fn divide(x: i64, y: i64) -> Result<i64, Code> {
    if y == 0 {
        return Err(Code::RuntimeDivisionByZero);
    }
    overflow(x.checked_div(y))
}

/// The remainder has the sign of the dividend; a divisor of -1 gives 0.
pub(super) fn remainder(x: i64, y: i64) -> Result<i64, Code> {
    match y {
        0 => Err(Code::RuntimeDivisionByZero),
        -1 => Ok(0),
        _ => overflow(x.checked_rem(y)),
    }
}

#[inline(always)]
pub(super) fn int(registers: &[Value], r: u16) -> Result<i64, Fault> {
    get(registers, r)?.as_int().ok_or(WRONG_TAG)
}

#[inline(always)]
pub(super) fn ints(registers: &[Value], i: Instr) -> Result<(i64, i64), Fault> {
    Ok((int(registers, i.b)?, int(registers, i.c)?))
}

#[inline(always)]
pub(super) fn float(registers: &[Value], r: u16) -> Result<f64, Fault> {
    get(registers, r)?.as_float().ok_or(WRONG_TAG)
}

#[inline(always)]
pub(super) fn floats(registers: &[Value], i: Instr) -> Result<(f64, f64), Fault> {
    Ok((float(registers, i.b)?, float(registers, i.c)?))
}

/// The divisor is checked first: a zero (either sign) fails whatever the left
/// operand is. A NaN divisor does not fail.
#[inline(always)]
pub(super) fn quotient(registers: &[Value], i: Instr) -> Result<f64, Fault> {
    let y = float(registers, i.c)?;
    if y == 0.0 {
        return Err(Code::RuntimeDivisionByZero.into());
    }
    Ok(float(registers, i.b)? / y)
}

/// `EQ`, `NE` and `SAME` of any two values: the answer and its turn units.
#[inline(never)]
pub(super) fn compare(registers: &[Value], i: Instr) -> Result<(bool, usize), Fault> {
    let (x, y) = (get(registers, i.b)?, get(registers, i.c)?);
    let answer = if i.op == Op::Same {
        x.same(y)
    } else {
        x.equal(y)
    };
    let same = answer.ok_or(WRONG_TAG)?;
    Ok((same != (i.op == Op::Ne), x.equality_units(y)))
}

impl Vm<'_> {
    fn uint64(&self, base: usize, r: u16) -> Result<u64, Fault> {
        self.register(base, usize::from(r))?
            .as_uint64()
            .ok_or(WRONG_TAG)
    }

    fn uint64_overflow(&mut self) -> Fault {
        self.note = Some("UInt64 result is outside 0 to 18446744073709551615".into());
        Code::RuntimeIntegerOverflow.into()
    }

    #[inline(never)]
    pub(super) fn unsigned_op(&mut self, base: usize, i: Instr) -> Result<(), Fault> {
        let (x, y) = (self.uint64(base, i.b)?, self.uint64(base, i.c)?);
        let value = match i.op {
            Op::AddU => Value::uint64(x.checked_add(y).ok_or_else(|| self.uint64_overflow())?),
            Op::SubU => Value::uint64(x.checked_sub(y).ok_or_else(|| self.uint64_overflow())?),
            Op::MulU => Value::uint64(x.checked_mul(y).ok_or_else(|| self.uint64_overflow())?),
            Op::DivU => Value::uint64(x.checked_div(y).ok_or(Code::RuntimeDivisionByZero)?),
            Op::ModU => Value::uint64(x.checked_rem(y).ok_or(Code::RuntimeDivisionByZero)?),
            Op::LtU => Value::bool(x < y),
            Op::LeU => Value::bool(x <= y),
            _ => return Err(INTERNAL.into()),
        };
        *self.register_mut(base, usize::from(i.a))? = value;
        Ok(())
    }
}
