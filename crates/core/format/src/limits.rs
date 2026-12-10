//! The limits of the loader, each as in `vm/loader.c` and `vm/value.h` of the
//! pinned release.

/// Fields of a struct: `d->count > 65535` in `load_tables`.
pub(crate) const MAX_FIELDS: usize = 65_535;

/// Parameters of a variant: `v->arity > 65535` in `load_tables`.
pub(crate) const MAX_ARITY: usize = 65_535;

/// `AGC_MAX_TYPES`.
pub(crate) const MAX_TYPES: usize = 65_535;

/// `AGC_MAX_GLOBALS`.
pub(crate) const MAX_GLOBALS: usize = 65_535;

/// `AGC_MAX_TYPE_DEPTH`.
pub(crate) const MAX_TYPE_DEPTH: u16 = 1024;

/// Registers of a function: `f->registers > 65535` in `load`.
pub(crate) const MAX_REGISTERS: usize = 65_535;
