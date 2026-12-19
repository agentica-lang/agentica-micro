use alloc::{string::String, vec::Vec};

use micro_diag::{Code, Diagnostic};
use micro_format::{LoadError, Program};
use micro_ports::{
    HostCall, HostCancel, HostFunction, HostRegistry, HostRelease, HostReturn, HostType as T,
    HostValue as V,
};
use micro_value::Value;

use super::{Flow, INTERNAL, Turn, Vm};

mod message;
mod tree;

pub(super) const BAD: Code = Code::RuntimeHost;
pub(super) const HEAP: Code = Code::RuntimeHeapLimit;

pub(super) fn validate(registry: &HostRegistry<'_>) -> Result<(), LoadError> {
    let mut entries = registry.functions().iter();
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
        if nested_resource(returned_type(function.returns))? {
            return Err(LoadError::HostNestedResource {
                key: copy_key(key)?,
            });
        }
    }
    Ok(())
}

fn returned_type(returns: HostReturn) -> T {
    match returns {
        HostReturn::Value(ty) | HostReturn::Result(ty) => ty,
    }
}

type Seen = Vec<(&'static T, bool)>;

/// Whether a resource sits under a list, map, struct or enum payload of
/// `root`. A return holds at most one resource (bare, or under Optional
/// and Result), so the room reserved before a call covers its release.
fn nested_resource(root: T) -> Result<bool, LoadError> {
    let mut seen = Seen::new();
    if visit_children(root, false, &mut seen)? {
        return Ok(true);
    }
    let mut index = 0usize;
    while let Some(&(ty, nested)) = seen.get(index) {
        index = index.saturating_add(1);
        if visit_children(*ty, nested, &mut seen)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[allow(
    clippy::disallowed_methods,
    reason = "reserve one slot per distinct descriptor and position"
)]
fn visit_children(ty: T, nested: bool, seen: &mut Seen) -> Result<bool, LoadError> {
    let mut visit = |child: &'static T, nested: bool| {
        if !seen
            .iter()
            .any(|&(other, deep)| core::ptr::eq(other, child) && deep == nested)
        {
            seen.try_reserve(1).map_err(|_| LoadError::TooMuchMemory)?;
            seen.push((child, nested));
        }
        Ok::<_, LoadError>(())
    };
    match ty {
        T::Resource(_) => return Ok(nested),
        T::Optional(item) | T::Result(item) => visit(item, nested)?,
        T::List(item) => visit(item, true)?,
        T::Map(key, item) => {
            visit(key, true)?;
            visit(item, true)?;
        }
        T::Struct(_, fields) => fields.iter().try_for_each(|field| visit(field, true))?,
        T::Enum(_, variants) => variants
            .iter()
            .flat_map(|(_, fields)| fields.iter())
            .try_for_each(|field| visit(field, true))?,
        _ => {}
    }
    Ok(false)
}

/// The resource type a return hands over: bare or under Optional and
/// Result, the only places a resource may sit in a return.
fn returned_resource(returns: HostReturn) -> Option<&'static str> {
    let mut ty = returned_type(returns);
    loop {
        match ty {
            T::Resource(name) => return Some(name),
            T::Optional(item) | T::Result(item) => ty = *item,
            _ => return None,
        }
    }
}

/// The first resource id in a returned value. Only the resource in the
/// declared position counts; a malformed value may hold others, which
/// the VM never takes.
fn returned_id(value: &V) -> Option<u64> {
    match value {
        V::Resource(id) => Some(*id),
        V::Compound(tree) => tree.nodes().iter().find_map(|node| match node {
            micro_ports::HostNode::Scalar(V::Resource(id)) => Some(*id),
            _ => None,
        }),
        _ => None,
    }
}

fn records(program: &Program<'_>, name: &'static str, arity: usize) -> impl Iterator<Item = usize> {
    program
        .structs
        .iter()
        .enumerate()
        .filter_map(move |(i, s)| (s.name == name && s.fields.len() == arity).then_some(i))
}

pub(super) fn enums(
    program: &Program<'_>,
    name: &str,
    arity: usize,
) -> impl Iterator<Item = usize> {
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
        HostReturn::Value(T::Result(T::Message)) => T::Message,
        returns => returned_type(returns),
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
            if matches!(child, T::Message) {
                return Err(LoadError::HostNestedMessage {
                    key: copy_key(function.key)?,
                });
            }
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
    /// the ticket; the outcome is converted as the callback's own. A
    /// resource in the outcome enters the table now, so it comes back
    /// as exactly one release whether or not the task reads it. If the
    /// task is cancelled before it reads the outcome, the registry's
    /// `on_cancel` hook gets the outcome back with the ticket. `false`
    /// for an unknown or completed ticket, or once the run has ended.
    /// `RUNTIME-HEAP-LIMIT` when the table cannot take the resource: the
    /// task stays parked and the host keeps it.
    pub fn complete_host(
        &mut self,
        ticket: u64,
        outcome: Result<V, &'static str>,
    ) -> Result<bool, Diagnostic> {
        if self.exit.is_some() {
            return Ok(false);
        }
        let Some((key, resource)) = self.scheduler.host_parked(ticket) else {
            return Ok(false);
        };
        let id = outcome.as_ref().ok().and_then(returned_id);
        let held = match (resource, id) {
            (Some(name), Some(id)) => Some(self.resources.hold(name, id).map_err(Diagnostic::new)?),
            _ => None,
        };
        let outcome = super::task::HostOutcome {
            ticket,
            outcome,
            held,
        };
        self.scheduler
            .complete_hosted(key, outcome)
            .map_err(Diagnostic::new)?;
        Ok(true)
    }

    /// `true` while the host call `ticket` is open: parked, or completed
    /// but not yet read by its task. `false` once the task read it, was
    /// cancelled or the run ended, and for a ticket the VM never saw. A
    /// board drops what it keeps for a ticket once it is closed. Reads
    /// only, never allocates; it walks the tasks.
    pub fn host_open(&self, ticket: u64) -> bool {
        self.scheduler.host_tickets().any(|open| open == ticket)
    }

    /// Resources whose last program copy has gone since the last drain.
    /// When the copy does not fit in the heap the list is empty and the
    /// notices wait for the next call.
    pub fn take_releases(&mut self) -> Vec<HostRelease> {
        self.resources.take_notices()
    }

    #[allow(clippy::disallowed_methods, reason = "one reserved slot per argument")]
    pub(super) fn host_call(
        &mut self,
        function: &HostFunction<'_>,
        start: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Code> {
        let active = self.scheduler.active_key()?;
        let mut held = None;
        let outcome = match self.scheduler.take_host_outcome(active)? {
            Some(stored) => {
                held = stored.held;
                stored.outcome
            }
            None => {
                let params = function.params;
                let mut args = Vec::new();
                args.try_reserve_exact(params.len()).map_err(|_| HEAP)?;
                for (index, ty) in params.iter().enumerate() {
                    let index = start.saturating_add(index);
                    if matches!(ty, T::Message) {
                        let max = self.max_message.map_or(usize::MAX, |max| max(&args));
                        args.push(self.flatten(index, max, turn)?);
                        continue;
                    }
                    let value = self.state.registers.get(index).ok_or(INTERNAL)?;
                    turn.charge(value.byte_units());
                    args.push(self.to_host(value, *ty, turn)?);
                }
                self.resources.reserve_call()?;
                match (function.call)(args) {
                    Ok(HostCall::Pending(_)) if self.on_cancel.is_none() => {
                        self.note =
                            Some("a parked host call needs the registry's on_cancel hook".into());
                        return Err(BAD);
                    }
                    Ok(HostCall::Pending(ticket)) => {
                        let resource = returned_resource(function.returns);
                        if !self.scheduler.park_host(active, ticket, resource)? {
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
        let claim =
            returned_resource(function.returns).zip(outcome.as_ref().ok().and_then(returned_id));
        let inserts = self.resources.inserts();
        let value = self.host_outcome(outcome, function.returns, turn);
        if let (Err(_), Some((name, id))) = (&value, claim)
            && self.resources.inserts() == inserts
        {
            self.resources.release_unclaimed(name, id);
        }
        drop(held);
        *self.register_mut(0, start).map_err(|fault| fault.code)? = value?;
        Ok(Flow::Next)
    }

    fn host_outcome(
        &mut self,
        outcome: Result<V, &'static str>,
        returns: HostReturn,
        turn: &mut Turn,
    ) -> Result<Value, Code> {
        Ok(match (outcome, returns) {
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
        })
    }
}

/// Tells the host that the open call `ticket` is abandoned, with the
/// outcome its task never read.
pub(super) fn report_cancel(
    on_cancel: Option<&dyn Fn(HostCancel)>,
    ticket: u64,
    outcome: Option<Result<V, &'static str>>,
) {
    if let Some(hook) = on_cancel {
        hook(HostCancel { ticket, outcome });
    }
}
