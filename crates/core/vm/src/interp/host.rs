use alloc::{string::String, vec::Vec};

use micro_diag::Code;
use micro_format::LoadError;
use micro_ports::{HostFunction, HostRegistry, HostReturn, HostType as T, HostValue as V};
use micro_value::Value;

use super::{INTERNAL, Turn, Vm};

mod tree;

const BAD: Code = Code::RuntimeHost;
const HEAP: Code = Code::RuntimeHeapLimit;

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

pub(super) fn copy_key(key: &str) -> Result<String, LoadError> {
    let mut name = String::new();
    name.try_reserve_exact(key.len())
        .map_err(|_| LoadError::TooMuchMemory)?;
    name.push_str(key);
    Ok(name)
}

fn argument(value: &Value, ty: T) -> Result<V, Code> {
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
        _ => return Err(BAD),
    })
}

fn returned(value: V, ty: T) -> Result<Value, Code> {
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
        _ => return Err(BAD),
    })
}

impl Vm<'_> {
    #[allow(clippy::disallowed_methods, reason = "one reserved slot per argument")]
    pub(super) fn host_call(
        &mut self,
        function: &HostFunction<'_>,
        start: usize,
        turn: &mut Turn,
    ) -> Result<Value, Code> {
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
        match ((function.call)(args), function.returns) {
            (Ok(value), HostReturn::Value(ty)) => self.host_value(value, ty, turn),
            (Ok(value), HostReturn::Result(ty)) => {
                Value::try_result(true, self.host_value(value, ty, turn)?).map_err(|_| HEAP)
            }
            (Err(message), HostReturn::Value(ty)) if !matches!(ty, T::Result(_)) => {
                self.note = Some(message.into());
                Err(BAD)
            }
            (Err(message), _) => {
                let text = Value::try_string(message).map_err(|_| HEAP)?;
                if let Some(kit) = &self.error_kit {
                    kit.builtin_failure(
                        "host",
                        text,
                        &self.call_place().map_err(|fault| fault.code)?,
                    )
                } else {
                    Value::try_result(false, text).map_err(|_| HEAP)
                }
            }
        }
    }
}
