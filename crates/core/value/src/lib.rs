//! The values of a running program. `Value` is opaque: the interpreter uses
//! its methods only, so its layout can change behind them.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod channel;
mod drop;
mod float_text;
mod hash;
mod json;
mod json_encode;
mod json_from;
mod list;
mod map;
mod object;
mod print_ranges;
#[cfg(feature = "profile")]
mod profile;
mod quote;
mod resource;
mod result;
mod task;
mod text;
mod value;
mod walk;

pub use channel::{ChannelKey, ChannelReleases};
pub use hash::key_hash;
pub use json::{JsonNode, ParseJsonError};
pub use json_encode::EncodeJsonError;
pub use list::{Iter, List};
pub use map::{BadKey, BuildError, Entry, Map, Walk};
pub use object::{ObjectError, StructType, VariantType};
#[cfg(feature = "profile")]
pub use profile::clones_and_drops;
pub use quote::write_quoted;
pub use resource::{ResourceKey, ResourceReleases};
pub use result::write_halt_text;
pub use task::{TaskKey, TaskRef, TaskReleases};
pub use text::TextCursor;
pub use value::{Scalar, Value};
pub use walk::DebugError;
