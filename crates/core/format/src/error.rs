use core::fmt;

use micro_diag::Code;

/// A small enum of the causes of one code, with the text that tests and
/// messages show.
macro_rules! reasons {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $text:literal,)* }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant,)*
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)*
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

reasons! {
    /// The table whose count is more than the file can hold.
    Table {
        Constant = "constant",
        Source = "source",
        Span = "span",
        Struct = "struct",
        Field = "field",
        Type = "type",
        DecodableStruct = "decodable struct",
        FieldType = "field type",
        Enum = "enum",
        Variant = "variant",
        StructUpdate = "struct update",
        UpdatedField = "updated field",
        Builtin = "builtin",
        Function = "function",
        Instruction = "instruction",
        DecodableEnum = "decodable enum",
        PayloadType = "payload type",
        StructInstance = "struct instance",
        FieldDefault = "field default",
    }
}

reasons! {
    /// What a count is above.
    Limit {
        Fields = "fields",
        Types = "types",
        Globals = "globals",
        Variants = "variants",
        Arity = "arity",
    }
}

reasons! {
    /// What an index names.
    IndexKind {
        Struct = "struct",
        Enum = "enum",
        Type = "type",
        Span = "span",
        Entry = "entry",
        Field = "field",
        Constant = "constant",
        Instance = "instance",
    }
}

reasons! {
    /// What a type needs and the file lacks.
    Needs {
        StructRecord = "struct record",
        JsonFieldEnum = "JSON.Field enum",
        OptionalEnum = "Optional enum",
        EnumRecord = "enum record",
    }
}

reasons! {
    /// Records that must come in increasing order.
    RecordKind {
        DecodableStructs = "decodable structs",
        DecodableEnums = "decodable enums",
        FieldDefaults = "field defaults",
    }
}

reasons! {
    /// Why a builtin enum is refused.
    BuiltinFault {
        JsonFieldShape = "JSON.Field shape",
        JsonFieldTwice = "JSON.Field twice",
        JsonNodeShape = "JSON.Node shape",
        JsonNodeTwice = "JSON.Node twice",
        OptionalTwice = "Optional twice",
    }
}

reasons! {
    /// What is wrong with a function record.
    FunctionFault {
        NoFunctions = "none",
        PreludeFlag = "prelude flag",
        Registers = "registers",
        Empty = "empty",
    }
}

reasons! {
    /// Why the entry function is refused.
    EntryFault {
        Parameters = "parameters",
        Captures = "captures",
    }
}

reasons! {
    /// An optional section that has a count of 0 and nothing after it.
    EmptySection {
        DecodableEnums = "decodable enums",
        StructInstances = "struct instances",
        FieldDefaults = "field defaults",
    }
}

reasons! {
    /// What is wrong with a field default.
    DefaultFault {
        Number = "number",
        Variant = "variant",
        Kind = "kind",
        Type = "type",
        Unbuildable = "struct JSON.decode cannot build",
    }
}

reasons! {
    /// What is wrong with an instruction or a function.
    InstructionFault {
        Opcode = "opcode",
        Register = "register",
        Index = "index",
        Span = "span",
        Jump = "jump",
        Operand = "operand",
        Structure = "structure",
        GlobalSet = "global set",
        PreludeOnly = "prelude only",
        EntryCall = "entry call",
    }
}

reasons! {
    /// What is wrong with a struct update.
    UpdateFault {
        Count = "count",
        Field = "field",
        Order = "order",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Truncated,
    BadMagic,
    BadUtf8,
    FormatVersion {
        found: u32,
    },
    AgenticaVersion,
    AmbiguousHostType {
        name: &'static str,
    },
    HostConflict {
        key: alloc::string::String,
        arity: usize,
    },
    /// A host function has a message type inside another type.
    HostNestedMessage {
        key: alloc::string::String,
    },
    /// A host function returns a resource inside a list, map, struct
    /// or enum payload.
    HostNestedResource {
        key: alloc::string::String,
    },
    UnknownBuiltin {
        key: alloc::string::String,
        arity: u32,
    },
    FileTooLarge,
    TooMuchMemory,
    /// A table claims more entries than the bytes left can hold.
    CountExceedsFile {
        table: Table,
    },
    NoSpans,
    SpanSource,
    SpanPosition,
    SpanOrder,
    ConstantKind {
        kind: u8,
    },
    UnsupportedUint64,
    UnsupportedFloat32,
    /// A count above what a `u16` operand can hold, or the like.
    TooMany {
        what: Limit,
    },
    IndexOutOfRange {
        what: IndexKind,
    },
    TypeKind {
        kind: u8,
    },
    /// An element type that is not an earlier type.
    TypeElement,
    TypeDepth,
    /// A type that needs a record or an enum the file does not have.
    TypeNeeds {
        what: Needs,
    },
    RecordOrder {
        what: RecordKind,
    },
    DuplicateJsonName,
    /// A List or Map JSON target must have exactly one field.
    JsonRoot,
    BuiltinEnum {
        what: BuiltinFault,
    },
    UpdateFields {
        what: UpdateFault,
    },
    Function {
        what: FunctionFault,
    },
    Entry {
        what: EntryFault,
    },
    EmptySection {
        what: EmptySection,
    },
    FieldDefault {
        what: DefaultFault,
    },
    /// Bytes after the last section: fewer than 4, or the three optional
    /// sections already read.
    TrailingBytes,
    /// A bad operand, jump, span or function shape; `what` says which.
    Instruction {
        what: InstructionFault,
    },
    /// `TRY_STEP`, for the Lazy methods.
    UnsupportedLazy,
}

impl LoadError {
    /// The stable code. Tests assert it, never the message.
    pub fn code(&self) -> Code {
        match self {
            Self::Truncated => Code::LoadTruncated,
            Self::BadMagic => Code::LoadBadMagic,
            Self::BadUtf8 => Code::LoadBadUtf8,
            Self::FormatVersion { .. } => Code::LoadFormatVersion,
            Self::AgenticaVersion => Code::LoadAgenticaVersion,
            Self::AmbiguousHostType { .. } => Code::LoadAmbiguousHostType,
            Self::HostConflict { .. } => Code::LoadHostConflict,
            Self::HostNestedMessage { .. } => Code::LoadHostNestedMessage,
            Self::HostNestedResource { .. } => Code::LoadHostNestedResource,
            Self::UnknownBuiltin { .. } => Code::LoadUnknownBuiltin,
            Self::FileTooLarge => Code::LoadFileTooLarge,
            Self::TooMuchMemory => Code::LoadTooMuchMemory,
            Self::CountExceedsFile { .. } => Code::LoadCountExceedsFile,
            Self::NoSpans => Code::LoadNoSpans,
            Self::SpanSource => Code::LoadSpanSource,
            Self::SpanPosition => Code::LoadSpanPosition,
            Self::SpanOrder => Code::LoadSpanOrder,
            Self::ConstantKind { .. } => Code::LoadConstantKind,
            Self::UnsupportedUint64 => Code::LoadUnsupportedUint64,
            Self::UnsupportedFloat32 => Code::LoadUnsupportedFloat32,
            Self::TooMany { .. } => Code::LoadTooMany,
            Self::IndexOutOfRange { .. } => Code::LoadIndexOutOfRange,
            Self::TypeKind { .. } => Code::LoadTypeKind,
            Self::TypeElement => Code::LoadTypeElement,
            Self::TypeDepth => Code::LoadTypeDepth,
            Self::TypeNeeds { .. } => Code::LoadTypeNeeds,
            Self::RecordOrder { .. } => Code::LoadRecordOrder,
            Self::DuplicateJsonName => Code::LoadDuplicateJsonName,
            Self::JsonRoot => Code::LoadJsonRoot,
            Self::BuiltinEnum { .. } => Code::LoadBuiltinEnum,
            Self::UpdateFields { .. } => Code::LoadUpdateFields,
            Self::Function { .. } => Code::LoadFunction,
            Self::Entry { .. } => Code::LoadEntry,
            Self::EmptySection { .. } => Code::LoadEmptySection,
            Self::FieldDefault { .. } => Code::LoadFieldDefault,
            Self::TrailingBytes => Code::LoadTrailingBytes,
            Self::Instruction { .. } => Code::LoadInstruction,
            Self::UnsupportedLazy => Code::LoadUnsupportedLazy,
        }
    }

    /// What the code covers, for the errors that have several causes: the
    /// table, the limit or the rule. Tests of the rows assert it with the code.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::CountExceedsFile { table } => Some(table.as_str()),
            Self::TooMany { what } => Some(what.as_str()),
            Self::IndexOutOfRange { what } => Some(what.as_str()),
            Self::TypeNeeds { what } => Some(what.as_str()),
            Self::RecordOrder { what } => Some(what.as_str()),
            Self::BuiltinEnum { what } => Some(what.as_str()),
            Self::UpdateFields { what } => Some(what.as_str()),
            Self::Function { what } => Some(what.as_str()),
            Self::Entry { what } => Some(what.as_str()),
            Self::EmptySection { what } => Some(what.as_str()),
            Self::FieldDefault { what } => Some(what.as_str()),
            Self::Instruction { what } => Some(what.as_str()),
            _ => None,
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the file ends before a field does"),
            Self::BadMagic => f.write_str("not an .agcb file (the first four bytes are not AGCB)"),
            Self::BadUtf8 => f.write_str("a string of the file is not valid UTF-8"),
            Self::FormatVersion { found } => write!(
                f,
                "format version {found} is not supported; this VM reads {}",
                crate::version::FORMAT_VERSION
            ),
            Self::AmbiguousHostType { name } => write!(f, "ambiguous host type: {name}"),
            Self::HostConflict { key, arity } => {
                write!(f, "conflicting host registration: {key}/{arity}")
            }
            Self::HostNestedMessage { key } => {
                write!(f, "host function has a nested message: {key}")
            }
            Self::HostNestedResource { key } => {
                write!(f, "host function returns a nested resource: {key}")
            }
            Self::UnknownBuiltin { key, arity } => write!(f, "unknown builtin: {key}/{arity}"),
            Self::AgenticaVersion => f.write_str("built for another Agentica version"),
            Self::FileTooLarge => f.write_str("the file is larger than 256 MiB"),
            Self::TooMuchMemory => f.write_str("the file needs too much memory to load"),
            Self::CountExceedsFile { table } => {
                write!(f, "the {table} count is more than the file can hold")
            }
            Self::NoSpans => f.write_str("the file has no span; span 0 is the program span"),
            Self::SpanSource => f.write_str("a span names a source that does not exist"),
            Self::SpanPosition => f.write_str("a span line or column is outside its source"),
            Self::SpanOrder => f.write_str("a span starts after it ends"),
            Self::ConstantKind { kind } => write!(f, "constant kind {kind} is not known"),
            Self::UnsupportedUint64 => f.write_str("UInt64 is not supported by this VM"),
            Self::UnsupportedFloat32 => f.write_str("Float32 is not supported by this VM"),
            Self::TooMany { what } => write!(f, "too many {what}"),
            Self::IndexOutOfRange { what } => write!(f, "a {what} index is out of range"),
            Self::TypeKind { kind } => write!(f, "type kind {kind} is not known"),
            Self::TypeElement => f.write_str("an element type is not an earlier type"),
            Self::TypeDepth => f.write_str("types nest too deep"),
            Self::TypeNeeds { what } => write!(f, "a type needs a {what} that the file lacks"),
            Self::RecordOrder { what } => write!(f, "{what} are not in increasing order"),
            Self::DuplicateJsonName => f.write_str("two decodable types share a linked name"),
            Self::JsonRoot => f.write_str("a List or Map JSON target needs exactly one field"),
            Self::BuiltinEnum { what } => write!(f, "bad builtin enum: {what}"),
            Self::UpdateFields { what } => write!(f, "bad struct update: {what}"),
            Self::Function { what } => write!(f, "bad function: {what}"),
            Self::Entry { what } => write!(f, "the entry function has {what}"),
            Self::EmptySection { what } => write!(f, "the {what} section is empty"),
            Self::FieldDefault { what } => write!(f, "bad field default: {what}"),
            Self::TrailingBytes => f.write_str("the file has bytes after its last section"),
            Self::Instruction { what } => write!(f, "bad instruction: {what}"),
            Self::UnsupportedLazy => f.write_str("Lazy (TRY_STEP) is not supported by this VM"),
        }
    }
}

impl core::error::Error for LoadError {}
