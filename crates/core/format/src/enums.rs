use alloc::vec::Vec;

use crate::limits::MAX_ARITY;
use crate::reader::Reader;
use crate::{BuiltinFault, Limit, LoadError, Table, cost};

/// An enum: its name and its variants, which are numbered over all enums in
/// file order (`first_variant` is the number of the first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enum<'a> {
    pub name: &'a str,
    pub first_variant: u32,
    pub variant_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variant<'a> {
    pub name: &'a str,
    pub owner: u32,
    pub arity: u32,
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<(Vec<Enum<'a>>, Vec<Variant<'a>>), LoadError> {
    let count = r.count(8, Table::Enum)?;
    let mut enums = r.table(count, cost::ENUM)?;
    let total = count_variants(r.clone(), count)?;
    let mut variants = r.table(total, cost::VARIANT)?;
    for owner in 0..count {
        let name = r.str()?;
        let first_variant = u32::try_from(variants.len()).map_err(|_| too_many_variants())?;
        let variant_count = r.count(8, Table::Variant)?;
        for _ in 0..variant_count {
            let name = r.str()?;
            let arity = r.u32()?;
            if arity as usize > MAX_ARITY {
                return Err(LoadError::TooMany { what: Limit::Arity });
            }
            if arity == 0 {
                r.charge(cost::NULLARY_VARIANT)?;
            }
            let owner = u32::try_from(owner).map_err(|_| too_many_variants())?;
            variants.push(Variant { name, owner, arity });
        }
        enums.push(Enum {
            name,
            first_variant,
            variant_count: u32::try_from(variant_count).map_err(|_| too_many_variants())?,
        });
    }
    Ok((enums, variants))
}

fn too_many_variants() -> LoadError {
    LoadError::TooMany {
        what: Limit::Variants,
    }
}

/// The variants of all the enums, counted on a copy of the reader, so the
/// table can be charged and sized before it is filled.
fn count_variants(mut r: Reader<'_>, enums: usize) -> Result<usize, LoadError> {
    let mut total: usize = 0;
    for _ in 0..enums {
        r.skip_str()?;
        let count = r.count(8, Table::Variant)?;
        for _ in 0..count {
            r.skip_str()?;
            r.u32()?;
        }
        total = total.saturating_add(count);
    }
    u32::try_from(total).map_err(|_| too_many_variants())?;
    Ok(total)
}

/// The builtin enums that the loader finds by display name and shape.
/// `JSON.Field`: Absent, Null, Value(1). `JSON.Node`: Null, then Bool, Int,
/// BigInt, Float, String, Array, Object (1 each). `Optional`: None, Some(1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinEnum {
    JsonField,
    JsonNode,
    Optional,
}

impl BuiltinEnum {
    fn name(self) -> &'static str {
        match self {
            Self::JsonField => "JSON.Field",
            Self::JsonNode => "JSON.Node",
            Self::Optional => "Optional",
        }
    }

    fn variants(self) -> &'static [(&'static str, u32)] {
        match self {
            Self::JsonField => &[("Absent", 0), ("Null", 0), ("Value", 1)],
            Self::JsonNode => &[
                ("Null", 0),
                ("Bool", 1),
                ("Int", 1),
                ("BigInt", 1),
                ("Float", 1),
                ("String", 1),
                ("Array", 1),
                ("Object", 1),
            ],
            Self::Optional => &[("None", 0), ("Some", 1)],
        }
    }

    fn twice_fault(self) -> BuiltinFault {
        match self {
            Self::JsonField => BuiltinFault::JsonFieldTwice,
            Self::JsonNode => BuiltinFault::JsonNodeTwice,
            Self::Optional => BuiltinFault::OptionalTwice,
        }
    }

    /// The fault of a wrong shape, or `None` for the enum that is an ordinary
    /// enum when it has another shape.
    fn shape_fault(self) -> Option<BuiltinFault> {
        match self {
            Self::JsonField => Some(BuiltinFault::JsonFieldShape),
            Self::JsonNode => Some(BuiltinFault::JsonNodeShape),
            Self::Optional => None,
        }
    }
}

/// The number of the builtin enum in the file, if it declares it. A second
/// one is an error, and is checked before its shape (as in C). A `JSON.Field`
/// or `JSON.Node` of the wrong shape is an error; an `Optional` of another
/// shape is an ordinary enum.
pub(crate) fn find_builtin(
    which: BuiltinEnum,
    enums: &[Enum<'_>],
    variants: &[Variant<'_>],
) -> Result<Option<usize>, LoadError> {
    let expected = which.variants();
    let mut found = None;
    for (number, e) in enums
        .iter()
        .enumerate()
        .filter(|(_, e)| e.name == which.name())
    {
        let mine = variants
            .get(e.first_variant as usize..)
            .and_then(|from| from.get(..e.variant_count as usize));
        let shape = mine.is_some_and(|mine| {
            mine.len() == expected.len()
                && mine
                    .iter()
                    .zip(expected)
                    .all(|(v, (name, arity))| v.name == *name && v.arity == *arity)
        });
        let shape_fault = which.shape_fault().filter(|_| !shape);
        if !shape && shape_fault.is_none() {
            continue;
        }
        if found.is_some() {
            return Err(LoadError::BuiltinEnum {
                what: which.twice_fault(),
            });
        }
        if let Some(what) = shape_fault {
            return Err(LoadError::BuiltinEnum { what });
        }
        found = Some(number);
    }
    Ok(found)
}
