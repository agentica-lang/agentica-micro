use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str =
    "usage: agentica-micro run [--max-steps N] [--max-heap SIZE] [--json] -- FILE.agcb [ARGS]";

#[cfg(target_pointer_width = "64")]
const BAD_HEAP: &str =
    "--max-heap needs a size in bytes, such as 268435456 or 256M (K, M or G), up to 1024G";
#[cfg(not(target_pointer_width = "64"))]
const BAD_HEAP: &str =
    "--max-heap needs a size in bytes, such as 268435456 or 256M (K, M or G), up to 4294967295";

/// Digits only; zero is refused and a value past `i64::MAX` is as large as it.
fn parse_max_steps(value: &str) -> Result<u64, &'static str> {
    const BAD: &str = "--max-steps needs a positive integer";
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD);
    }
    match value.parse::<u64>() {
        Ok(0) => Err(BAD),
        Ok(n) => Ok(n.min(i64::MAX.unsigned_abs())),
        Err(_) => Ok(i64::MAX.unsigned_abs()),
    }
}

fn parse_max_heap(value: &str) -> Option<NonZeroUsize> {
    let (digits, scale) = match value.as_bytes().last()? {
        b'k' | b'K' => (&value[..value.len() - 1], 1 << 10),
        b'm' | b'M' => (&value[..value.len() - 1], 1 << 20),
        b'g' | b'G' => (&value[..value.len() - 1], 1 << 30),
        _ => (value, 1),
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let bytes = digits.parse::<u64>().ok()?.checked_mul(scale)?;
    if !(1..=1 << 40).contains(&bytes) {
        return None;
    }
    NonZeroUsize::new(usize::try_from(bytes).ok()?)
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Native(String),
    Heap(String),
}

impl From<&str> for ParseError {
    fn from(message: &str) -> Self {
        Self::Native(message.to_string())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub file: PathBuf,
    pub args: Vec<String>,
    pub json: bool,
    pub max_steps: Option<u64>,
    pub max_heap: Option<NonZeroUsize>,
}

pub fn parse(args: &[OsString]) -> Result<Options, ParseError> {
    let mut args = args.iter();
    if args.next().and_then(|a| a.to_str()) != Some("run") {
        return Err(USAGE.into());
    }
    let (mut json, mut max_steps, mut max_heap) = (false, None, None);
    let mut file = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--") => {
                file = args.next();
                break;
            }
            Some("--json") if !json => json = true,
            Some("--max-steps") if max_steps.is_none() => {
                let value = args.next().and_then(|v| v.to_str());
                max_steps = Some(parse_max_steps(
                    value.ok_or("--max-steps needs a positive integer")?,
                )?);
            }
            Some("--max-heap") => {
                if max_heap.is_some() {
                    return Err(ParseError::Heap(
                        "the --max-heap option can only be specified once".into(),
                    ));
                }
                let bytes = args
                    .next()
                    .and_then(|v| v.to_str())
                    .and_then(parse_max_heap)
                    .ok_or_else(|| ParseError::Heap(BAD_HEAP.into()))?;
                max_heap = Some(bytes);
            }
            Some(option @ ("--json" | "--max-steps")) => {
                return Err(ParseError::Native(format!("{option} is repeated")));
            }
            Some(option) if option.starts_with("--max-heap=") => {
                return Err(ParseError::Heap(format!("unknown option {option}")));
            }
            Some(option) if option.starts_with('-') => {
                return Err(ParseError::Native(format!("unknown option {option}")));
            }
            _ => {
                file = Some(arg);
                break;
            }
        }
    }
    let file = file.map(PathBuf::from).ok_or(USAGE)?;
    let args = args.map(|a| decode(a)).collect();
    Ok(Options {
        file,
        args,
        json,
        max_steps,
        max_heap,
    })
}

/// An argument as a String. Bytes that are not UTF-8 become `?`, one for each
/// bad sequence, as `agc_launch_args` of the C VM does.
#[cfg(unix)]
fn decode(arg: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;

    let mut text = String::new();
    for chunk in arg.as_bytes().utf8_chunks() {
        text.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            text.push('?');
        }
    }
    text
}

/// Elsewhere a valid argument is kept as it is, and bad text becomes `?`.
#[cfg(not(unix))]
fn decode(arg: &OsStr) -> String {
    arg.to_str().map_or_else(
        || arg.to_string_lossy().replace('\u{fffd}', "?"),
        str::to_string,
    )
}

pub fn run_cli(run: impl FnOnce(Options, Vec<u8>) -> Result<i32, String>) -> ExitCode {
    let options = {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        if matches!(args.as_slice(), [flag] if flag == "--version") {
            return match writeln!(
                io::stdout().lock(),
                "agentica-micro {}",
                env!("CARGO_PKG_VERSION")
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(1),
            };
        }
        parse(&args)
    };
    let result = options
        .map_err(|error| match error {
            ParseError::Native(message) => format!("agentica-micro run: {message}"),
            ParseError::Heap(message) => format!("agentica run: {message}"),
        })
        .and_then(|options| {
            let bytes = fs::read(&options.file).map_err(|e| {
                format!(
                    "agentica-micro run: cannot read {}: {e}",
                    options.file.display()
                )
            })?;
            run(options, bytes).map_err(|e| format!("agentica-micro run: {e}"))
        });
    match result {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(message) => {
            let _ = writeln!(io::stderr().lock(), "{message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parse_accepts_valid_cli_forms() {
        assert_eq!(
            parse(&os_args(&["run", "--", "prog.agcb"])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec![],
                json: false,
                max_steps: None,
                max_heap: None,
            })
        );
        assert_eq!(
            parse(&os_args(&[
                "run",
                "--max-steps",
                "100",
                "--max-heap",
                "256M",
                "--json",
                "--",
                "prog.agcb",
                "a",
                "--json"
            ])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec!["a".into(), "--json".into()],
                json: true,
                max_steps: Some(100),
                max_heap: NonZeroUsize::new(256 << 20),
            })
        );
        assert_eq!(
            parse(&os_args(&["run", "prog.agcb", "arg1"])),
            Ok(Options {
                file: PathBuf::from("prog.agcb"),
                args: vec!["arg1".into()],
                json: false,
                max_steps: None,
                max_heap: None,
            })
        );
    }

    #[test]
    fn parse_rejects_invalid_cli_forms() {
        assert!(matches!(parse(&os_args(&[])), Err(ParseError::Native(_))));
        assert!(matches!(
            parse(&os_args(&["run"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["check", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--fast", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--json", "--json", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-steps", "0", "--", "a.agcb"])),
            Err(ParseError::Native(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-heap", "0", "--", "a.agcb"])),
            Err(ParseError::Heap(_))
        ));
        assert!(matches!(
            parse(&os_args(&["run", "--max-heap=1M", "--", "a.agcb"])),
            Err(ParseError::Heap(_))
        ));
        assert!(matches!(
            parse(&os_args(&[
                "run",
                "--max-heap",
                "1M",
                "--max-heap",
                "2M",
                "--",
                "a.agcb"
            ])),
            Err(ParseError::Heap(_))
        ));
    }
}
