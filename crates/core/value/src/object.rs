//! Structs and enum variants: the shapes that a program declares, and the
//! values built on them. A value holds its shape by count, so the text of a
//! value needs no program, and a nullary variant is one value made once.

use alloc::boxed::Box;
use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drop::DropNode;
use crate::value::{Repr, Value, probe_rc_slice, try_rc};

fn try_name(name: &str) -> Result<String, TryReserveError> {
    let mut owned = String::new();
    owned.try_reserve_exact(name.len())?;
    owned.push_str(name);
    Ok(owned)
}

fn or_alloc_error<T>(result: Result<Rc<T>, TryReserveError>) -> Rc<T> {
    match result {
        Ok(value) => value,
        Err(_) => alloc::alloc::handle_alloc_error(core::alloc::Layout::new::<T>()),
    }
}

/// A struct of the program: its number in the file, its name and the names of
/// its fields.
#[derive(Debug)]
pub struct StructType {
    index: u32,
    name: String,
    fields: Vec<String>,
    /// The builtin record `Error`: it prints as the call that builds it.
    error: bool,
}

/// The fields of the builtin `Error`, in the order of its layout.
const ERROR_FIELDS: [&str; 6] = ["kind", "message", "code", "details", "cause", "location"];

impl StructType {
    pub fn new<'a>(index: u32, name: &str, fields: impl Iterator<Item = &'a str>) -> Rc<Self> {
        or_alloc_error(Self::try_new(index, name, fields))
    }

    pub fn try_new<'a>(
        index: u32,
        name: &str,
        fields: impl Iterator<Item = &'a str>,
    ) -> Result<Rc<Self>, TryReserveError> {
        Self::try_build(index, name, fields, false)
    }

    /// The program's builtin `Error` record.
    pub fn new_error(index: u32) -> Rc<Self> {
        or_alloc_error(Self::try_new_error(index))
    }

    pub fn try_new_error(index: u32) -> Result<Rc<Self>, TryReserveError> {
        Self::try_build(index, "Error", ERROR_FIELDS.into_iter(), true)
    }

    fn try_build<'a>(
        index: u32,
        name: &str,
        fields: impl Iterator<Item = &'a str>,
        error: bool,
    ) -> Result<Rc<Self>, TryReserveError> {
        let mut names = Vec::new();
        names.try_reserve_exact(fields.size_hint().0)?;
        for field in fields {
            names.try_reserve(1)?;
            #[allow(
                clippy::disallowed_methods,
                reason = "space for this field was just reserved"
            )]
            names.push(try_name(field)?);
        }
        try_rc(Self {
            index,
            name: try_name(name)?,
            fields: names,
            error,
        })
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn is_error(&self) -> bool {
        self.error
    }

    pub(crate) fn fields(&self) -> &[String] {
        &self.fields
    }
}

/// A variant of an enum of the program: its number among all the variants of
/// the file, the name of its enum and its own, and how many items it holds.
/// `optional` marks the builtin
/// `Optional`, whose variants print as `none` and `some(x)`.
#[derive(Debug)]
pub struct VariantType {
    index: u32,
    owner: Rc<str>,
    name: String,
    arity: usize,
    optional: bool,
    nullary_enum: bool,
}

impl VariantType {
    pub fn new(index: u32, owner: Rc<str>, name: &str, arity: usize, optional: bool) -> Rc<Self> {
        or_alloc_error(Self::try_new(index, owner, name, arity, optional))
    }

    pub fn try_owner_name(name: &str) -> Result<Rc<str>, TryReserveError> {
        probe_rc_slice::<u8>(name.len())?;
        Ok(Rc::from(name))
    }

    pub fn try_new(
        index: u32,
        owner: Rc<str>,
        name: &str,
        arity: usize,
        optional: bool,
    ) -> Result<Rc<Self>, TryReserveError> {
        Self::try_new_in_enum(index, owner, name, arity, optional, false)
    }

    pub fn try_new_in_enum(
        index: u32,
        owner: Rc<str>,
        name: &str,
        arity: usize,
        optional: bool,
        nullary_enum: bool,
    ) -> Result<Rc<Self>, TryReserveError> {
        try_rc(Self {
            index,
            owner,
            name: try_name(name)?,
            arity,
            optional,
            nullary_enum,
        })
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn is_nullary_enum(&self) -> bool {
        self.nullary_enum
    }

    pub(crate) fn is_optional(&self) -> bool {
        self.optional
    }
}

#[derive(Debug)]
pub(crate) struct StructVal {
    pub(crate) ty: Rc<StructType>,
    pub(crate) fields: Box<[Value]>,
}

#[derive(Debug)]
pub(crate) struct EnumVal {
    pub(crate) ty: Rc<VariantType>,
    pub(crate) payload: Box<[Value]>,
}

/// Why a value could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectError {
    /// The heap cannot hold it.
    Heap,
    /// It does not fit its type: a count of items that is not the type's, a
    /// value that is not a struct, or a struct of another type.
    Shape,
}

/// The `n` items, taken into one allocation that is asked of the heap first.
#[allow(
    clippy::disallowed_methods,
    reason = "room for n fields is reserved before taking at most n items"
)]
fn reserved(n: usize, mut items: impl Iterator<Item = Value>) -> Result<Box<[Value]>, ObjectError> {
    let mut held = Vec::new();
    held.try_reserve_exact(n).map_err(|_| ObjectError::Heap)?;
    held.extend(items.by_ref().take(n));
    if held.len() != n || items.next().is_some() {
        return Err(ObjectError::Shape);
    }
    // Capacity already reserved with try_reserve_exact above.
    #[allow(clippy::disallowed_methods)]
    Ok(held.into_boxed_slice())
}

impl Value {
    /// A struct of `ty` holding `fields`, which are as many as the type has
    /// and are asked of the heap first.
    pub fn try_struct(
        ty: &Rc<StructType>,
        fields: impl Iterator<Item = Value>,
    ) -> Result<Self, ObjectError> {
        Ok(Self(Repr::Struct(
            try_rc(DropNode::new(StructVal {
                ty: ty.clone(),
                fields: reserved(ty.fields.len(), fields)?,
            }))
            .map_err(|_| ObjectError::Heap)?,
        )))
    }

    /// A variant of `ty` holding `payload`, which are as many as the variant
    /// has and are asked of the heap first.
    pub fn try_variant(
        ty: &Rc<VariantType>,
        payload: impl Iterator<Item = Value>,
    ) -> Result<Self, ObjectError> {
        Ok(Self(Repr::Enum(
            try_rc(DropNode::new(EnumVal {
                ty: ty.clone(),
                payload: reserved(ty.arity, payload)?,
            }))
            .map_err(|_| ObjectError::Heap)?,
        )))
    }

    /// The type of a struct and its fields.
    pub fn as_struct(&self) -> Option<(&StructType, &[Value])> {
        match &self.0 {
            Repr::Struct(s) => Some((&s.ty, &s.fields)),
            _ => None,
        }
    }

    /// The type of an enum value and its payload.
    pub fn as_variant(&self) -> Option<(&VariantType, &[Value])> {
        match &self.0 {
            Repr::Enum(e) => Some((&e.ty, &e.payload)),
            _ => None,
        }
    }

    /// This struct, which must be of `ty`, with the fields of `updates` (a
    /// field number and its new value) replaced: one copy of the fields,
    /// nothing below them.
    #[allow(
        clippy::disallowed_methods,
        reason = "room for the existing fields is reserved before copying"
    )]
    pub fn try_with(
        &self,
        ty: &StructType,
        updates: impl Iterator<Item = (usize, Value)>,
    ) -> Result<Self, ObjectError> {
        let Repr::Struct(old) = &self.0 else {
            return Err(ObjectError::Shape);
        };
        if old.ty.index() != ty.index() || old.fields.len() != ty.fields.len() {
            return Err(ObjectError::Shape);
        }
        let mut fields = Vec::new();
        fields
            .try_reserve_exact(old.fields.len())
            .map_err(|_| ObjectError::Heap)?;
        fields.extend(old.fields.iter().cloned());
        for (at, value) in updates {
            *fields.get_mut(at).ok_or(ObjectError::Shape)? = value;
        }
        Ok(Self(Repr::Struct(
            try_rc(DropNode::new(StructVal {
                ty: old.ty.clone(),
                // Capacity already reserved with try_reserve_exact above.
                #[allow(clippy::disallowed_methods)]
                fields: fields.into_boxed_slice(),
            }))
            .map_err(|_| ObjectError::Heap)?,
        )))
    }
}
