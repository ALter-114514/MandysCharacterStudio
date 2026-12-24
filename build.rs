// The DLL's exports are those of Windows' own winmm.dll (winmm.def, made by tools\gen-exports.ps1),
// so that it can sit beside a runtime's exe as winmm.dll and pass every call on.
fn main() {
    let def = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("winmm.def");
    println!("cargo:rerun-if-changed={}", def.display());
    println!("cargo:rustc-cdylib-link-arg=/DEF:{}", def.display());

    let native = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("native")
        .join("mandy_native_loader.cpp");
    println!("cargo:rerun-if-changed={}", native.display());
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .file(&native)
        .opt_level(2)
        .compile("mandy_native_loader");
}
