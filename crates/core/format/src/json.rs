//! The typed JSON records of the file: the decodable struct records after the
//! types, and the three optional last sections (§18.3.2, §18.3.4). A VM without
//! typed JSON must still check them to find the next section, but keeps
//! nothing: what is read here is dropped when the load ends.

use alloc::vec::Vec;

use crate::reader::Reader;
use crate::types::narrow_range;
use crate::{
    Constant, DefaultFault, EmptySection, Enum, IndexKind, LoadError, RecordKind, Struct, Table,
    Type, Variant, cost,
};

/// The tables that the optional sections refer to.
pub(crate) struct Tables<'t, 'a> {
    pub(crate) structs: &'t [Struct<'a>],
    pub(crate) types: &'t [Type],
    pub(crate) enums: &'t [Enum<'a>],
    pub(crate) variants: &'t [Variant<'a>],
    pub(crate) constants: &'t [Constant<'a>],
}

/// A decodable struct or an instance of a generic struct: the struct, its
/// linked name and a type per field.
struct StructRecord<'a> {
    struct_index: u32,
    name: &'a str,
    field_types: Vec<u32>,
}

/// What the records say, as far as the loader needs it to check the rest.
#[derive(Default)]
pub(crate) struct Records<'a> {
    structs: Vec<StructRecord<'a>>,
    enums: Vec<(u32, &'a str)>,
    instances: Vec<StructRecord<'a>>,
    /// The indexes of `instances`, sorted by struct and then by index, so the
    /// instances of one struct are found by a binary search and keep the file
    /// order. Not charged: C has no such table.
    instances_by_struct: Vec<u32>,
}

impl<'a> Records<'a> {
    /// A `u32` count, then for each decodable struct its index (increasing),
    /// its linked name and a type per field. No linked name may repeat.
    #[allow(
        clippy::disallowed_methods,
        reason = "the loader reserves the table before filling it"
    )]
    pub(crate) fn read_structs(
        r: &mut Reader<'a>,
        structs: &[Struct<'a>],
        type_count: usize,
    ) -> Result<Self, LoadError> {
        let count = r.count(8, Table::DecodableStruct)?;
        let mut names: Vec<&str> = r.table(count, cost::POINTER)?;
        let mut records: Vec<StructRecord<'a>> = r.reserve(count)?;
        for _ in 0..count {
            let struct_index = r.u32()?;
            let target = structs
                .get(struct_index as usize)
                .ok_or(LoadError::IndexOutOfRange {
                    what: IndexKind::Struct,
                })?;
            if records
                .last()
                .is_some_and(|last| struct_index <= last.struct_index)
            {
                return Err(LoadError::RecordOrder {
                    what: RecordKind::DecodableStructs,
                });
            }
            let name = r.str()?;
            names.push(name);
            if name.contains('[') && target.fields.len() != 1 {
                return Err(LoadError::JsonRoot);
            }
            let field_types = read_field_types(r, target.fields.len(), type_count)?;
            records.push(StructRecord {
                struct_index,
                name,
                field_types,
            });
        }
        reject_repeats(&mut names)?;
        Ok(Self {
            structs: records,
            ..Self::default()
        })
    }

    /// The type of each field of a decodable struct.
    pub(crate) fn field_types(&self, index: u32) -> Option<&[u32]> {
        self.struct_record(index).map(|r| r.field_types.as_slice())
    }

    pub(crate) fn has_struct(&self, index: u32) -> bool {
        self.struct_record(index).is_some()
    }

    pub(crate) fn has_enum(&self, index: u32) -> bool {
        self.enums.binary_search_by_key(&index, |&(i, _)| i).is_ok()
    }

    pub(crate) fn instance_count(&self) -> usize {
        self.instances.len()
    }

    fn struct_record(&self, index: u32) -> Option<&StructRecord<'a>> {
        let at = self
            .structs
            .binary_search_by_key(&index, |s| s.struct_index)
            .ok()?;
        self.structs.get(at)
    }

    /// The optional sections that follow the entry, each present only if 4 or
    /// more bytes are left, and only after the one before it.
    pub(crate) fn read_optional(
        &mut self,
        r: &mut Reader<'a>,
        t: &Tables<'_, 'a>,
    ) -> Result<(), LoadError> {
        if r.left() >= 4 {
            self.read_enums(r, t)?;
        }
        if r.left() >= 4 {
            self.read_instances(r, t)?;
        }
        if r.left() >= 4 {
            self.read_defaults(r, t)?;
        }
        Ok(())
    }

    /// Decodable enums: the enum index (increasing), the linked name and a
    /// type per payload item of its variants. Empty only when more follows.
    #[allow(
        clippy::disallowed_methods,
        reason = "the loader reserves the table before filling it"
    )]
    fn read_enums(&mut self, r: &mut Reader<'a>, t: &Tables<'_, 'a>) -> Result<(), LoadError> {
        let count = r.count(8, Table::DecodableEnum)?;
        if count == 0 && r.left() < 4 {
            return Err(LoadError::EmptySection {
                what: EmptySection::DecodableEnums,
            });
        }
        let mut names: Vec<&str> = r.table(count, cost::POINTER)?;
        self.enums = r.reserve(count)?;
        for _ in 0..count {
            let index = r.u32()?;
            let target = t
                .enums
                .get(index as usize)
                .ok_or(LoadError::IndexOutOfRange {
                    what: IndexKind::Enum,
                })?;
            if self.enums.last().is_some_and(|&(last, _)| index <= last) {
                return Err(LoadError::RecordOrder {
                    what: RecordKind::DecodableEnums,
                });
            }
            let name = r.str()?;
            names.push(name);
            let items = payload_items(t.variants, target);
            if items.saturating_mul(cost::INDEX) > r.left() {
                return Err(LoadError::CountExceedsFile {
                    table: Table::PayloadType,
                });
            }
            r.charge(items.saturating_mul(cost::INDEX))?;
            for _ in 0..items {
                if r.u32()? as usize >= t.types.len() {
                    return Err(LoadError::IndexOutOfRange {
                        what: IndexKind::Type,
                    });
                }
            }
            self.enums.push((index, name));
        }
        reject_repeats(&mut names)
    }

    /// Struct instances (`Box[Int]`): the struct, the linked name with the type
    /// arguments, and a type per field. No linked name of a struct record, an
    /// enum record or an instance may repeat.
    #[allow(
        clippy::disallowed_methods,
        reason = "the loader reserves the table before filling it"
    )]
    fn read_instances(&mut self, r: &mut Reader<'a>, t: &Tables<'_, 'a>) -> Result<(), LoadError> {
        let count = r.count(8, Table::StructInstance)?;
        if count == 0 && r.left() < 4 {
            return Err(LoadError::EmptySection {
                what: EmptySection::StructInstances,
            });
        }
        r.charge(count.saturating_mul(cost::INSTANCE))?;
        self.instances = r.reserve(count)?;
        for _ in 0..count {
            let struct_index = r.u32()?;
            let target =
                t.structs
                    .get(struct_index as usize)
                    .ok_or(LoadError::IndexOutOfRange {
                        what: IndexKind::Struct,
                    })?;
            let name = r.str()?;
            let field_types = read_field_types(r, target.fields.len(), t.types.len())?;
            self.instances.push(StructRecord {
                struct_index,
                name,
                field_types,
            });
        }
        self.instances_by_struct = r.reserve(count)?;
        self.instances_by_struct
            .extend((0..count).filter_map(|i| u32::try_from(i).ok()));
        let instances = &self.instances;
        self.instances_by_struct
            .sort_unstable_by_key(|&i| (instances.get(i as usize).map(|x| x.struct_index), i));
        let named = (self.structs.len())
            .saturating_add(self.enums.len())
            .saturating_add(self.instances.len());
        let mut names: Vec<&str> = r.table(named, cost::POINTER)?;
        names.extend(self.structs.iter().map(|s| s.name));
        names.extend(self.enums.iter().map(|&(_, name)| name));
        names.extend(self.instances.iter().map(|i| i.name));
        reject_repeats(&mut names)
    }

    /// Field defaults: struct, field, kind and number, in increasing (struct,
    /// field) order, for the structs that `JSON.decode` can build.
    fn read_defaults(&self, r: &mut Reader<'a>, t: &Tables<'_, 'a>) -> Result<(), LoadError> {
        let count = r.count(16, Table::FieldDefault)?;
        if count == 0 {
            return Err(LoadError::EmptySection {
                what: EmptySection::FieldDefaults,
            });
        }
        r.charge(t.structs.len().saturating_mul(cost::POINTER))?;
        let mut last: Option<(u32, u32)> = None;
        for _ in 0..count {
            let (struct_index, field, kind, number) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
            let target =
                t.structs
                    .get(struct_index as usize)
                    .ok_or(LoadError::IndexOutOfRange {
                        what: IndexKind::Struct,
                    })?;
            if field as usize >= target.fields.len() {
                return Err(LoadError::IndexOutOfRange {
                    what: IndexKind::Field,
                });
            }
            if last.is_some_and(|at| (struct_index, field) <= at) {
                return Err(LoadError::RecordOrder {
                    what: RecordKind::FieldDefaults,
                });
            }
            check_default_value(t, kind, number)?;
            self.check_default_fits(t, struct_index, field as usize, (kind, number))?;
            if last.is_none_or(|(s, _)| s != struct_index) {
                r.charge(target.fields.len().saturating_mul(cost::FIELD_DEFAULT))?;
            }
            last = Some((struct_index, field));
        }
        Ok(())
    }

    /// The default must fit the field type in the struct record and in each
    /// instance of the struct, in file order; the struct needs one of them.
    fn check_default_fits(
        &self,
        t: &Tables<'_, 'a>,
        struct_index: u32,
        field: usize,
        default: (u32, u32),
    ) -> Result<(), LoadError> {
        let record = self.struct_record(struct_index);
        let first = self.instances_by_struct.partition_point(|&i| {
            self.instances
                .get(i as usize)
                .is_some_and(|x| x.struct_index < struct_index)
        });
        let instances = self
            .instances_by_struct
            .iter()
            .skip(first)
            .filter_map(|&i| self.instances.get(i as usize))
            .take_while(|x| x.struct_index == struct_index);
        let mut built = false;
        for built_from in record.into_iter().chain(instances) {
            built = true;
            let fits = built_from
                .field_types
                .get(field)
                .and_then(|&ty| t.types.get(ty as usize))
                .is_some_and(|&ty| default_fits(t, ty, default));
            if !fits {
                return Err(LoadError::FieldDefault {
                    what: DefaultFault::Type,
                });
            }
        }
        if built {
            Ok(())
        } else {
            Err(LoadError::FieldDefault {
                what: DefaultFault::Unbuildable,
            })
        }
    }
}

/// A type index per field, each in the type table.
#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
fn read_field_types(
    r: &mut Reader<'_>,
    count: usize,
    type_count: usize,
) -> Result<Vec<u32>, LoadError> {
    if count.saturating_mul(cost::INDEX) > r.left() {
        return Err(LoadError::CountExceedsFile {
            table: Table::FieldType,
        });
    }
    let mut types = r.table(count, cost::INDEX)?;
    for _ in 0..count {
        let ty = r.u32()?;
        if ty as usize >= type_count {
            return Err(LoadError::IndexOutOfRange {
                what: IndexKind::Type,
            });
        }
        types.push(ty);
    }
    Ok(types)
}

/// The payload items of an enum: the sum of the arities of its variants.
fn payload_items(variants: &[Variant<'_>], e: &Enum<'_>) -> usize {
    variants
        .get(e.first_variant as usize..)
        .and_then(|from| from.get(..e.variant_count as usize))
        .map_or(0, |mine| {
            mine.iter()
                .fold(0usize, |sum, v| sum.saturating_add(v.arity as usize))
        })
}

/// No two linked names may be equal.
fn reject_repeats(names: &mut [&str]) -> Result<(), LoadError> {
    names.sort_unstable();
    if names.windows(2).any(|pair| pair.first() == pair.get(1)) {
        return Err(LoadError::DuplicateJsonName);
    }
    Ok(())
}

/// Kinds: 1 the constant `number`, 2 an empty List, 3 an empty Map (number 0
/// for both), 4 the variant `number`, which has no payload.
fn check_default_value(t: &Tables<'_, '_>, kind: u32, number: u32) -> Result<(), LoadError> {
    let fault = |what| Err(LoadError::FieldDefault { what });
    match kind {
        1 if number as usize >= t.constants.len() => Err(LoadError::IndexOutOfRange {
            what: IndexKind::Constant,
        }),
        1 => Ok(()),
        2 | 3 if number != 0 => fault(DefaultFault::Number),
        2 | 3 => Ok(()),
        4 => match t.variants.get(number as usize) {
            Some(variant) if variant.arity == 0 => Ok(()),
            _ => fault(DefaultFault::Variant),
        },
        _ => fault(DefaultFault::Kind),
    }
}

/// Whether the default fits the field type: a constant of its scalar kind (an
/// Int in range for a narrow integer), an empty List or Map, or a variant
/// without a payload of its enum.
fn default_fits(t: &Tables<'_, '_>, ty: Type, (kind, number): (u32, u32)) -> bool {
    match kind {
        1 => match (ty, t.constants.get(number as usize)) {
            (Type::Int, Some(Constant::Int(_)))
            | (Type::Float, Some(Constant::Float(_)))
            | (Type::Bool, Some(Constant::Bool(_)))
            | (Type::String, Some(Constant::String(_)))
            | (Type::UInt64, Some(Constant::UInt64(_))) => true,
            (ty, Some(&Constant::Int(value))) => narrow_range(ty)
                .is_some_and(|(least, greatest)| (least..=greatest).contains(&value)),
            _ => false,
        },
        2 => matches!(ty, Type::List(_)),
        3 => matches!(ty, Type::Map(_) | Type::IntMap(_)),
        _ => match (ty, t.variants.get(number as usize)) {
            (Type::Enum(index), Some(variant)) => variant.owner == index,
            _ => false,
        },
    }
}
