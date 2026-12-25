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

/// Wydanie bez identyfikatora otworzyłoby pusty profil QA, czyli dla użytkownika zniknęłoby wszystko.
fn app_id() {
    println!("cargo:rerun-if-env-changed=ZENITH_APP_ID");
    let set = std::env::var("ZENITH_APP_ID").is_ok_and(|id| !id.is_empty());
    assert!(
        set || std::env::var("PROFILE").as_deref() != Ok("release"),
        "release build needs ZENITH_APP_ID (com.zenithplayer.desktop, or com.zenithplayer.qa for a test copy)"
    );
}

/// Ikona dla skrótów, plików i Menedżera zadań oraz numer wersji, po którym MSI rozpoznaje nowszy plik.
fn resources() {
    let icon = "../src-tauri/icons/icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    tauri_winres::WindowsResource::new()
        .set("ProductName", "Zenith")
        .set("FileDescription", "Zenith")
        .set("CompanyName", "Zenith Player")
        .set("LegalCopyright", "Copyright © 2026 Zenith Player contributors")
        .set("OriginalFilename", "zenith-player.exe")
        .set_icon(icon)
        .compile()
        .expect("resources");
}

fn main() {
    app_id();
    licenses();
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        resources();
    }
    // ten sam manifest co dotychczasowa aplikacja: rfd importuje TaskDialogIndirect z comctl32 v6, a SegmentHeap trzyma
    // stertę bez dziur; bez manifestu Windows nie ładuje procesu
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src-tauri/windows-app.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
        // potrzebne dopiero przy wideo, sprawdzaniu podpisu WebView2, yt-dlp i graniu, a od startu zajmowały 1,3 MB
        for dll in ["mfplat", "mfreadwrite", "wintrust", "userenv", "propsys"] {
            println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
        }
        println!("cargo:rustc-link-arg=delayimp.lib");
    }
}
