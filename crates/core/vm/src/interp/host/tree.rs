use super::{BAD, HEAP, T, Turn, V, Vm};
use alloc::vec::Vec;
use micro_diag::Code;
use micro_ports::{HostNode as Node, HostTree};
use micro_value::{BuildError, List, Map, ObjectError, Value};

static ERROR: T = T::Struct(
    "Error",
    &[
        T::String,
        T::String,
        T::Optional(&T::Int),
        T::Map(&T::String, &T::String),
        T::Optional(&ERROR),
        T::String,
    ],
);

fn compound(ty: T) -> bool {
    matches!(
        ty,
        T::List(_) | T::Map(..) | T::Optional(_) | T::Result(_) | T::Struct(..) | T::Enum(..)
    )
}

fn map_key(key: T) -> Result<(), Code> {
    match key {
        T::Int | T::String | T::Bytes => Ok(()),
        _ => Err(BAD),
    }
}

fn object_error(error: ObjectError) -> Code {
    match error {
        ObjectError::Heap => HEAP,
        ObjectError::Shape => BAD,
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "reserve before growing the work stack"
)]
pub(super) fn push<A>(stack: &mut Vec<A>, item: A) -> Result<(), Code> {
    stack.try_reserve(1).map_err(|_| HEAP)?;
    stack.push(item);
    Ok(())
}

impl Vm<'_> {
    fn host_record(&self, name: &'static str, arity: usize) -> Result<usize, Code> {
        if name == "Error" {
            return self.program.error.ok_or(BAD);
        }
        super::records(&self.program, name, arity).next().ok_or(BAD)
    }

    pub(super) fn to_host(&self, value: &Value, ty: T, turn: &mut Turn) -> Result<V, Code> {
        if !compound(ty) {
            return self.argument(value, ty);
        }
        let mut tree = HostTree::default();
        let mut work = Vec::new();
        push(&mut work, (value, ty))?;
        while let Some((v, ty)) = work.pop() {
            turn.charge(1usize.saturating_add(v.byte_units()));
            let node = match ty {
                T::List(inner) => {
                    let list = v.as_list().ok_or(BAD)?;
                    for index in (0..list.len()).rev() {
                        push(&mut work, (list.get(index).ok_or(BAD)?, *inner))?;
                    }
                    Node::List(list.len())
                }
                T::Map(key, inner) => {
                    map_key(*key)?;
                    let map = v.as_map().ok_or(BAD)?;
                    for entry in map.entries().map_err(|_| HEAP)?.into_iter().rev() {
                        push(&mut work, (entry.value(), *inner))?;
                        push(&mut work, (entry.key(), *key))?;
                    }
                    Node::Map(map.len())
                }
                T::Optional(inner) => {
                    let (variant, items) = v.as_variant().ok_or(BAD)?;
                    let index = usize::try_from(variant.index()).map_err(|_| BAD)?;
                    let first = self.optional.ok_or(BAD)?;
                    match items {
                        [] if index == first => Node::Optional(false),
                        [item] if index == first.saturating_add(1) => {
                            push(&mut work, (item, *inner))?;
                            Node::Optional(true)
                        }
                        _ => return Err(BAD),
                    }
                }
                T::Result(inner) => {
                    let (ok, item) = v.as_result().ok_or(BAD)?;
                    if ok && matches!(inner, T::Void) {
                        if !item.is_void() {
                            return Err(BAD);
                        }
                    } else {
                        push(&mut work, (item, if ok { *inner } else { ERROR }))?;
                    }
                    Node::Result(ok)
                }
                T::Struct(name, fields) => {
                    let (record, items) = v.as_struct().ok_or(BAD)?;
                    let index = usize::try_from(record.index()).map_err(|_| BAD)?;
                    if self.host_record(name, fields.len())? != index {
                        return Err(BAD);
                    }
                    children(&mut work, items, fields)?;
                    Node::Struct(name)
                }
                T::Enum(name, variants) => {
                    let (variant, items) = v.as_variant().ok_or(BAD)?;
                    let index = usize::try_from(variant.index()).map_err(|_| BAD)?;
                    let entry = self.program.variants.get(index).ok_or(BAD)?;
                    let owner = usize::try_from(entry.owner).map_err(|_| BAD)?;
                    if super::enums(&self.program, name, variants.len()).next() != Some(owner) {
                        return Err(BAD);
                    }
                    let (tag, fields) = variants
                        .iter()
                        .find(|(tag, _)| *tag == entry.name)
                        .ok_or(BAD)?;
                    children(&mut work, items, fields)?;
                    Node::Variant(name, tag)
                }
                _ => Node::Scalar(self.argument(v, ty)?),
            };
            tree.try_push(node).map_err(|_| HEAP)?;
        }
        Ok(V::Compound(tree))
    }
}

fn children<'a>(
    work: &mut Vec<(&'a Value, T)>,
    items: &'a [Value],
    fields: &[T],
) -> Result<(), Code> {
    if fields.len() != items.len() {
        return Err(BAD);
    }
    for (item, ty) in items.iter().zip(fields).rev() {
        push(work, (item, *ty))?;
    }
    Ok(())
}

enum Job {
    Read(T),
    Build(Shape, usize),
}

pub(super) enum Shape {
    List,
    Map,
    Optional,
    Result(bool),
    Struct(usize),
    Variant(usize),
}

impl Vm<'_> {
    pub(super) fn host_value(&mut self, value: V, ty: T, turn: &mut Turn) -> Result<Value, Code> {
        if let (V::Message(bytes), T::Message) = (&value, ty) {
            return self.rebuild(bytes, turn);
        }
        let V::Compound(tree) = value else {
            return self.returned(value, ty);
        };
        if !compound(ty) {
            return Err(BAD);
        }
        let mut nodes = tree.into_nodes().into_iter();
        let mut work = Vec::new();
        let mut values = Vec::new();
        push(&mut work, Job::Read(ty))?;
        while let Some(job) = work.pop() {
            match job {
                Job::Build(shape, count) => {
                    let start = values.len().checked_sub(count).ok_or(BAD)?;
                    let value = self.build_host(shape, count, values.drain(start..))?;
                    push(&mut values, value)?;
                }
                Job::Read(ty) => {
                    turn.charge(1);
                    let node = nodes.next().ok_or(BAD)?;
                    match (ty, node) {
                        (T::List(inner), Node::List(n)) if n <= nodes.len() => {
                            push(&mut work, Job::Build(Shape::List, n))?;
                            for _ in 0..n {
                                push(&mut work, Job::Read(*inner))?;
                            }
                        }
                        (T::Map(key, inner), Node::Map(n)) if n <= nodes.len() / 2 => {
                            map_key(*key)?;
                            push(&mut work, Job::Build(Shape::Map, n.saturating_mul(2)))?;
                            for _ in 0..n {
                                push(&mut work, Job::Read(*inner))?;
                                push(&mut work, Job::Read(*key))?;
                            }
                        }
                        (T::Optional(inner), Node::Optional(some)) => {
                            push(&mut work, Job::Build(Shape::Optional, usize::from(some)))?;
                            if some {
                                push(&mut work, Job::Read(*inner))?;
                            }
                        }
                        (T::Result(T::Void), Node::Result(true)) => {
                            let done = Value::try_result(true, Value::void()).map_err(|_| HEAP)?;
                            push(&mut values, done)?;
                        }
                        (T::Result(inner), Node::Result(ok)) => {
                            push(&mut work, Job::Build(Shape::Result(ok), 1))?;
                            push(&mut work, Job::Read(if ok { *inner } else { ERROR }))?;
                        }
                        (T::Struct(name, fields), Node::Struct(actual)) if name == actual => {
                            let index = self.host_record(name, fields.len())?;
                            schedule(&mut work, Shape::Struct(index), fields)?;
                        }
                        (T::Enum(name, variants), Node::Variant(actual, tag)) if name == actual => {
                            let (_, fields) =
                                variants.iter().find(|(t, _)| *t == tag).ok_or(BAD)?;
                            let owner = super::enums(&self.program, name, variants.len())
                                .next()
                                .ok_or(BAD)?;
                            let index = self
                                .program
                                .variants
                                .iter()
                                .position(|v| {
                                    v.name == tag
                                        && usize::try_from(v.arity) == Ok(fields.len())
                                        && usize::try_from(v.owner) == Ok(owner)
                                })
                                .ok_or(BAD)?;
                            schedule(&mut work, Shape::Variant(index), fields)?;
                        }
                        (T::Message, Node::Scalar(V::Message(bytes))) => {
                            let value = self.rebuild(&bytes, turn)?;
                            push(&mut values, value)?;
                        }
                        (_, Node::Scalar(value)) if !matches!(ty, T::Void) => {
                            let value = self.returned(value, ty)?;
                            turn.charge(value.byte_units());
                            push(&mut values, value)?;
                        }
                        _ => return Err(BAD),
                    }
                }
            }
        }
        if nodes.len() != 0 || values.len() != 1 {
            return Err(BAD);
        }
        values.pop().ok_or(BAD)
    }

    pub(super) fn build_host(
        &self,
        shape: Shape,
        count: usize,
        mut items: alloc::vec::Drain<'_, Value>,
    ) -> Result<Value, Code> {
        match shape {
            Shape::List => {
                Value::try_list(List::try_build(count, items).map_err(|_| HEAP)?).map_err(|_| HEAP)
            }
            Shape::Map => {
                let mut map = Map::new();
                while let Some(key) = items.next() {
                    let value = items.next().ok_or(BAD)?;
                    map = map.try_put(key, value).map_err(|e| match e {
                        BuildError::BadKey => BAD,
                        BuildError::Heap => HEAP,
                    })?;
                }
                if map.len() != count / 2 {
                    return Err(BAD);
                }
                Value::try_map(map).map_err(|_| HEAP)
            }
            Shape::Optional => self
                .optional(items.next())
                .map_err(|fault| if fault.code == HEAP { HEAP } else { BAD }),
            Shape::Result(ok) => Value::try_result(ok, items.next().ok_or(BAD)?).map_err(|_| HEAP),
            Shape::Struct(index) => {
                Value::try_struct(self.structs.get(index).ok_or(BAD)?, items).map_err(object_error)
            }
            Shape::Variant(index) => {
                let variant = self.variants.get(index).ok_or(BAD)?;
                match variant.shared() {
                    Some(shared) => Ok(shared.clone()),
                    None => Value::try_variant(&variant.ty, items).map_err(object_error),
                }
            }
        }
    }
}

fn schedule(work: &mut Vec<Job>, shape: Shape, fields: &[T]) -> Result<(), Code> {
    push(work, Job::Build(shape, fields.len()))?;
    for ty in fields.iter().rev() {
        push(work, Job::Read(*ty))?;
    }
    Ok(())
}
