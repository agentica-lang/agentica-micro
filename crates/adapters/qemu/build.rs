use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-env-changed=MICRO_QEMU_PROGRAM");
    println!("cargo::rustc-check-cfg=cfg(user_program)");
    if let Some(path) = env::var_os("MICRO_QEMU_PROGRAM") {
        let path = PathBuf::from(path);
        println!("cargo::rerun-if-changed={}", path.display());
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        fs::copy(path, out.join("program.agcb"))?;
        println!("cargo::rustc-cfg=user_program");
    }
    Ok(())
}
