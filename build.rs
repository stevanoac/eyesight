use std::{env, fs, path::Path};

fn main() {
    let vendor = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("vendor/mpv");
    let dll = vendor.join("libmpv-2.dll");
    println!("cargo:rerun-if-changed={}", dll.display());
    assert!(
        dll.exists(),
        "libmpv is missing. Run tools\\get-mpv.ps1 first."
    );

    // The linker wants the name mpv.lib. The file itself already works for MSVC.
    let out = env::var("OUT_DIR").unwrap();
    fs::copy(vendor.join("libmpv.dll.a"), Path::new(&out).join("mpv.lib")).unwrap();
    println!("cargo:rustc-link-search={out}");

    // Windows looks for the DLL beside the program: target/<profile>/build/<package>/out
    let beside = Path::new(&out).ancestors().nth(3).unwrap();
    fs::copy(&dll, beside.join("libmpv-2.dll")).unwrap();
}
