use std::{env, fs, io, path::PathBuf};

/// Copies the program to embed (`MICRO_ESP32S3_PROGRAM`, default the
/// `hello` fixture) next to the build output.
fn main() -> io::Result<()> {
    println!("cargo::rerun-if-env-changed=MICRO_ESP32S3_PROGRAM");
    println!("cargo::rerun-if-env-changed=MICRO_ESP32S3_HEAP_BYTES");
    let path = env::var_os("MICRO_ESP32S3_PROGRAM").map_or_else(
        || PathBuf::from("../../../fixtures/qemu/hello.agcb"),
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
    Ok(())
}
