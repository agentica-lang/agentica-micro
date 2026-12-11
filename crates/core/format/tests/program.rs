#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::{file, macros, u32_le};
use micro_format::{Constant, Limit, LoadError, Program, Table};
use micro_testkit::{Case, check_cases, hex_cases};

/// What a row of a folder shows of the program it loads: the sections that the
/// folder is about.
type Show = fn(&Program) -> String;

fn run(case: &Case, show: Show) -> String {
    match Program::parse(&case.bytes) {
        Ok(program) => format!("ok {}", show(&program)).trim_end().to_string(),
        Err(e) => match e.reason() {
            Some(reason) => format!("err {} {reason}", e.code()),
            None => format!("err {}", e.code()),
        },
    }
}

fn show_header(_: &Program) -> String {
    String::new()
}

fn show_sources(p: &Program) -> String {
    let list: Vec<_> = p.sources.iter().map(|s| (s.name, s.text)).collect();
    format!("sources={list:?}")
}

fn show_spans(p: &Program) -> String {
    let list: Vec<_> = p
        .spans
        .iter()
        .map(|s| {
            (
                s.source,
                s.start_line,
                s.start_column,
                s.end_line,
                s.end_column,
            )
        })
        .collect();
    format!("spans={list:?}")
}

fn show_constants(p: &Program) -> String {
    format!("constants={:?}", p.constants)
}

fn show_structs(p: &Program) -> String {
    let list: Vec<_> = p.structs.iter().map(|s| (s.name, &s.fields)).collect();
    format!("structs={list:?}")
}

fn show_types(p: &Program) -> String {
    format!("types={:?}", p.types)
}

fn show_enums(p: &Program) -> String {
    let enums: Vec<_> = p
        .enums
        .iter()
        .map(|e| (e.name, e.first_variant, e.variant_count))
        .collect();
    let variants: Vec<_> = p
        .variants
        .iter()
        .map(|v| (v.name, v.owner, v.arity))
        .collect();
    format!("enums={enums:?} variants={variants:?}")
}

fn show_updates(p: &Program) -> String {
    let list: Vec<_> = p
        .updates
        .iter()
        .map(|u| (u.struct_index, &u.fields))
        .collect();
    format!("updates={list:?}")
}

fn show_globals(p: &Program) -> String {
    format!("globals={}", p.globals)
}

fn show_builtins(p: &Program) -> String {
    let list: Vec<_> = p.builtins.iter().map(|b| (b.key, b.arity)).collect();
    format!("builtins={list:?}")
}

fn show_functions(p: &Program) -> String {
    let list: Vec<_> = p
        .functions
        .iter()
        .map(|f| {
            (
                f.name,
                f.params,
                f.captures,
                f.registers,
                f.prelude,
                f.instruction_count(),
            )
        })
        .collect();
    format!("functions={list:?} entry={}", p.entry)
}

fn show_optional(p: &Program) -> String {
    format!(
        "types={} enums={} structs={}",
        p.types.len(),
        p.enums.len(),
        p.structs.len()
    )
}

/// A test for each folder of `fixtures/format/`, with what its rows show.
macro_rules! folder_tests {
    ($($folder:ident => $show:ident),* $(,)?) => {
        $(
            #[test]
            fn $folder() {
                check_cases(&hex_cases(concat!("format/", stringify!($folder)), &macros()), |c| {
                    run(c, $show)
                });
            }
        )*
        /// The names of the folders, for the sweeps.
        const FOLDERS: &[&str] = &[$(stringify!($folder)),*];
    };
}

folder_tests! {
    header => show_header,
    sources => show_sources,
    spans => show_spans,
    constants => show_constants,
    structs => show_structs,
    types => show_types,
    enums => show_enums,
    updates => show_updates,
    globals => show_globals,
    builtins => show_builtins,
    functions => show_functions,
    instructions => show_functions,
    optional => show_optional,
}

/// The valid files of the rows, to cut and to damage, with their folder.
fn valid_files() -> Vec<(&'static str, Case)> {
    let macros = macros();
    let files: Vec<_> = FOLDERS
        .iter()
        .flat_map(|&folder| {
            hex_cases(&format!("format/{folder}"), &macros)
                .into_iter()
                .map(move |case| (folder, case))
        })
        .filter(|(_, c)| c.expect.starts_with("ok"))
        .collect();
    assert!(files.len() > 40, "the rows have valid files to sweep");
    files
}

/// Where a cut of a valid file is a valid file too: the optional last sections
/// may end it at their borders. Every border is the end of a line of the row,
/// so those are the cuts that may load.
fn line_ends(folder: &str, name: &str) -> Vec<usize> {
    let path = format!(
        "{}/../../../fixtures/format/{folder}/{name}.hex",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let macros = macros();
    (1..=lines.len())
        .map(|n| {
            let head = lines.iter().take(n).copied().collect::<Vec<_>>().join("\n");
            micro_testkit::hex::parse(&head, &macros).unwrap().len()
        })
        .collect()
}

fn code_of(bytes: &[u8]) -> Option<&'static str> {
    Program::parse(bytes).err().map(|e| e.code().as_str())
}

#[test]
fn a_file_cut_at_any_byte_is_refused_except_at_the_border_of_an_optional_section() {
    for (folder, case) in valid_files() {
        let borders = if folder == "optional" {
            line_ends(folder, &case.name)
        } else {
            Vec::new()
        };
        for cut in 0..case.bytes.len() {
            let result = Program::parse(&case.bytes[..cut]);
            let at_border = borders.contains(&cut);
            match result {
                Ok(_) => assert!(at_border, "{} cut at {cut} loads", case.name),
                Err(e) => assert!(
                    e.code().as_str().starts_with("LOAD-"),
                    "{} cut at {cut}: {e:?}",
                    case.name
                ),
            }
        }
    }
}

#[test]
fn a_damaged_byte_gives_ok_or_a_load_code_and_never_a_panic() {
    for (_, case) in valid_files() {
        for at in 0..case.bytes.len() {
            for mask in [0x01, 0x80, 0xff] {
                let mut bytes = case.bytes.clone();
                bytes[at] ^= mask;
                if let Some(code) = code_of(&bytes) {
                    assert!(code.starts_with("LOAD-"), "{} byte {at}: {code}", case.name);
                }
            }
        }
    }
}

#[test]
fn a_float_constant_keeps_its_exact_bits() {
    let case = hex_cases("format/constants", &macros())
        .into_iter()
        .find(|c| c.name == "ok-float-nan")
        .unwrap();
    let program = Program::parse(&case.bytes).unwrap();
    assert!(matches!(&program.constants[..], [Constant::Float(f)] if f.to_bits() == 0x7ff8 << 48));
}

#[test]
fn the_error_carries_the_table_that_failed() {
    let case = hex_cases("format/spans", &macros())
        .into_iter()
        .find(|c| c.name == "count-max")
        .unwrap();
    assert_eq!(
        Program::parse(&case.bytes).err(),
        Some(LoadError::CountExceedsFile { table: Table::Span })
    );
}

// Limits that a row cannot hold: the counts are in the thousands.

fn with_structs(structs: &[u8]) -> Vec<u8> {
    file(&[0; 4], structs, &[0; 8], &[0; 4])
}

fn with_types(count: usize, types: &[u8]) -> Vec<u8> {
    let table = [&u32_le(count)[..], types, &[0; 4]].concat();
    file(&[0; 4], &[0; 4], &table, &[0; 4])
}

#[test]
fn a_struct_has_at_most_65535_fields() {
    let struct_with = |fields: usize| {
        let names = vec![0u8; fields * 4];
        [&u32_le(1)[..], &u32_le(0), &u32_le(fields), &names].concat()
    };
    assert!(Program::parse(&with_structs(&struct_with(65_535))).is_ok());
    assert_eq!(
        Program::parse(&with_structs(&struct_with(65_536))).err(),
        Some(LoadError::TooMany {
            what: Limit::Fields
        })
    );
}

#[test]
fn a_file_has_at_most_65535_types() {
    assert!(Program::parse(&with_types(65_535, &vec![0; 65_535])).is_ok());
    assert_eq!(
        Program::parse(&with_types(65_536, &vec![0; 65_536])).err(),
        Some(LoadError::TooMany { what: Limit::Types })
    );
}

#[test]
fn types_nest_at_most_1024_deep() {
    // Type 0 is an Int; type k is a List of type k - 1, so its depth is k.
    let chain = |count: usize| {
        let lists: Vec<u8> = (1..count)
            .flat_map(|k| [&[4u8][..], &u32_le(k - 1)].concat())
            .collect();
        with_types(count, &[&[0u8][..], &lists].concat())
    };
    assert!(Program::parse(&chain(1025)).is_ok());
    assert_eq!(
        Program::parse(&chain(1026)).err(),
        Some(LoadError::TypeDepth)
    );
}

/// Every program the front end compiles carries the builtin `Error` record,
/// found by its name, its six fields and their types; a struct that only has
/// the name is not it.
#[test]
fn the_error_record_is_the_struct_of_that_name_with_its_fields() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures");
    let bytes = std::fs::read(root.join("conformance/error-named.agcb")).unwrap();
    let program = Program::parse(&bytes).unwrap();
    let at = program.error.unwrap();
    assert_eq!(program.structs[at].name, "Error");
    assert!(program.optional.is_some());

    let bytes = std::fs::read(root.join("conformance/struct-members.agcb")).unwrap();
    let program = Program::parse(&bytes).unwrap();
    let at = program.error.unwrap();
    assert_eq!(program.structs[at].fields.len(), 6);

    let rows = hex_cases("format/structs", &macros());
    for case in rows.iter().filter(|c| c.expect.starts_with("ok")) {
        assert_eq!(Program::parse(&case.bytes).unwrap().error, None);
    }
}

/// A struct named `Error` with the six field names but a wrong type for one
/// field is not the builtin record: `cause` takes the type of `code`, and the
/// other way round.
#[test]
fn a_struct_named_error_with_a_wrong_field_type_is_not_the_record() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures");
    let bytes = std::fs::read(root.join("conformance/error-named.agcb")).unwrap();
    let original = Program::parse(&bytes).unwrap();
    assert!(original.error.is_some());
    let shape = |p: &Program| format!("{:?}", p.structs);
    let needle = [&5_u32.to_le_bytes()[..], b"Error"].concat();
    for (to, from) in [(16, 8), (8, 16)] {
        let wrong: Vec<Vec<u8>> = (0..bytes.len() - needle.len())
            .filter(|&i| bytes[i..i + needle.len()] == needle[..])
            .filter_map(|i| {
                let types = i + needle.len();
                let mut patched = bytes.clone();
                for k in 0..4 {
                    patched[types + to + k] = bytes[types + from + k];
                }
                Program::parse(&patched)
                    .is_ok_and(|p| p.error.is_none() && shape(&p) == shape(&original))
                    .then_some(patched)
            })
            .collect();
        assert_eq!(wrong.len(), 1, "{to}");
    }
}
