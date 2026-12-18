fn main() {
    slint_build::compile("ui/app.slint").expect("ui/app.slint");
    // ten sam manifest co dotychczasowa aplikacja: rfd importuje TaskDialogIndirect z comctl32 v6, a SegmentHeap trzyma
    // stertę bez dziur; bez manifestu Windows nie ładuje procesu
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src-tauri/windows-app.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
}
