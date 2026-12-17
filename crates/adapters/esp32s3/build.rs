use std::{
    env,
    ffi::OsStr,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

/// Copies the program to embed (`MICRO_ESP32S3_PROGRAM`, default the
/// badge fixture) next to the build output, and writes the table of the
/// GIFs to embed (`gifs.rs`).
fn main() -> io::Result<()> {
    println!("cargo::rerun-if-env-changed=MICRO_ESP32S3_PROGRAM");
    println!("cargo::rerun-if-env-changed=MICRO_ESP32S3_HEAP_BYTES");
    let path = env::var_os("MICRO_ESP32S3_PROGRAM").map_or_else(
        || PathBuf::from("../../../fixtures/esp32s3/hub.agcb"),
        PathBuf::from,
    );
    println!("cargo::rerun-if-changed={}", path.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    fs::copy(&path, out.join("program.agcb")).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("cannot copy {}: {error}", path.display()),
        )
    })?;
    gifs(Path::new("../../../fixtures/esp32s3/gifs"), &out)
}

/// Writes `TABLE`: each `NAME.gif` of `dir` as `(NAME, its bytes)`,
/// sorted by name. A name is what programs pass to `Screen.load_gif`.
fn gifs(dir: &Path, out: &Path) -> io::Result<()> {
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut rows = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension() != Some(OsStr::new("gif")) {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(OsStr::to_str)
            .filter(|name| valid(name))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{}: a GIF name has only a-z, 0-9, _ and -", path.display()),
                )
            })?
            .to_owned();
        rows.push((name, fs::canonicalize(&path)?));
    }
    rows.sort();
    let mut code = String::from("const TABLE: &[(&str, &[u8])] = &[\n");
    for (name, path) in rows {
        let path = path.display().to_string();
        let _ = writeln!(code, "    ({name:?}, include_bytes!({path:?})),");
    }
    code.push_str("];\n");
    fs::write(out.join("gifs.rs"), code)
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}
