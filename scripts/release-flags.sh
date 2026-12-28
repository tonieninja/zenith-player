# wspólne flagi wydań: `. scripts/release-flags.sh` przed cargo build
# ścieżki z maszyny budującej i data linkera nie trafiają do programu, więc ten sam kod daje ten sam plik
here="$PWD" home="${CARGO_HOME:-$HOME/.cargo}"
flags=()
case "$(uname -s)" in
  MINGW* | MSYS*)
    here="$(cygpath -w "$here")" home="$(cygpath -w "$home")"
    # __FILE__ w bibliotekach C ma pełną ścieżkę: pobranych z nazwą konta, a budowanych z OUT_DIR z katalogiem repo
    export CL="\"-d1trimfile:$home\" \"-d1trimfile:$here\"${CL:+ $CL}"
    # bez PDB zrzut z awarii u kogoś to same adresy; do exe trafia z niego tylko nazwa pliku
    export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
    # CFG: przejęty wskaźnik funkcji nie skoczy w dowolne miejsce programu
    flags+=(-Ctarget-feature=+crt-static -Ccontrol-flow-guard=yes -Clink-arg=-Brepro)
    ;;
  Darwin)
    # mp3lame woła __builtin_cpu_supports, a ___cpu_model jest w compiler-rt, którego rustc nie linkuje
    flags+=("-Clink-arg=$(xcrun clang -print-resource-dir)/lib/darwin/libclang_rt.osx.a")
    ;;
esac
mkdir -p src-tauri/target
rustc -O -o "$here/src-tauri/target/rustc-ui.exe" scripts/rustc-ui.rs
export RUSTC_WRAPPER="$here/src-tauri/target/rustc-ui.exe"
flags+=("--remap-path-prefix=$home=cargo" "--remap-path-prefix=$here=zenith")
# separator 0x1f zamiast spacji, bo ścieżka może mieć spację
CARGO_ENCODED_RUSTFLAGS="$(IFS=$'\x1f'; echo "${flags[*]}")"
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct 2>/dev/null || echo 0)"
export CARGO_ENCODED_RUSTFLAGS SOURCE_DATE_EPOCH
unset here home flags
