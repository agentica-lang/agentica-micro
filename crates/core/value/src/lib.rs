//! The values of a running program. `Value` is opaque: the interpreter uses
//! its methods only, so its layout can change behind them.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod drop;
mod float_text;
mod list;
mod print_ranges;
mod quote;
mod value;
mod walk;

pub use list::{Iter, List};
pub use value::Value;
