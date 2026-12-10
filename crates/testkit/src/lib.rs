//! Test support, std only. It depends on `micro-ports` and on no other
//! context, so any crate can use it as a dev-dependency without a cycle.

pub mod agcb;
pub mod cases;
pub mod fake_host;
pub mod hex;

pub use cases::{Case, check_cases, hex_cases};
pub use fake_host::{FakeHost, StdinEvent};
