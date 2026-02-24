use std::env;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Place memory.x in the OUT_DIR and add it to the linker search path.
    // This must come before cortex-m-rt's OUT_DIR in link search order,
    // so we also emit it as a native search path.
    let memory_x = include_bytes!("memory.x");
    File::create(out.join("memory.x"))
        .unwrap()
        .write_all(memory_x)
        .unwrap();

    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-changed=build.rs");
}
