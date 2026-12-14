// AAC wielokanałowy i HE-AAC; makra te same, które ustawia CMake biblioteki
fn faad2() {
    let dir = "vendor/faad2";
    println!("cargo:rerun-if-changed={dir}");
    let files = std::fs::read_dir(format!("{dir}/libfaad"))
        .expect("vendor/faad2")
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "c"));
    let mut cc = cc::Build::new();
    for flag in [
        "INTTYPES_H",
        "MEMCPY",
        "STRING_H",
        "STRINGS_H",
        "SYS_STAT_H",
        "SYS_TYPES_H",
        "LRINTF",
    ] {
        cc.define(&format!("HAVE_{flag}"), "1");
    }
    cc.files(files)
        .include(format!("{dir}/include"))
        .include(format!("{dir}/libfaad"))
        .define("PACKAGE_VERSION", "\"2.11.4\"")
        .warnings(false)
        .opt_level(2)
        .compile("faad");
}

fn main() {
    faad2();
    // SegmentHeap: zwykła sterta Windows po starcie i zamknięciu okna zostawiała około 10 MB dziur
    let windows =
        tauri_build::WindowsAttributes::new().app_manifest(include_str!("windows-app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("tauri-build");

    if std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc")
    {
        println!(
            "cargo:rustc-link-arg=/manifestdependency:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
