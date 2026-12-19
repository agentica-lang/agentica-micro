//! `STRUCT`, `FIELD`, `STRUCT_WITH`, `ENUM`, `IS_VARIANT`, `PAYLOAD`,
//! `JUMP_VARIANT` and `NO_MATCH`, and the types they build values of. The
//! loader bounds a `FIELD` or `PAYLOAD` only by the largest count in the file,
//! so a field or a payload that the value does not have is `RUNTIME-INTERNAL`
//! at span 0, as an operand of the wrong kind is.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use micro_builtins::ErrorKit;
use micro_diag::Code;
use micro_format::{IndexKind, Instr, LoadError, Op, Program};
use micro_value::{DebugError, JsonNode, ObjectError, StructType, Value, VariantType};

use super::{At, Fault, INTERNAL, Vm, WRONG_TAG};

/// A variant of the file, with the one value that every use of it gets when
/// it holds nothing.
pub(super) struct Variant {
    pub(super) ty: Rc<VariantType>,
    shared: Option<Value>,
}

impl Variant {
    /// The one value of a variant that holds nothing.
    pub(super) fn shared(&self) -> Option<&Value> {
        self.shared.as_ref()
    }
}

/// The builtin records and enums that a std module re-exports print under the
/// name a program writes (`vm/text.c`, `written_names`).
pub(super) fn written(name: &str) -> &str {
    match name {
        "HttpWire.ClientOptions" => "HTTP.ClientOptions",
        "HttpWire.Header" => "HTTP.Header",
        "HttpWire.Request" => "HTTP.Request",
        "HttpWire.Response" => "HTTP.Response",
        "HttpWire.ServerOptions" => "HTTP.ServerOptions",
        "LogRegistry.Event" => "Logger.Event",
        "LogRegistry.Level" => "Logger.Level",
        other => other,
    }
}

fn reserve<T>(v: &mut Vec<T>, n: usize) -> Result<(), LoadError> {
    v.try_reserve_exact(n).map_err(|_| LoadError::TooMuchMemory)
}

/// The struct types and the variants of the file, in the order of its tables.
#[allow(
    clippy::disallowed_methods,
    reason = "struct, owner name, and variant slots are reserved before filling"
)]
pub(super) fn tables(
    program: &Program<'_>,
) -> Result<(Vec<Rc<StructType>>, Vec<Variant>), LoadError> {
    let mut structs = Vec::new();
    reserve(&mut structs, program.structs.len())?;
    for (index, s) in program.structs.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| LoadError::TooMuchMemory)?;
        let fields = s.fields.iter().copied();
        let is_error = program.error == Some(usize::try_from(index).unwrap_or(usize::MAX));
        structs.push(
            if is_error {
                StructType::try_new_error(index)
            } else {
                StructType::try_new(index, written(s.name), fields)
            }
            .map_err(|_| LoadError::TooMuchMemory)?,
        );
    }
    let mut owners = Vec::new();
    reserve(&mut owners, program.enums.len())?;
    for owner in &program.enums {
        let first = owner.first_variant as usize;
        let variants = program
            .variants
            .get(first..first.saturating_add(owner.variant_count as usize))
            .ok_or(LoadError::IndexOutOfRange {
                what: IndexKind::Enum,
            })?;
        let name = VariantType::try_owner_name(written(owner.name))
            .map_err(|_| LoadError::TooMuchMemory)?;
        owners.push((name, variants.iter().all(|variant| variant.arity == 0)));
    }
    let mut variants = Vec::new();
    reserve(&mut variants, program.variants.len())?;
    for (index, v) in program.variants.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| LoadError::TooMuchMemory)?;
        let owner = usize::try_from(v.owner).map_err(|_| LoadError::TooMuchMemory)?;
        let (name, nullary) = owners.get(owner).ok_or(LoadError::IndexOutOfRange {
            what: IndexKind::Enum,
        })?;
        let arity = usize::try_from(v.arity).map_err(|_| LoadError::TooMuchMemory)?;
        let optional = program.optional == Some(owner);
        let ty =
            VariantType::try_new_in_enum(index, name.clone(), v.name, arity, optional, *nullary)
                .map_err(|_| LoadError::TooMuchMemory)?;
        let shared = if arity == 0 {
            let none = Value::try_variant(&ty, core::iter::empty());
            Some(none.map_err(|_| LoadError::TooMuchMemory)?)
        } else {
            None
        };
        variants.push(Variant { ty, shared });
    }
    Ok((structs, variants))
}

/// What makes an `Error`: the record's type and the value `none` of the
/// builtin `Optional`, when the file has both.
pub(super) fn error_kit(
    program: &Program<'_>,
    structs: &[Rc<StructType>],
    variants: &[Variant],
) -> Result<Option<ErrorKit>, LoadError> {
    let Some((ty, none)) = program.error.and_then(|index| structs.get(index)).zip(
        program
            .optional
            .and_then(|index| program.enums.get(index))
            .and_then(|optional| usize::try_from(optional.first_variant).ok())
            .and_then(|index| variants.get(index))
            .and_then(Variant::shared),
    ) else {
        return Ok(None);
    };
    ErrorKit::try_new(ty.clone(), none.clone())
        .map(Some)
        .map_err(|_| LoadError::TooMuchMemory)
}

fn failed(e: ObjectError) -> Fault {
    match e {
        ObjectError::Heap => Code::RuntimeHeapLimit.into(),
        ObjectError::Shape => WRONG_TAG,
    }
}

/// A text that grows as the heap allows: a failure to grow is an error of the
/// sink, and `full` says that it was the heap.
pub(super) struct Sink {
    pub(super) text: String,
    pub(super) full: bool,
}

impl Write for Sink {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.text.try_reserve(s.len()).is_err() {
            self.full = true;
            return Err(fmt::Error);
        }
        self.text.push_str(s);
        Ok(())
    }
}

impl Vm<'_> {
    pub(super) fn object(&mut self, i: Instr, base: usize) -> Result<(), Fault> {
        let (a, b) = (usize::from(i.a), usize::from(i.b));
        let c = usize::from(i.c);
        let value = match i.op {
            Op::Struct => {
                let ty = self.structs.get(c).ok_or(INTERNAL)?;
                let count = self.program.structs.get(c).ok_or(INTERNAL)?.fields.len();
                let items = self.window(base, b, count)?.iter().cloned();
                Value::try_struct(ty, items).map_err(failed)?
            }
            Op::Enum => {
                let slot = self.variants.get(c).ok_or(INTERNAL)?;
                match &slot.shared {
                    Some(shared) => shared.clone(),
                    None => {
                        let arity = self.program.variants.get(c).ok_or(INTERNAL)?.arity;
                        let arity = usize::try_from(arity).map_err(|_| INTERNAL)?;
                        let items = self.window(base, b, arity)?.iter().cloned();
                        Value::try_variant(&slot.ty, items).map_err(failed)?
                    }
                }
            }
            Op::StructWith => {
                let update = self.program.updates.get(c).ok_or(INTERNAL)?;
                let ty = usize::try_from(update.struct_index).map_err(|_| INTERNAL)?;
                let ty = self.structs.get(ty).ok_or(INTERNAL)?;
                let old = self.register(base, b)?;
                let values = self.window(base, b.saturating_add(1), update.fields.len())?;
                let at = update
                    .fields
                    .iter()
                    .map(|f| usize::try_from(*f).unwrap_or(usize::MAX));
                old.try_with(ty, at.zip(values.iter().cloned()))
                    .map_err(failed)?
            }
            Op::Field => {
                let (_, fields) = self.register(base, b)?.as_struct().ok_or(WRONG_TAG)?;
                fields.get(c).ok_or(WRONG_TAG)?.clone()
            }
            Op::Payload => {
                let (_, payload) = self.register(base, b)?.as_variant().ok_or(WRONG_TAG)?;
                payload.get(c).ok_or(WRONG_TAG)?.clone()
            }
            Op::IsVariant => {
                let (ty, _) = self.register(base, b)?.as_variant().ok_or(WRONG_TAG)?;
                Value::bool(usize::try_from(ty.index()) == Ok(c))
            }
            Op::JumpVariant => return self.jump_variant(base, i),
            _ => return self.no_match(base, a),
        };
        *self.register_mut(base, a)? = value;
        Ok(())
    }

    pub(super) fn await_variant(&self, result: Option<Value>) -> Result<Value, Fault> {
        let owner = self
            .program
            .enums
            .iter()
            .find(|owner| owner.name == "Await")
            .ok_or(INTERNAL)?;
        let first = usize::try_from(owner.first_variant).map_err(|_| INTERNAL)?;
        let count = usize::try_from(owner.variant_count).map_err(|_| INTERNAL)?;
        let (name, arity) = if result.is_some() {
            ("Done", 1)
        } else {
            ("TimedOut", 0)
        };
        let offset = self
            .program
            .variants
            .get(first..first.saturating_add(count))
            .ok_or(INTERNAL)?
            .iter()
            .position(|variant| variant.name == name && variant.arity == arity)
            .ok_or(INTERNAL)?;
        let variant = self
            .variants
            .get(first.saturating_add(offset))
            .ok_or(INTERNAL)?;
        if let Some(result) = result {
            Value::try_variant(&variant.ty, core::iter::once(result)).map_err(failed)
        } else {
            variant.shared.clone().ok_or(INTERNAL.into())
        }
    }

    pub(super) fn json_node(&mut self, register: usize) -> Result<Value, Fault> {
        let first = self
            .program
            .json_node
            .and_then(|index| self.program.enums.get(index))
            .and_then(|owner| usize::try_from(owner.first_variant).ok());
        let Some(first) = first else {
            self.note = Some("invalid bytecode: the JSON.Node enum is missing".into());
            return Err(INTERNAL.into());
        };
        let node = self
            .state
            .registers
            .get(register)
            .and_then(Value::as_json)
            .ok_or(Fault {
                code: INTERNAL,
                at: At::Zero,
            })?;
        let variant = self
            .variants
            .get(first.saturating_add(node.variant_index()))
            .ok_or(INTERNAL)?;
        if matches!(node, JsonNode::Null) {
            return variant.shared.clone().ok_or(INTERNAL.into());
        }
        let payload = node.try_value().map_err(|_| Code::RuntimeHeapLimit)?;
        Value::try_variant(&variant.ty, core::iter::once(payload)).map_err(failed)
    }

    /// `some(item)` or `none` of the file's `Optional`; a file that has none
    /// is `RUNTIME-INTERNAL` at the span of the call, as in C.
    pub(super) fn optional(&self, item: Option<Value>) -> Result<Value, Fault> {
        let missing = Fault {
            code: INTERNAL,
            at: At::Offset(0),
        };
        let number = self.optional.ok_or(missing)?;
        let (none, some) = (
            self.variants.get(number),
            self.variants.get(number.saturating_add(1)),
        );
        match (item, none.zip(some)) {
            (None, Some((none, _))) => none.shared.clone().ok_or(INTERNAL.into()),
            (Some(value), Some((_, some))) => {
                Value::try_variant(&some.ty, core::iter::once(value)).map_err(failed)
            }
            _ => Err(INTERNAL.into()),
        }
    }

    /// The `n` registers from `first` of this frame.
    fn window(&self, base: usize, first: usize, n: usize) -> Result<&[Value], Fault> {
        let from = base.saturating_add(first);
        self.state
            .registers
            .get(from..from.saturating_add(n))
            .ok_or(WRONG_TAG)
    }

    /// The variant of `R[a]` taken from `b` picks one of the `c` jumps after
    /// this instruction; a variant outside them skips the jumps.
    fn jump_variant(&mut self, base: usize, i: Instr) -> Result<(), Fault> {
        let (ty, _) = self
            .register(base, usize::from(i.a))?
            .as_variant()
            .ok_or(WRONG_TAG)?;
        let table = self.top()?.pc;
        let count = usize::from(i.c);
        let pick = usize::try_from(ty.index())
            .ok()
            .and_then(|v| v.checked_sub(usize::from(i.b)))
            .filter(|k| *k < count);
        let target = match pick {
            None => table.saturating_add(count),
            Some(k) => {
                let function = self.program.functions.get(self.top()?.function);
                let jump = function
                    .and_then(|f| f.instruction(table.saturating_add(k)))
                    .filter(|j| j.op == Op::Jump)
                    .ok_or(INTERNAL)?;
                usize::try_from(jump.bx()).map_err(|_| INTERNAL)?
            }
        };
        self.jump(target)?;
        Ok(())
    }

    /// `RUNTIME-CASE-NO-MATCH` at the instruction's span, worded with the
    /// debug form of the value, as `agc_no_match` does.
    fn no_match(&mut self, base: usize, a: usize) -> Result<(), Fault> {
        let value = self.register(base, a)?;
        let mut sink = Sink {
            text: String::new(),
            full: false,
        };
        sink.write_str("no case arm matches ")
            .map_err(|_| INTERNAL)?;
        if let Err(e) = value.try_debug(&mut sink) {
            return Err(if sink.full || e == DebugError::Heap {
                Code::RuntimeHeapLimit.into()
            } else {
                WRONG_TAG
            });
        }
        self.note = Some(sink.text.into());
        Err(Fault {
            code: Code::RuntimeCaseNoMatch,
            at: At::Offset(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use micro_testkit::Counting;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn loading_an_error_kit_requires_room_for_details() {
        let bytes = include_bytes!("../../../../../fixtures/conformance/error-named.agcb");
        let program = Program::parse(bytes).unwrap();
        let (structs, variants) = tables(&program).unwrap();
        assert!(error_kit(&program, &structs, &variants).unwrap().is_some());

        let baseline = Counting::live();
        let requests = Counting::attempts();
        let kind = Value::try_string("error").unwrap();
        let argument = Value::try_string("argument").unwrap();
        let room = Counting::live().saturating_sub(baseline);
        let string_requests = Counting::attempts().saturating_sub(requests);
        drop((kind, argument));

        let requests = Counting::attempts();
        let kit = Counting::with_limit(room, || error_kit(&program, &structs, &variants));
        assert!(matches!(kit, Err(LoadError::TooMuchMemory)));
        assert_eq!(
            Counting::attempts().saturating_sub(requests),
            string_requests.saturating_add(1)
        );
        assert_eq!(Counting::live(), baseline);
    }
}
