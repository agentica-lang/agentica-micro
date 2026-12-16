//! The one place that says which files this VM reads (AGENTS.md, "Versions").

pub const MAGIC: [u8; 4] = *b"AGCB";

/// `AGC_FORMAT_VERSION` of the pinned release (`vm/value.h` upstream).
pub const FORMAT_VERSION: u32 = 6;

/// Oldest release whose bytecode this VM reads. A file counts when its
/// format is `FORMAT_VERSION` (checked first, in the header reader) and
/// its release is at least this one: newer compilers that keep the
/// format produce files this VM runs, so the pin is a floor, not an
/// exact match.
pub const AGENTICA_VERSION: &str = "0.46.0";

/// Whether `version` (for example `"0.46.0-beta.1"`) is at least
/// [`AGENTICA_VERSION`]. Only the numeric `major.minor.patch` part
/// compares; a prerelease suffix does not lower it below its release
/// floor here, since the format version is the real compatibility
/// gate. A malformed string is refused.
pub fn at_least_minimum(version: &str) -> bool {
    fn triple(version: &str) -> Option<(u32, u32, u32)> {
        let numeric = version.split(['-', '+']).next()?;
        let mut parts = numeric.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some((major, minor, patch))
    }
    match (triple(version), triple(AGENTICA_VERSION)) {
        (Some(found), Some(minimum)) => found >= minimum,
        _ => false,
    }
}
