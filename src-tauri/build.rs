use std::io::Write;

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

/// Teksty okna: klucze raz i spakowane teksty każdego języka; jako JSON zajmowały pięć razy więcej.
fn texts() {
    let dir = "../src/i18n/locales";
    println!("cargo:rerun-if-changed={dir}");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let read = |path: &std::path::Path| -> std::collections::BTreeMap<String, String> {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    };
    let en = read(&std::path::Path::new(dir).join("en.json"));
    std::fs::write(
        out.join("keys.rs"),
        format!("{:?}", en.keys().collect::<Vec<_>>()),
    )
    .unwrap();
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        let own = read(&file.path());
        let to = out.join(file.path().with_extension("z").file_name().unwrap());
        let mut z = flate2::write::DeflateEncoder::new(
            std::fs::File::create(to).unwrap(),
            flate2::Compression::best(),
        );
        for (key, text) in &en {
            // brakujący klucz dostaje angielski tekst
            write!(z, "{}\0", own.get(key).unwrap_or(text)).unwrap();
        }
        z.finish().unwrap();
    }
}

fn main() {
    faad2();
    texts();
    if std::env::var("CARGO_CFG_TARGET_OS").ok().as_deref() == Some("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").ok().as_deref() == Some("msvc")
    {
        println!(
            "cargo:rustc-link-arg=/manifestdependency:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
