//! Compiles `stb/stb_vorbis.c` with the C compiler that the target has anyway:
//! the one that links Rust here, or that of Xcode for iOS.

use std::env;
use std::path::PathBuf;
use std::process::Command;

const SOURCE: &str = "stb/stb_vorbis.c";

fn main() {
    println!("cargo::rerun-if-changed={SOURCE}");
    println!("cargo::rerun-if-env-changed=IPHONEOS_DEPLOYMENT_TARGET");
    let host = var("HOST");
    let target = var("TARGET");
    let mut compiler = match target.as_str() {
        here if here == host => Command::new("cc"),
        // Without the SDK only the types are checked, and nothing links.
        "aarch64-apple-ios" | "aarch64-apple-ios-sim" if !host.contains("-apple-") => return,
        "aarch64-apple-ios" => xcode_clang("iphoneos", ""),
        "aarch64-apple-ios-sim" => xcode_clang("iphonesimulator", "-simulator"),
        _ => panic!("no C compiler is chosen for {target}"),
    };
    let out = PathBuf::from(var("OUT_DIR"));
    let (object, library) = (out.join("stb_vorbis.o"), out.join("libstb_vorbis.a"));
    run(compiler
        .args(["-std=gnu99", "-O2", "-fPIC", "-DNDEBUG"])
        .arg("-DSTB_VORBIS_NO_STDIO")
        .arg("-DSTB_VORBIS_NO_PUSHDATA_API")
        .arg("-DSTB_VORBIS_NO_INTEGER_CONVERSION")
        .arg("-DSTB_VORBIS_NO_COMMENTS")
        .args(["-c", SOURCE, "-o"])
        .arg(&object));
    run(Command::new("ar").arg("crs").arg(&library).arg(&object));
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=stb_vorbis");
}

fn xcode_clang(sdk: &str, kind: &str) -> Command {
    let oldest = env::var("IPHONEOS_DEPLOYMENT_TARGET").unwrap_or_default();
    let mut clang = Command::new("xcrun");
    clang
        .args(["--sdk", sdk, "clang", "-target"])
        .arg(format!("arm64-apple-ios{oldest}{kind}"));
    clang
}

fn var(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("cargo sets {name}"))
}

fn run(command: &mut Command) {
    let status = command.status();
    assert!(
        status.as_ref().is_ok_and(|status| status.success()),
        "{command:?}: {status:?}"
    );
}
