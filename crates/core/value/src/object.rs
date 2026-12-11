//! Structs and enum variants: the shapes that a program declares, and the
//! values built on them. A value holds its shape by count, so the text of a
//! value needs no program, and a nullary variant is one value made once.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::value::{Repr, Value, try_rc};

/// A struct of the program: its number in the file, its name and the names of
/// its fields.
#[derive(Debug)]
pub struct StructType {
    index: u32,
    name: Box<str>,
    fields: Box<[Box<str>]>,
    /// The builtin record `Error`: it prints as the call that builds it.
    error: bool,
}

/// The fields of the builtin `Error`, in the order of its layout.
const ERROR_FIELDS: [&str; 6] = ["kind", "message", "code", "details", "cause", "location"];

impl StructType {
    // Load-time type table only (`Vm::load`).
    #[allow(clippy::disallowed_methods)]
    pub fn new<'a>(index: u32, name: &str, fields: impl Iterator<Item = &'a str>) -> Rc<Self> {
        Rc::new(Self {
            index,
            name: name.into(),
            fields: fields.map(Box::from).collect(),
            error: false,
        })
    }

    /// The program's builtin `Error` record (kind, message, code, details,
    /// cause and location), which the loader found by its name, fields and
    /// field types.
    // Load-time type table only (`Vm::load`).
    #[allow(clippy::disallowed_methods)]
    pub fn new_error(index: u32) -> Rc<Self> {
        Rc::new(Self {
            index,
            name: "Error".into(),
            fields: ERROR_FIELDS.into_iter().map(Box::from).collect(),
            error: true,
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

    pub(crate) fn fields(&self) -> &[Box<str>] {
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
    name: Box<str>,
    arity: usize,
    optional: bool,
}

impl VariantType {
    // Load-time type table only (`Vm::load`).
    #[allow(clippy::disallowed_methods)]
    pub fn new(index: u32, owner: Rc<str>, name: &str, arity: usize, optional: bool) -> Rc<Self> {
        Rc::new(Self {
            index,
            owner,
            name: name.into(),
            arity,
            optional,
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
            try_rc(StructVal {
                ty: ty.clone(),
                fields: reserved(ty.fields.len(), fields)?,
            })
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
            try_rc(EnumVal {
                ty: ty.clone(),
                payload: reserved(ty.arity, payload)?,
            })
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
            try_rc(StructVal {
                ty: old.ty.clone(),
                // Capacity already reserved with try_reserve_exact above.
                #[allow(clippy::disallowed_methods)]
                fields: fields.into_boxed_slice(),
            })
            .map_err(|_| ObjectError::Heap)?,
        )))
    }
}
