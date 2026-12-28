here="$PWD" home="${CARGO_HOME:-$HOME/.cargo}"
flags=()
case "$(uname -s)" in
  MINGW* | MSYS*)
    here="$(cygpath -w "$here")" home="$(cygpath -w "$home")"
    export CL="\"-d1trimfile:$home\" \"-d1trimfile:$here\"${CL:+ $CL}"
    export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none
    flags+=(-Ctarget-feature=+crt-static -Ccontrol-flow-guard=yes -Clink-arg=-Brepro)
    ;;
  Darwin)
    flags+=("-Clink-arg=$(xcrun clang -print-resource-dir)/lib/darwin/libclang_rt.osx.a")
    ;;
esac
mkdir -p src-tauri/target
rustc -O -o "$here/src-tauri/target/rustc-ui.exe" scripts/rustc-ui.rs
export RUSTC_WRAPPER="$here/src-tauri/target/rustc-ui.exe"
flags+=("--remap-path-prefix=$home=cargo" "--remap-path-prefix=$here=zenith")
CARGO_ENCODED_RUSTFLAGS="$(IFS=$'\x1f'; echo "${flags[*]}")"
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct 2>/dev/null || echo 0)"
export CARGO_ENCODED_RUSTFLAGS SOURCE_DATE_EPOCH
unset here home flags
