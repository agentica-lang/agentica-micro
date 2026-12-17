//! The scalar opcodes: Int and Float arithmetic and comparisons, `NOT`, `EQ`,
//! `NE` and `SAME`. An operand of the wrong kind is `WRONG_TAG`, as in the C
//! VM; an overflow or a zero divisor is reported at the instruction's span.

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_value::Value;

use super::{Fault, Flow, INTERNAL, Vm, WRONG_TAG};

type IntOp = fn(i64, i64) -> Result<i64, Code>;

fn overflow<T>(n: Option<T>) -> Result<T, Code> {
    n.ok_or(Code::RuntimeIntegerOverflow)
}

fn divide(x: i64, y: i64) -> Result<i64, Code> {
    if y == 0 {
        return Err(Code::RuntimeDivisionByZero);
    }
    overflow(x.checked_div(y))
}

/// The remainder has the sign of the dividend; a divisor of -1 gives 0.
fn remainder(x: i64, y: i64) -> Result<i64, Code> {
    match y {
        0 => Err(Code::RuntimeDivisionByZero),
        -1 => Ok(0),
        _ => overflow(x.checked_rem(y)),
    }
}

impl Vm<'_> {
    fn int(&self, base: usize, r: u16) -> Result<i64, Fault> {
        self.register(base, usize::from(r))?
            .as_int()
            .ok_or(WRONG_TAG)
    }

    fn float(&self, base: usize, r: u16) -> Result<f64, Fault> {
        self.register(base, usize::from(r))?
            .as_float()
            .ok_or(WRONG_TAG)
    }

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
    fn unsigned_op(&mut self, base: usize, i: Instr) -> Result<(), Fault> {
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
        self.put(base, i.a, value)
    }

    fn put(&mut self, base: usize, r: u16, value: Value) -> Result<(), Fault> {
        *self.register_mut(base, usize::from(r))? = value;
        Ok(())
    }

    fn int_op(&mut self, base: usize, i: Instr, f: IntOp) -> Result<(), Fault> {
        let (x, y) = (self.int(base, i.b)?, self.int(base, i.c)?);
        self.put(base, i.a, Value::int(f(x, y)?))
    }

    fn int_cmp(&mut self, base: usize, i: Instr, f: fn(&i64, &i64) -> bool) -> Result<(), Fault> {
        let (x, y) = (self.int(base, i.b)?, self.int(base, i.c)?);
        self.put(base, i.a, Value::bool(f(&x, &y)))
    }

    fn float_op(&mut self, base: usize, i: Instr, f: fn(f64, f64) -> f64) -> Result<(), Fault> {
        let (x, y) = (self.float(base, i.b)?, self.float(base, i.c)?);
        self.put(base, i.a, Value::float(f(x, y)))
    }

    fn float_cmp(&mut self, base: usize, i: Instr, f: fn(&f64, &f64) -> bool) -> Result<(), Fault> {
        let (x, y) = (self.float(base, i.b)?, self.float(base, i.c)?);
        self.put(base, i.a, Value::bool(f(&x, &y)))
    }

    /// The divisor is checked first: a zero (either sign) fails whatever the
    /// left operand is. A NaN divisor does not fail.
    fn float_divide(&mut self, base: usize, i: Instr) -> Result<(), Fault> {
        let y = self.float(base, i.c)?;
        if y == 0.0 {
            return Err(Code::RuntimeDivisionByZero.into());
        }
        let x = self.float(base, i.b)?;
        self.put(base, i.a, Value::float(x / y))
    }

    fn compare(
        &mut self,
        base: usize,
        i: Instr,
        f: fn(&Value, &Value) -> Option<bool>,
        negate: bool,
    ) -> Result<(), Fault> {
        let (x, y) = (
            self.register(base, usize::from(i.b))?,
            self.register(base, usize::from(i.c))?,
        );
        let answer = f(x, y).ok_or(WRONG_TAG)?;
        self.put(base, i.a, Value::bool(answer != negate))
    }

    pub(super) fn scalar(&mut self, i: Instr, base: usize) -> Result<Flow, Fault> {
        match i.op {
            Op::AddI => self.int_op(base, i, |x, y| overflow(x.checked_add(y)))?,
            Op::SubI => self.int_op(base, i, |x, y| overflow(x.checked_sub(y)))?,
            Op::MulI => self.int_op(base, i, |x, y| overflow(x.checked_mul(y)))?,
            Op::DivI => self.int_op(base, i, divide)?,
            Op::ModI => self.int_op(base, i, remainder)?,
            Op::NegI => {
                let x = overflow(self.int(base, i.b)?.checked_neg())?;
                self.put(base, i.a, Value::int(x))?;
            }
            Op::LtI => self.int_cmp(base, i, i64::lt)?,
            Op::LeI => self.int_cmp(base, i, i64::le)?,
            Op::AddF => self.float_op(base, i, |x, y| x + y)?,
            Op::SubF => self.float_op(base, i, |x, y| x - y)?,
            Op::MulF => self.float_op(base, i, |x, y| x * y)?,
            Op::DivF => self.float_divide(base, i)?,
            Op::NegF => {
                let x = self.float(base, i.b)?;
                self.put(base, i.a, Value::float(-x))?;
            }
            Op::LtF => self.float_cmp(base, i, f64::lt)?,
            Op::LeF => self.float_cmp(base, i, f64::le)?,
            Op::Not => {
                let x = self.register(base, usize::from(i.b))?.as_bool();
                self.put(base, i.a, Value::bool(!x.ok_or(WRONG_TAG)?))?;
            }
            Op::Eq => self.compare(base, i, Value::equal, false)?,
            Op::Ne => self.compare(base, i, Value::equal, true)?,
            Op::Same => self.compare(base, i, Value::same, false)?,
            Op::AddU | Op::SubU | Op::MulU | Op::DivU | Op::ModU | Op::LtU | Op::LeU => {
                self.unsigned_op(base, i)?
            }
            _ => return Err(INTERNAL.into()),
        }
        Ok(Flow::Next)
    }
}
