//! Structs and enum variants: the shapes that a program declares, and the
//! values built on them. A value holds its shape by count, so the text of a
//! value needs no program, and a nullary variant is one value made once.

use alloc::boxed::Box;
use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::value::{Repr, Value};

/// A struct of the program: its number in the file, its name and the names of
/// its fields.
#[derive(Debug)]
pub struct StructType {
    index: u32,
    name: Box<str>,
    fields: Box<[Box<str>]>,
}

impl StructType {
    pub fn new<'a>(index: u32, name: &str, fields: impl Iterator<Item = &'a str>) -> Rc<Self> {
        Rc::new(Self {
            index,
            name: name.into(),
            fields: fields.map(Box::from).collect(),
        })
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn fields(&self) -> &[Box<str>] {
        &self.fields
    }
}

/// A variant of an enum of the program: its number among all the variants of
/// the file, the name of its enum and its own. `optional` marks the builtin
/// `Optional`, whose variants print as `none` and `some(x)`.
#[derive(Debug)]
pub struct VariantType {
    index: u32,
    owner: Rc<str>,
    name: Box<str>,
    optional: bool,
}

impl VariantType {
    pub fn new(index: u32, owner: Rc<str>, name: &str, optional: bool) -> Rc<Self> {
        Rc::new(Self {
            index,
            owner,
            name: name.into(),
            optional,
        })
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_optional(&self) -> bool {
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

/// Why a value could not be made from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateError {
    /// The heap cannot hold the copy.
    Heap,
    /// The value is not a struct, or a field is not one of its own.
    Wrong,
}

/// The items, taken into one allocation that is asked of the heap first.
fn reserved(items: impl ExactSizeIterator<Item = Value>) -> Result<Box<[Value]>, TryReserveError> {
    let mut held = Vec::new();
    held.try_reserve_exact(items.len())?;
    held.extend(items);
    Ok(held.into_boxed_slice())
}

impl Value {
    /// A struct of `ty` holding `fields`, which are asked of the heap first.
    pub fn try_struct(
        ty: &Rc<StructType>,
        fields: impl ExactSizeIterator<Item = Value>,
    ) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Struct(Rc::new(StructVal {
            ty: ty.clone(),
            fields: reserved(fields)?,
        }))))
    }

    /// A variant of `ty` holding `payload`, which is asked of the heap first.
    pub fn try_variant(
        ty: &Rc<VariantType>,
        payload: impl ExactSizeIterator<Item = Value>,
    ) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Enum(Rc::new(EnumVal {
            ty: ty.clone(),
            payload: reserved(payload)?,
        }))))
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

    /// This struct with the fields of `updates` (a field number and its new
    /// value) replaced: one copy of the fields, nothing below them.
    pub fn try_with(
        &self,
        updates: impl Iterator<Item = (usize, Value)>,
    ) -> Result<Self, UpdateError> {
        let Repr::Struct(old) = &self.0 else {
            return Err(UpdateError::Wrong);
        };
        let mut fields = Vec::new();
        fields
            .try_reserve_exact(old.fields.len())
            .map_err(|_| UpdateError::Heap)?;
        fields.extend(old.fields.iter().cloned());
        for (at, value) in updates {
            *fields.get_mut(at).ok_or(UpdateError::Wrong)? = value;
        }
        Ok(Self(Repr::Struct(Rc::new(StructVal {
            ty: old.ty.clone(),
            fields: fields.into_boxed_slice(),
        }))))
    }
}
