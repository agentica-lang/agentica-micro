# Changelog

## [Unreleased]

## [0.1.1] - 2026-12-12

### Fixed

- The documentation site builds for each release.

## [0.1.0] - 2026-12-12

### Added

- Run Agentica bytecode on Linux x86_64 with heap and step limits.
- Run the same bytecode with a WASI preview 1 runtime.
- Try Cortex-M samples in QEMU with `just qemu`.
- Use cooperative tasks, channels and timers.
- Match 213 of 497 C VM 0.43.0 cases in the core profile.

### Known limits

- 234 cases fall outside the core profile and the loader refuses 50.
- All tasks share one scheduler on one thread.
- WASI can block when it writes task crash notices to standard error.

[Unreleased]:
  https://github.com/agentica-lang/agentica-micro/compare/0.1.1...HEAD
[0.1.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.1.0...0.1.1
[0.1.0]: https://github.com/agentica-lang/agentica-micro/releases/tag/0.1.0
