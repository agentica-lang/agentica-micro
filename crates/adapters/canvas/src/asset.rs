//! The names of the assets that an app has with it.

pub const MAX_NAME: usize = 256;

pub const BAD_NAME: &str = "a name is 1 to 256 bytes";
pub const BAD_PATH: &str =
    "a name is a relative path: no empty, \".\" or \"..\" part and no backslash";

/// A bundled asset path: relative, and inside the assets, as in
/// `Store`. A part is at most 255 bytes, the most a filesystem name
/// can hold.
pub fn path(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains('\0') {
        return Err(BAD_NAME);
    }
    if name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.len() > 255)
    {
        return Err(BAD_PATH);
    }
    Ok(())
}
