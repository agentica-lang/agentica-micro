use alloc::{string::String, vec::Vec};

use micro_diag::{Code, Diagnostic};
use micro_format::{LoadError, Program};
use micro_ports::{
    HostCall, HostFunction, HostRegistry, HostRelease, HostReturn, HostType as T, HostValue as V,
};
use micro_value::Value;

use super::{Flow, INTERNAL, Turn, Vm};

mod tree;

pub(super) const BAD: Code = Code::RuntimeHost;
pub(super) const HEAP: Code = Code::RuntimeHeapLimit;

pub(super) fn validate(registry: &HostRegistry<'_>) -> Result<(), LoadError> {
    let mut entries = registry.0.iter();
    while let Some(function) = entries.next() {
        let key = function.key;
        let arity = function.params.len();
        let duplicate = entries
            .clone()
            .any(|other| other.key == key && other.params.len() == arity);
        let reserved = u32::try_from(arity).is_ok_and(|n| {
            micro_builtins::link(key, n).is_some() || micro_builtins::outside_profile(key, n)
        });
        if duplicate || reserved {
            return Err(LoadError::HostConflict {
                key: copy_key(key)?,
                arity,
            });
        }
    }
    Ok(())
}

fn records(program: &Program<'_>, name: &'static str, arity: usize) -> impl Iterator<Item = usize> {
    program
        .structs
        .iter()
        .enumerate()
        .filter_map(move |(i, s)| (s.name == name && s.fields.len() == arity).then_some(i))
}

fn enums(program: &Program<'_>, name: &'static str, arity: usize) -> impl Iterator<Item = usize> {
    program.enums.iter().enumerate().filter_map(move |(i, e)| {
        (e.name == name && usize::try_from(e.variant_count) == Ok(arity)).then_some(i)
    })
}

#[allow(
    clippy::disallowed_methods,
    reason = "reserve one slot per distinct nested descriptor"
)]
pub(super) fn check_types(
    program: &Program<'_>,
    function: &HostFunction<'_>,
) -> Result<(), LoadError> {
    let mut types: Vec<&'static T> = Vec::new();
    let result = match function.returns {
        HostReturn::Value(t) | HostReturn::Result(t) => t,
    };
    let mut roots = function
        .params
        .iter()
        .copied()
        .chain(core::iter::once(result));
    let mut index = 0usize;
    while let Some(ty) = roots.next().or_else(|| {
        let next = types.get(index)?;
        index = index.saturating_add(1);
        Some(**next)
    }) {
        let mut visit = |child: &'static T| {
            if !types.iter().any(|&seen| core::ptr::eq(seen, child)) {
                types.try_reserve(1).map_err(|_| LoadError::TooMuchMemory)?;
                types.push(child);
            }
            Ok::<_, LoadError>(())
        };
        match ty {
            T::List(item) | T::Optional(item) | T::Result(item) => visit(item)?,
            T::Map(key, item) => {
                visit(key)?;
                visit(item)?;
            }
            T::Struct(name, fields) => {
                if name != "Error" && records(program, name, fields.len()).nth(1).is_some() {
                    return Err(LoadError::AmbiguousHostType { name });
                }
                fields.iter().try_for_each(visit)?;
            }
            T::Enum(name, variants) => {
                if enums(program, name, variants.len()).nth(1).is_some() {
                    return Err(LoadError::AmbiguousHostType { name });
                }
                variants
                    .iter()
                    .flat_map(|(_, fields)| fields.iter())
                    .try_for_each(visit)?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn copy_key(key: &str) -> Result<String, LoadError> {
    let mut name = String::new();
    name.try_reserve_exact(key.len())
        .map_err(|_| LoadError::TooMuchMemory)?;
    name.push_str(key);
    Ok(name)
}

impl Vm<'_> {
    fn argument(&self, value: &Value, ty: T) -> Result<V, Code> {
        let int = || value.as_int().ok_or(BAD);
        Ok(match ty {
            T::Int => V::Int(int()?),
            T::Int8 => V::Int8(int()?.try_into().map_err(|_| BAD)?),
            T::Int16 => V::Int16(int()?.try_into().map_err(|_| BAD)?),
            T::Int32 => V::Int32(int()?.try_into().map_err(|_| BAD)?),
            T::UInt8 => V::UInt8(int()?.try_into().map_err(|_| BAD)?),
            T::UInt16 => V::UInt16(int()?.try_into().map_err(|_| BAD)?),
            T::UInt32 => V::UInt32(int()?.try_into().map_err(|_| BAD)?),
            T::UInt64 => V::UInt64(value.as_uint64().ok_or(BAD)?),
            T::Float => V::Float(value.as_float().ok_or(BAD)?),
            T::Float32 => V::Float32(value.as_float32().ok_or(BAD)?),
            T::Bool => V::Bool(value.as_bool().ok_or(BAD)?),
            T::String => {
                let text = value.as_str().ok_or(BAD)?;
                let mut copy = String::new();
                copy.try_reserve_exact(text.len()).map_err(|_| HEAP)?;
                copy.push_str(text);
                V::String(copy)
            }
            T::Bytes => {
                let bytes = value.as_bytes().ok_or(BAD)?;
                let mut copy = Vec::new();
                copy.try_reserve_exact(bytes.len()).map_err(|_| HEAP)?;
                copy.extend_from_slice(bytes);
                V::Bytes(copy)
            }
            T::Resource(name) => {
                let key = value.resource_key().ok_or(BAD)?;
                V::Resource(self.resources.lookup(key, name)?)
            }
            _ => return Err(BAD),
        })
    }

    fn returned(&mut self, value: V, ty: T) -> Result<Value, Code> {
        Ok(match (value, ty) {
            (V::Int(n), T::Int) => Value::int(n),
            (V::Int8(n), T::Int8) => Value::int(n.into()),
            (V::Int16(n), T::Int16) => Value::int(n.into()),
            (V::Int32(n), T::Int32) => Value::int(n.into()),
            (V::UInt8(n), T::UInt8) => Value::int(n.into()),
            (V::UInt16(n), T::UInt16) => Value::int(n.into()),
            (V::UInt32(n), T::UInt32) => Value::int(n.into()),
            (V::UInt64(n), T::UInt64) => Value::uint64(n),
            (V::Float(n), T::Float) => Value::float(n),
            (V::Float32(n), T::Float32) => Value::float32(n),
            (V::Bool(b), T::Bool) => Value::bool(b),
            (V::String(text), T::String) => Value::try_owned_string(text).map_err(|_| HEAP)?,
            (V::Bytes(bytes), T::Bytes) => Value::try_owned_bytes(bytes).map_err(|_| HEAP)?,
            (V::Void, T::Void) => Value::void(),
            (V::Resource(id), T::Resource(name)) => self.resources.insert(name, id)?,
            _ => return Err(BAD),
        })
    }

    /// Completes a parked host call. `true` when a task was waiting on
    /// the ticket; the outcome is converted as the callback's own.
    pub fn complete_host(
        &mut self,
        ticket: u64,
        outcome: Result<V, &'static str>,
    ) -> Result<bool, Diagnostic> {
        if self.exit.is_some() {
            return Ok(false);
        }
        self.scheduler
            .complete_hosted(ticket, outcome)
            .map_err(Diagnostic::new)
    }

    /// Resources whose last program copy has gone since the last drain.
    pub fn take_releases(&mut self) -> Vec<HostRelease> {
        self.resources.take_notices()
    }

    /// Tickets of parked host calls cancelled since the last drain.
    pub fn take_cancelled(&mut self) -> Vec<u64> {
        self.resources.take_cancelled()
    }

    #[allow(clippy::disallowed_methods, reason = "one reserved slot per argument")]
    pub(super) fn host_call(
        &mut self,
        function: &HostFunction<'_>,
        start: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Code> {
        let active = self.scheduler.active_key()?;
        let outcome = match self.scheduler.take_host_outcome(active)? {
            Some(outcome) => outcome,
            None => {
                let params = function.params;
                let registers = self
                    .state
                    .registers
                    .get(start..start.saturating_add(params.len()))
                    .ok_or(INTERNAL)?;
                let mut args = Vec::new();
                args.try_reserve_exact(params.len()).map_err(|_| HEAP)?;
                for (value, ty) in registers.iter().zip(params) {
                    turn.charge(value.byte_units());
                    args.push(self.to_host(value, *ty, turn)?);
                }
                let waits = self.scheduler.host_tickets().count();
                self.resources.reserve_call(waits)?;
                match (function.call)(args) {
                    Ok(HostCall::Pending(ticket)) => {
                        if !self.scheduler.park_host(active, ticket)? {
                            self.note = Some("another task is parked on this host ticket".into());
                            return Err(BAD);
                        }
                        return Ok(Flow::Park);
                    }
                    Ok(HostCall::Done(value)) => Ok(value),
                    Err(message) => Err(message),
                }
            }
        };
        let value = match (outcome, function.returns) {
            (Ok(value), HostReturn::Value(ty)) => self.host_value(value, ty, turn)?,
            (Ok(value), HostReturn::Result(ty)) => {
                Value::try_result(true, self.host_value(value, ty, turn)?).map_err(|_| HEAP)?
            }
            (Err(message), HostReturn::Value(ty)) if !matches!(ty, T::Result(_)) => {
                self.note = Some(message.into());
                return Err(BAD);
            }
            (Err(message), _) => {
                let text = Value::try_string(message).map_err(|_| HEAP)?;
                if let Some(kit) = &self.error_kit {
                    kit.builtin_failure("host", text, &self.call_place().map_err(|f| f.code)?)?
                } else {
                    Value::try_result(false, text).map_err(|_| HEAP)?
                }
            }
        };
        *self.register_mut(0, start).map_err(|fault| fault.code)? = value;
        Ok(Flow::Next)
    }
}
