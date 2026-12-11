#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
use micro_builtins::{Builtin, Int, Lst, Nat, Task, Time, link};

#[test]
fn a_pair_links_by_key_and_arity() {
    let rows = [
        ("puts", 1, Some(Builtin::Puts)),
        ("IO.print", 1, Some(Builtin::Print)),
        ("IO.warn", 1, Some(Builtin::Warn)),
        ("IO.inspect", 1, Some(Builtin::Inspect)),
        ("IO.flush", 0, Some(Builtin::Flush)),
        ("System.program_name", 0, Some(Builtin::ProgramName)),
        ("System.exit", 1, Some(Builtin::Exit)),
        ("System.args", 0, Some(Builtin::Args)),
        ("Value.equal", 2, Some(Builtin::ValueEqual)),
        ("Int.abs", 1, Some(Builtin::Int(Int::Abs))),
        ("Int.clamp", 3, Some(Builtin::Int(Int::Clamp))),
        (
            "Int.shift_right_unsigned",
            2,
            Some(Builtin::Int(Int::ShiftRightUnsigned)),
        ),
        ("Int.abs", 2, None),
        ("Int.times", 2, Some(Builtin::Native(Nat::Times))),
        ("List.map", 2, Some(Builtin::Native(Nat::Map))),
        ("List.map", 3, None),
        ("Int.upto", 3, Some(Builtin::Native(Nat::Upto))),
        ("Int.upto", 2, None),
        ("List.reduce", 3, Some(Builtin::Native(Nat::Reduce))),
        ("List.reduce", 2, None),
        ("List.sort", 1, Some(Builtin::List(Lst::Sort))),
        ("List.sort", 2, None),
        ("List.sort_by", 2, Some(Builtin::Native(Nat::SortBy))),
        ("Range.each", 2, Some(Builtin::Native(Nat::RangeEach))),
        ("Int.wrapping_add", 2, None),
        ("puts", 0, None),
        ("puts", 2, None),
        ("System.exit", 0, None),
        ("IO.puts", 1, None),
        ("System.args", 1, None),
        ("Value.equal", 1, None),
        ("Task.sleep", 1, Some(Builtin::Task(Task::Sleep))),
        ("Task.sleep", 0, None),
        ("Time.now_ms", 0, Some(Builtin::Time(Time::NowMs))),
        (
            "Time.monotonic_ms",
            0,
            Some(Builtin::Time(Time::MonotonicMs)),
        ),
        (
            "Time.monotonic_ns",
            0,
            Some(Builtin::Time(Time::MonotonicNs)),
        ),
        ("Time.now_ms", 1, None),
    ];
    for (key, arity, expected) in rows {
        assert_eq!(link(key, arity), expected, "{key}/{arity}");
    }
}
