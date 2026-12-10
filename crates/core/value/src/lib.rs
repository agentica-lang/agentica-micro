//! The values of a running program. `Value` is opaque: the interpreter uses
//! its methods only, so its layout can change behind them.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod float_text;
mod value;

pub use value::Value;
