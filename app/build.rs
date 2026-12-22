/// Licencje bibliotek trafiają tylko do wydań: czytanie ich trwa kilka sekund i wymaga Node.
fn licenses() {
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("licenses.txt");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=../scripts/dependencies.mjs");
    println!("cargo:rerun-if-env-changed=ZENITH_LICENSES");
    if std::env::var("PROFILE").as_deref() != Ok("release") && std::env::var_os("ZENITH_LICENSES").is_none() {
        return std::fs::write(out, "Libraries in Zenith: release build only").unwrap();
    }
    let made = std::process::Command::new("node")
        .current_dir("..")
        .args(["scripts/dependencies.mjs", "native", &std::env::var("TARGET").unwrap()])
        .arg(&out)
        .status();
    // wydanie bez tekstów licencji łamałoby licencje tych bibliotek
    assert!(made.is_ok_and(|s| s.success()), "scripts/dependencies.mjs native");
}

fn main() {
    licenses();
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
