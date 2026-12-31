fn main() {
    let library = "vendor/libghostty-vt";
    let archive = format!("{library}/lib/libghostty-vt.a");
    assert!(
        std::path::Path::new(&archive).is_file(),
        "Run npm run prepare:ghostty first"
    );
    println!("cargo:rerun-if-changed={archive}");
    println!("cargo:rerun-if-changed={library}/include");
    println!("cargo:rerun-if-changed=native");
    cc::Build::new()
        .file("native/prompts.m")
        .file("native/terminal.m")
        .file("native/screen.m")
        .file("native/keys.m")
        .include(format!("{library}/include"))
        .flag("-fblocks")
        .flag("-fobjc-arc")
        .compile("tower_native");
    println!(
        "cargo:rustc-link-search=native={}/vendor/libghostty-vt/lib",
        env!("CARGO_MANIFEST_DIR")
    );
    println!("cargo:rustc-link-lib=static=ghostty-vt");
    println!("cargo:rustc-link-lib=framework=AppKit");
    tauri_build::build()
}
