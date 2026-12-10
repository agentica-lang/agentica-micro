use alloc::vec::Vec;

use crate::limits::MAX_U16;
use crate::reader::Reader;
use crate::{LoadError, cost};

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

pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<(Vec<Enum<'a>>, Vec<Variant<'a>>), LoadError> {
    let count = r.count(8, "enum")?;
    let mut enums = r.table(count, cost::ENUM)?;
    let total = count_variants(r.clone(), count)?;
    let mut variants = r.table(total, cost::VARIANT)?;
    for owner in 0..count {
        let name = r.str()?;
        let first_variant = u32::try_from(variants.len()).map_err(|_| too_many_variants())?;
        let variant_count = r.count(8, "variant")?;
        for _ in 0..variant_count {
            let name = r.str()?;
            let arity = r.u32()?;
            if arity as usize > MAX_U16 {
                return Err(LoadError::TooMany { what: "arity" });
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
    LoadError::TooMany { what: "variants" }
}

/// The variants of all the enums, counted on a copy of the reader, so the
/// table can be charged and sized before it is filled.
fn count_variants(mut r: Reader<'_>, enums: usize) -> Result<usize, LoadError> {
    let mut total: usize = 0;
    for _ in 0..enums {
        r.skip_str()?;
        let count = r.count(8, "variant")?;
        for _ in 0..count {
            r.skip_str()?;
            r.u32()?;
        }
        total = total.saturating_add(count);
    }
    u32::try_from(total).map_err(|_| too_many_variants())?;
    Ok(total)
}

/// Which of the builtin enums the file declares. The loader finds them by
/// their display name and shape.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Builtin {
    pub(crate) json_field: bool,
    pub(crate) optional: bool,
}

/// `JSON.Field`: Absent, Null, Value(1). `JSON.Node`: Null, then Bool, Int,
/// BigInt, Float, String, Array, Object (1 each). `Optional`: None, Some(1).
/// A wrong `JSON.Field` or `JSON.Node` is an error; an `Optional` of another
/// shape is an ordinary enum. Each at most once.
pub(crate) fn find_builtin(
    enums: &[Enum<'_>],
    variants: &[Variant<'_>],
) -> Result<Builtin, LoadError> {
    const FIELD: &[(&str, u32)] = &[("Absent", 0), ("Null", 0), ("Value", 1)];
    const NODE: &[(&str, u32)] = &[
        ("Null", 0),
        ("Bool", 1),
        ("Int", 1),
        ("BigInt", 1),
        ("Float", 1),
        ("String", 1),
        ("Array", 1),
        ("Object", 1),
    ];
    const OPTIONAL: &[(&str, u32)] = &[("None", 0), ("Some", 1)];

    let mut found = Builtin::default();
    let mut node = false;
    for e in enums {
        let shape = |expected: &[(&str, u32)]| {
            let mine = variants
                .get(e.first_variant as usize..)
                .and_then(|from| from.get(..e.variant_count as usize));
            mine.is_some_and(|mine| {
                mine.len() == expected.len()
                    && mine
                        .iter()
                        .zip(expected)
                        .all(|(v, (name, arity))| v.name == *name && v.arity == *arity)
            })
        };
        if e.name == "Optional" && shape(OPTIONAL) && core::mem::replace(&mut found.optional, true)
        {
            return Err(LoadError::BuiltinEnum {
                what: "Optional twice",
            });
        }
        match e.name {
            "JSON.Field" => {
                if !shape(FIELD) {
                    return Err(LoadError::BuiltinEnum {
                        what: "JSON.Field shape",
                    });
                }
                if core::mem::replace(&mut found.json_field, true) {
                    return Err(LoadError::BuiltinEnum {
                        what: "JSON.Field twice",
                    });
                }
            }
            "JSON.Node" => {
                if !shape(NODE) {
                    return Err(LoadError::BuiltinEnum {
                        what: "JSON.Node shape",
                    });
                }
                if core::mem::replace(&mut node, true) {
                    return Err(LoadError::BuiltinEnum {
                        what: "JSON.Node twice",
                    });
                }
            }
            _ => {}
        }
    }
    Ok(found)
}
