use micro_builtins::{Builtin, link};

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
        ("puts", 0, None),
        ("puts", 2, None),
        ("System.exit", 0, None),
        ("IO.puts", 1, None),
        ("System.args", 0, None),
    ];
    for (key, arity, expected) in rows {
        assert_eq!(link(key, arity), expected, "{key}/{arity}");
    }
}
