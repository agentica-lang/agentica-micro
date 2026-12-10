//! The goldens of the pinned release (`NAME.expected`, 18.7 of the format spec)
//! and the rules that compare a run with one. Both runners use it: the one in
//! process and the one over the native binary.

/// What a golden pins: the exit code, the diagnostic code of an exit 1, the
/// steps, and the text of stdout and of the program's stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Golden {
    pub exit: i32,
    pub code: Option<String>,
    pub steps: u64,
    pub stdout: String,
    pub stderr: String,
}

/// What a run gave. `steps` is `None` where the runner cannot see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    pub exit: i32,
    pub code: Option<String>,
    pub steps: Option<u64>,
    pub stdout: String,
    pub stderr: String,
}

/// The text of a JSON string body, as `json.dumps` writes it in a golden.
fn unescape(body: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some(c @ ('"' | '\\' | '/')) => c,
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let n = u32::from_str_radix(&hex, 16).map_err(|e| e.to_string())?;
                char::from_u32(n).ok_or("a lone surrogate")?
            }
            _ => return Err("unknown escape".to_string()),
        });
    }
    Ok(out)
}

/// A golden file as `make goldens` writes it, one member or line per line:
/// `exit`, `code`, `steps`, then `stdout` and `stderr` as lists of strings.
/// The lines of a list are joined by `\n`, so a text that ends in a newline
/// ends in an empty line.
pub fn parse(text: &str) -> Result<Golden, String> {
    let (mut exit, mut code, mut steps) = (None, None, None);
    let (mut stdout, mut stderr) = (None, None);
    let mut open: Option<(&str, Vec<String>)> = None;
    for line in text.lines().map(str::trim) {
        if let Some((name, items)) = &mut open {
            if line.starts_with(']') {
                let joined = items.join("\n");
                if *name == "stdout" {
                    stdout = Some(joined)
                } else {
                    stderr = Some(joined)
                }
                open = None;
            } else {
                let item = line.trim_end_matches(',');
                let body = item.strip_prefix('"').and_then(|i| i.strip_suffix('"'));
                items.push(unescape(body.ok_or("a line is not text")?)?);
            }
            continue;
        }
        let Some((key, value)) = line.strip_prefix('"').and_then(|l| l.split_once("\": ")) else {
            continue;
        };
        let value = value.trim_end_matches(',');
        match key {
            "exit" => exit = Some(value.parse().map_err(|_| "bad exit")?),
            "steps" => steps = Some(value.parse().map_err(|_| "bad steps")?),
            "code" => {
                code = Some(
                    value
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .map(str::to_string),
                )
            }
            "stdout" | "stderr" if value == "[]" => {
                if key == "stdout" {
                    stdout = Some(String::new())
                } else {
                    stderr = Some(String::new())
                }
            }
            "stdout" => open = Some(("stdout", Vec::new())),
            "stderr" => open = Some(("stderr", Vec::new())),
            _ => {}
        }
    }
    match (exit, code, steps, stdout, stderr) {
        (Some(exit), Some(code), Some(steps), Some(stdout), Some(stderr)) => Ok(Golden {
            exit,
            code,
            steps,
            stdout,
            stderr,
        }),
        _ => Err("a golden has exit, code, steps, stdout and stderr".to_string()),
    }
}

/// Cuts the diagnostic line off the stderr of an exit 1 (the last line, a JSON
/// object that starts with its `code` and is not a task record), and returns
/// the rest with the code.
pub fn split_diagnostic(exit: i32, stderr: &str) -> (String, Option<String>) {
    let body = stderr.strip_suffix('\n').unwrap_or(stderr);
    let start = body.rfind('\n').map_or(0, |at| at + 1);
    let line = &body[start..];
    let code = line
        .strip_prefix("{\"code\":\"")
        .and_then(|rest| rest.split_once('"'))
        .filter(|_| exit == 1 && !line.contains("\"task\":true"));
    match code {
        Some((code, _)) => (stderr[..start].to_string(), Some(code.to_string())),
        None => (stderr.to_string(), None),
    }
}

/// The step allowance of 18.7: a run may charge fewer steps, and at most
/// `max(10, steps / 10)` more.
fn steps_allowed(golden: u64) -> u64 {
    golden.saturating_add((golden / 10).max(10))
}

/// A run against its golden: exit code, stdout, stderr, diagnostic code, and
/// the steps when the runner sees them.
pub fn check(golden: &Golden, seen: &Observed) -> Result<(), String> {
    let same = golden.exit == seen.exit
        && golden.code == seen.code
        && golden.stdout == seen.stdout
        && golden.stderr == seen.stderr;
    if !same {
        return Err(format!("expected {golden:?}\n  got {seen:?}"));
    }
    match seen.steps {
        Some(steps) if steps > steps_allowed(golden.steps) => Err(format!(
            "{steps} steps, the golden has {} (at most {} allowed)",
            golden.steps,
            steps_allowed(golden.steps)
        )),
        _ => Ok(()),
    }
}

/// A run under `--max-steps`: the golden outcome, or exit 1 with
/// `RUNTIME-STEP-LIMIT` and a prefix of the golden's stdout and stderr.
pub fn check_limited(golden: &Golden, seen: &Observed) -> Result<(), String> {
    let stopped = seen.exit == 1
        && seen.code.as_deref() == Some("RUNTIME-STEP-LIMIT")
        && golden.stdout.starts_with(&seen.stdout)
        && golden.stderr.starts_with(&seen.stderr);
    if stopped {
        return Ok(());
    }
    check(golden, seen)
}

/// The limits of the sweep for a golden of `steps`: the first 50, then the
/// ones around the end.
pub fn sweep_limits(steps: u64) -> Vec<u64> {
    let mut limits: Vec<u64> = (1..=steps.min(50)).collect();
    limits.extend([
        steps.saturating_sub(1).max(1),
        steps,
        steps.saturating_add(1),
    ]);
    limits.dedup();
    limits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_golden_is_read_and_a_step_limit_is_a_prefix() {
        let text = "{\n  \"exit\": 3,\n  \"code\": null,\n  \"steps\": 9,\n  \"stdout\": [\n    \"a\\tb\",\n    \"\"\n  ],\n  \"stderr\": []\n}\n";
        let golden = parse(text).unwrap();
        assert_eq!(golden.stdout, "a\tb\n");
        assert_eq!(
            (golden.exit, golden.steps, golden.stderr.as_str()),
            (3, 9, "")
        );
        let seen = |exit, code: Option<&str>, stdout: &str| Observed {
            exit,
            code: code.map(str::to_string),
            steps: Some(9),
            stdout: stdout.to_string(),
            stderr: String::new(),
        };
        assert!(check_limited(&golden, &seen(1, Some("RUNTIME-STEP-LIMIT"), "a")).is_ok());
        assert!(check_limited(&golden, &seen(1, Some("RUNTIME-STEP-LIMIT"), "b")).is_err());
        let other_stderr = Observed {
            stderr: "x".to_string(),
            ..seen(1, Some("RUNTIME-STEP-LIMIT"), "a")
        };
        assert!(check_limited(&golden, &other_stderr).is_err());
        assert!(check(&golden, &seen(3, None, "a\tb\n")).is_ok());
        let steps = |n| Observed {
            steps: Some(n),
            ..seen(3, None, "a\tb\n")
        };
        assert!(check(&golden, &steps(1)).is_ok(), "fewer steps are allowed");
        assert!(check(&golden, &steps(19)).is_ok(), "9 + max(10, 0)");
        assert!(check(&golden, &steps(20)).is_err());
        let long = Golden {
            steps: 200,
            ..golden.clone()
        };
        assert!(check(&long, &steps(220)).is_ok(), "200 + 200 / 10");
        assert!(check(&long, &steps(221)).is_err());
        let (rest, code) = split_diagnostic(1, "x\n{\"code\":\"RUNTIME-X\",\"file\":\"f\"}\n");
        assert_eq!((rest.as_str(), code.as_deref()), ("x\n", Some("RUNTIME-X")));
    }
}
