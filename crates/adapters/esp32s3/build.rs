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
/// Any other entry of `dir` (another name, a folder, a link, a file that
/// is not a GIF) fails the build.
fn gifs(dir: &Path, out: &Path) -> io::Result<()> {
    println!("cargo::rerun-if-changed={}", dir.display());
    let dir = &env::current_dir()?.join(dir);
    let mut rows = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let Some(text) = path.to_str() else {
            return Err(refused(&path, "the path is not UTF-8"));
        };
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|file| file.strip_suffix(".gif"))
            .filter(|name| valid(name))
            .ok_or_else(|| refused(&path, "a GIF file is NAME.gif, NAME only a-z, 0-9, _ and -"))?;
        if !entry.file_type()?.is_file() {
            return Err(refused(&path, "not a plain file (a link or a folder)"));
        }
        let bytes = fs::read(&path)?;
        if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
            return Err(refused(&path, "not a GIF (no GIF87a or GIF89a header)"));
        }
        total += bytes.len();
        rows.push((name.to_owned(), text.to_owned()));
    }
    rows.sort();
    println!(
        "cargo::warning=embedding {} GIFs of fixtures/esp32s3/gifs, {total} bytes",
        rows.len()
    );
    let mut code = String::from("const TABLE: &[(&str, &[u8])] = &[\n");
    for (name, path) in rows {
        let _ = writeln!(code, "    ({name:?}, include_bytes!({path:?})),");
    }
    code.push_str("];\n");
    fs::write(out.join("gifs.rs"), code)
}

fn refused(path: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{}: {why}", path.display()),
    )
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}
