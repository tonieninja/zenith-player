//! Owijka rustc dla wydań (release-flags.sh). Panic w kodzie z .slint i tak kończy program, a sprzątanie po niej
//! zajmowało 20 MB. Cargo nie umie dać flagi jednej skrzynce, stąd osobny program.
use std::{env, process};

fn main() {
    let mut args = env::args_os().skip(1);
    let mut rustc = process::Command::new(args.next().expect("rustc"));
    rustc.args(args);
    if env::var_os("CARGO_CRATE_NAME").is_some_and(|name| name == "zenith_ui") {
        rustc.arg("-Cpasses=lower-invoke");
    }
    process::exit(rustc.status().expect("rustc").code().unwrap_or(1));
}
