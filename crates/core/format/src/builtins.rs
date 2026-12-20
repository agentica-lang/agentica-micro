use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{LoadError, Table, cost};

/// A builtin the program calls, by the key and arity of the compiler catalog.
/// Linking it to an entry of the profile, or to a refusal, is not the loader's
/// job: a pair this VM does not know still reads, and `Vm::load` refuses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin<'a> {
    pub key: &'a str,
    pub arity: u32,
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<Vec<Builtin<'a>>, LoadError> {
    let count = r.count(8, Table::Builtin)?;
    let mut builtins = r.table(count, cost::POINTER)?;
    for _ in 0..count {
        builtins.push(Builtin {
            key: r.str()?,
            arity: r.u32()?,
        });
    }
    Ok(builtins)
}
