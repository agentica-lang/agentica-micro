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
            "steps" => {
                let n: u64 = value.parse().map_err(|_| "bad steps")?;
                steps = Some(
                    n.checked_sub(1)
                        .map(|_| n)
                        .ok_or("a golden has at least 1 step")?,
                );
            }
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

/// The arguments of an `NAME.args` sidecar: a list of strings in double
/// quotes between parentheses, with the escapes `\\`, `\"`, `\t`, `\n` and
/// `\r`.
pub fn parse_args(text: &str) -> Result<Vec<String>, String> {
    let body = text
        .trim()
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .ok_or("the arguments are not a list in parentheses")?;
    let mut args = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '"' => {
                let mut arg = String::new();
                loop {
                    match chars.next().ok_or("an argument is not closed")? {
                        '"' => break,
                        '\\' => arg.push(match chars.next() {
                            Some('t') => '\t',
                            Some('n') => '\n',
                            Some('r') => '\r',
                            Some(c @ ('"' | '\\')) => c,
                            _ => return Err("unknown escape in an argument".to_string()),
                        }),
                        c => arg.push(c),
                    }
                }
                args.push(arg);
                if chars.peek().is_some_and(|c| !c.is_whitespace()) {
                    return Err("an argument must be followed by a space".to_string());
                }
            }
            _ => return Err("an argument is not in double quotes".to_string()),
        }
    }
    Ok(args)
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
        .filter(|_| matches!(exit, 1 | 70) && !line.contains("\"task\":true"));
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

fn same_outcome(golden: &Golden, seen: &Observed) -> bool {
    golden.exit == seen.exit
        && golden.code == seen.code
        && golden.stdout == seen.stdout
        && golden.stderr == seen.stderr
}

/// A run against its golden: exit code, stdout, stderr, diagnostic code, and
/// the steps when the runner sees them.
pub fn check(golden: &Golden, seen: &Observed) -> Result<(), String> {
    if !same_outcome(golden, seen) {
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

/// The turn of upstream's VM, which its last sweep limit allows for twice.
pub const UPSTREAM_TURN_STEPS: u64 = 2000;

/// The last limit of a sweep, which must finish.
pub fn last_limit(steps: u64) -> u64 {
    steps
        .saturating_mul(2)
        .saturating_add(100)
        .max(steps.saturating_add(UPSTREAM_TURN_STEPS.saturating_mul(2)))
}

/// The limits of a full sweep, as upstream's `sweep_limits` (every limit up to
/// 200 steps, else the first 100 and every `steps / 50`), with the limit that
/// must already finish and the last one. Sorted, with no repeats.
pub fn sweep_limits(steps: u64) -> Vec<u64> {
    let mut limits: Vec<u64> = if steps <= 200 {
        (1..=steps).collect()
    } else {
        let every = usize::try_from(steps / 50).unwrap_or(usize::MAX);
        (1..=100)
            .chain((100..steps).step_by(every))
            .chain([steps - 1, steps])
            .collect()
    };
    limits.extend([steps_allowed(steps), last_limit(steps)]);
    limits.sort_unstable();
    limits.dedup();
    limits
}

/// Whether `MICRO_SLOW=1` is set to run the full sweep.
pub fn slow_sweep() -> bool {
    std::env::var_os("MICRO_SLOW").is_some_and(|v| v == "1")
}

/// Fast tier of a sweep: `1`, a few log-spaced limits up to `steps`, the two
/// turn edges (`turn_steps` and `UPSTREAM_TURN_STEPS`), `steps - 1`, `steps`,
/// the allowance and the last limit. Sorted, with no repeats.
pub fn fast_limits(steps: u64, turn_steps: u64) -> Vec<u64> {
    let mut limits = vec![
        1,
        steps.saturating_sub(1),
        steps,
        steps_allowed(steps),
        last_limit(steps),
    ];
    for edge in [
        turn_steps,
        turn_steps.saturating_add(1),
        UPSTREAM_TURN_STEPS,
        UPSTREAM_TURN_STEPS.saturating_add(1),
    ] {
        if edge < steps {
            limits.push(edge);
        }
    }
    let mut n = 2_u64;
    while n < steps {
        limits.push(n);
        n = n.saturating_mul(4);
    }
    limits.retain(|n| *n >= 1);
    limits.sort_unstable();
    limits.dedup();
    limits
}

/// A few limits for a runner that starts a process per limit: the first stop,
/// the middle, the end of the golden, the limit that must finish and the last.
pub fn end_limits(steps: u64) -> Vec<u64> {
    let mut limits = vec![
        1,
        steps / 2,
        steps.saturating_sub(1),
        steps,
        steps_allowed(steps),
        last_limit(steps),
    ];
    limits.retain(|n| *n >= 1);
    limits.sort_unstable();
    limits.dedup();
    limits
}

/// The runs of a sweep, in order of their limit, against the golden (18.7 and
/// upstream's `check_sweep` and `check_step_allowance`). A run gives the golden
/// outcome or exit 1 with `RUNTIME-STEP-LIMIT` and a prefix of the golden's
/// stdout and stderr; from the step allowance on it must give the outcome (a
/// VM that charges more steps than the golden allows fails here); once a limit
/// finishes so must the larger ones, and the last one must.
pub fn check_sweep(golden: &Golden, runs: &[(u64, Observed)]) -> Result<(), String> {
    let allowed = steps_allowed(golden.steps);
    if !runs.iter().any(|(limit, _)| *limit == allowed) {
        return Err(format!("the sweep has no run at the allowance, {allowed}"));
    }
    let last = last_limit(golden.steps);
    if runs.last().map(|(limit, _)| *limit) != Some(last) {
        return Err(format!("the sweep does not end at the last limit, {last}"));
    }
    let mut finished = false;
    for (limit, seen) in runs {
        let done = same_outcome(golden, seen);
        let stopped = seen.exit == 1
            && seen.code.as_deref() == Some("RUNTIME-STEP-LIMIT")
            && golden.stdout.starts_with(&seen.stdout)
            && golden.stderr.starts_with(&seen.stderr);
        let message = |why: &str| format!("--max-steps {limit}: {why}\n  got {seen:?}");
        if !done && !stopped {
            return Err(message("neither the golden outcome nor a step-limit stop"));
        }
        if !done && *limit >= allowed {
            return Err(message(&format!(
                "stops, but the golden has {} steps and allows {allowed}",
                golden.steps
            )));
        }
        if finished && !done {
            return Err(message("stops after a smaller limit finished"));
        }
        finished = done;
    }
    if finished {
        Ok(())
    } else {
        Err("the last limit does not finish".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_args_sidecar_is_a_list_of_quoted_strings() {
        let text =
            "(\"one\" \"\" \"λ 日本 𝔸\" \"--json\" \"two words\" \"tab\\tend\" \"q\\\"\\\\\")\n";
        let want = [
            "one",
            "",
            "λ 日本 𝔸",
            "--json",
            "two words",
            "tab\tend",
            "q\"\\",
        ];
        assert_eq!(parse_args(text).unwrap(), want);
        assert_eq!(parse_args("()").unwrap(), Vec::<String>::new());
        for bad in ["", "\"a\"", "(a)", "(\"a)", "(\"a\"\"b\")", "(\"\\x\")"] {
            assert!(parse_args(bad).is_err(), "{bad}");
        }
    }

    fn golden(steps: u64) -> Golden {
        Golden {
            exit: 3,
            code: None,
            steps,
            stdout: "a\tb\n".to_string(),
            stderr: String::new(),
        }
    }

    fn seen(exit: i32, code: Option<&str>, stdout: &str, steps: u64) -> Observed {
        Observed {
            exit,
            code: code.map(str::to_string),
            steps: Some(steps),
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    /// The runs of a VM that charges `cost` steps, at the limits of `sweep`.
    fn vm(golden: &Golden, cost: u64, limits: &[u64]) -> Vec<(u64, Observed)> {
        limits
            .iter()
            .map(|&limit| {
                let run = if limit >= cost {
                    seen(3, None, "a\tb\n", cost)
                } else {
                    seen(1, Some("RUNTIME-STEP-LIMIT"), &golden.stdout[..1], limit)
                };
                (limit, run)
            })
            .collect()
    }

    #[test]
    fn a_golden_is_read() {
        let text = "{\n  \"exit\": 3,\n  \"code\": null,\n  \"steps\": 9,\n  \"stdout\": [\n    \"a\\tb\\\"\\\\\\u00e9\",\n    \"\"\n  ],\n  \"stderr\": []\n}\n";
        let read = parse(text).unwrap();
        assert_eq!(read.stdout, "a\tb\"\\\u{e9}\n");
        assert_eq!((read.exit, read.steps, read.stderr.as_str()), (3, 9, ""));
        assert_eq!(read.code, None);
        let coded = text.replace("\"code\": null", "\"code\": \"RUNTIME-X\"");
        assert_eq!(parse(&coded).unwrap().code.as_deref(), Some("RUNTIME-X"));
        assert!(parse(&text.replace("\"steps\": 9", "\"steps\": 0")).is_err());
    }

    #[test]
    fn the_step_allowance_is_the_larger_of_10_and_a_tenth() {
        let steps = |n| seen(3, None, "a\tb\n", n);
        assert!(
            check(&golden(9), &steps(1)).is_ok(),
            "fewer steps are allowed"
        );
        assert!(check(&golden(9), &steps(19)).is_ok(), "9 + max(10, 0)");
        assert!(check(&golden(9), &steps(20)).is_err());
        assert!(check(&golden(200), &steps(220)).is_ok(), "200 + 200 / 10");
        assert!(check(&golden(200), &steps(221)).is_err());
    }

    #[test]
    fn a_sweep_wants_the_outcome_from_the_allowance_on() {
        let g = golden(200);
        let limits = sweep_limits(200);
        assert!(limits.contains(&220) && limits.contains(&4200));
        assert!(check_sweep(&g, &vm(&g, 200, &limits)).is_ok());
        assert!(check_sweep(&g, &vm(&g, 3, &limits)).is_ok(), "fewer steps");
        assert!(
            check_sweep(&g, &vm(&g, 220, &limits)).is_ok(),
            "the allowance"
        );
        for cost in [221, 400] {
            let found = check_sweep(&g, &vm(&g, cost, &limits));
            assert!(found.is_err(), "charging {cost} for 200 passed");
            assert!(check_sweep(&g, &vm(&g, cost, &end_limits(200))).is_err());
        }
        let wrong_golden = golden(30);
        assert!(check_sweep(&wrong_golden, &vm(&wrong_golden, 66, &end_limits(30))).is_err());
    }

    #[test]
    fn a_sweep_is_monotonic_and_each_stop_is_a_prefix() {
        let g = golden(9);
        let done = seen(3, None, "a\tb\n", 9);
        let stop = seen(1, Some("RUNTIME-STEP-LIMIT"), "a", 4);
        let run = |rows: [&Observed; 4]| -> Vec<(u64, Observed)> {
            [1, 2, 19, 4009]
                .into_iter()
                .zip(rows)
                .map(|(l, o)| (l, o.clone()))
                .collect()
        };
        assert!(check_sweep(&g, &run([&stop, &stop, &done, &done])).is_ok());
        assert!(
            check_sweep(&g, &run([&done, &stop, &done, &done])).is_err(),
            "not monotonic"
        );
        assert!(
            check_sweep(&g, &run([&stop, &stop, &stop, &done])).is_err(),
            "stops at the allowance"
        );
        assert!(
            check_sweep(&g, &run([&stop, &stop, &done, &stop])).is_err(),
            "no finish"
        );
        let other = seen(1, Some("RUNTIME-STEP-LIMIT"), "b", 4);
        assert!(
            check_sweep(&g, &run([&other, &stop, &done, &done])).is_err(),
            "not a prefix"
        );
        let mut stderr = stop.clone();
        stderr.stderr = "x".to_string();
        assert!(
            check_sweep(&g, &run([&stderr, &stop, &done, &done])).is_err(),
            "stderr not a prefix"
        );
        let wrong_code = seen(1, Some("RUNTIME-OTHER"), "a", 4);
        assert!(
            check_sweep(&g, &run([&wrong_code, &stop, &done, &done])).is_err(),
            "other code"
        );
        let wrong_exit = seen(2, Some("RUNTIME-STEP-LIMIT"), "a", 4);
        assert!(
            check_sweep(&g, &run([&wrong_exit, &stop, &done, &done])).is_err(),
            "other exit"
        );
    }

    #[test]
    fn a_sweep_has_the_allowance_and_ends_at_the_last_limit() {
        let g = golden(9);
        let done = seen(3, None, "a\tb\n", 9);
        let stop = seen(1, Some("RUNTIME-STEP-LIMIT"), "a", 4);
        let ok = vec![(1, stop.clone()), (19, done.clone()), (4009, done.clone())];
        assert_eq!(check_sweep(&g, &ok), Ok(()));
        assert!(
            check_sweep(&g, &[(1, stop.clone()), (4009, done.clone())]).is_err(),
            "no allowance"
        );
        assert!(
            check_sweep(&g, &[(1, stop), (19, done)]).is_err(),
            "no last limit"
        );
    }

    #[test]
    fn each_field_of_the_outcome_is_checked() {
        let g = golden(9);
        assert!(check(&g, &seen(3, None, "a\tb\n", 9)).is_ok());
        assert!(check(&g, &seen(4, None, "a\tb\n", 9)).is_err(), "exit");
        assert!(
            check(&g, &seen(3, Some("RUNTIME-X"), "a\tb\n", 9)).is_err(),
            "code"
        );
        assert!(check(&g, &seen(3, None, "x", 9)).is_err(), "stdout");
        let stderr = Observed {
            stderr: "x".to_string(),
            ..seen(3, None, "a\tb\n", 9)
        };
        assert!(check(&g, &stderr).is_err(), "stderr");
    }

    #[test]
    fn the_limits_are_those_of_upstream() {
        assert_eq!(last_limit(5000), 10_100);
        assert_eq!(last_limit(10), 4010);
        assert_eq!(end_limits(10), [1, 5, 9, 10, 20, 4010]);
        assert_eq!(end_limits(1), [1, 11, 4001]);
        let limits = sweep_limits(1000);
        assert!(limits.windows(2).all(|w| w[0] < w[1]), "sorted, no repeats");
        assert!((1..=100).all(|n| limits.contains(&n)));
        let points = (100..1000).step_by(20);
        assert!(points.clone().all(|n| limits.contains(&n)));
        assert!(limits.contains(&999) && limits.contains(&1000));
        assert!(limits.contains(&1100), "the allowance, 1000 + 1000 / 10");
        assert_eq!(limits.last(), Some(&5000));
        assert!(!limits.contains(&101), "not every limit past 100");
        assert_eq!(sweep_limits(3), [1, 2, 3, 13, 4003]);

        let fast = fast_limits(100_000, UPSTREAM_TURN_STEPS);
        assert!(fast.windows(2).all(|w| w[0] < w[1]), "sorted, no repeats");
        assert!(fast.contains(&1));
        assert!(fast.contains(&UPSTREAM_TURN_STEPS));
        assert!(fast.contains(&(UPSTREAM_TURN_STEPS + 1)));
        assert!(fast.contains(&99_999) && fast.contains(&100_000));
        assert!(fast.contains(&110_000));
        assert_eq!(fast.last(), Some(&200_100));
        assert!(fast.len() <= 20, "fast tier stays small: {}", fast.len());
        assert_eq!(fast_limits(3, UPSTREAM_TURN_STEPS), [1, 2, 3, 13, 4003]);
    }

    #[test]
    fn the_diagnostic_line_is_cut_from_an_exit_1_only() {
        let line = "{\"code\":\"RUNTIME-X\",\"file\":\"f\"}\n";
        let text = format!("x\n{line}");
        let (rest, code) = split_diagnostic(1, &text);
        assert_eq!((rest.as_str(), code.as_deref()), ("x\n", Some("RUNTIME-X")));
        assert_eq!(split_diagnostic(0, &text), (text.clone(), None));
        assert_eq!(split_diagnostic(1, "x\n"), ("x\n".to_string(), None));
        assert_eq!(split_diagnostic(1, ""), (String::new(), None));
        let task = "{\"code\":\"RUNTIME-X\",\"task\":true}\n";
        assert_eq!(split_diagnostic(1, task), (task.to_string(), None));
    }
}
