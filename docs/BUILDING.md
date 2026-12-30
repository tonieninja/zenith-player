# ![Building Zenith](../assets/docs/building.webp)

Rust (rustup picks the version from `rust-toolchain.toml`) and Node 22.13+, which writes the list of library licenses
during the build. pnpm 10 is only needed for the scripts and the installers.

```bash
cargo run --manifest-path app/Cargo.toml
pnpm install && pnpm test && pnpm typecheck && pnpm lint
```

The window is `app` (Slint), the engine it links is `src-tauri`; `cargo test` and `cargo clippy` run in both, `cargo fmt`
only in `src-tauri`. Tauri isn't in the program any more, only its command line tool, which makes the installers from
`src-tauri/tauri.conf.json`.

A debug build uses its own empty profile (`com.zenithplayer.qa`). A release build stops without `ZENITH_APP_ID`:

```bash
. scripts/release-flags.sh
ZENITH_APP_ID=com.zenithplayer.desktop cargo build --release --locked --manifest-path app/Cargo.toml \
  --target-dir src-tauri/target
pnpm tauri bundle --bundles nsis,msi    # or deb,rpm / app,dmg; it packs the program built above
```

On Windows `pnpm dist:win` does all of it.

Some Rust tests are `#[ignore]`d because they need the network, a device or a file of yours. Run them with
`cargo test -- --ignored <name>` and these variables:

- `ZENITH_IDS=<id,id,...>` and optionally `ZENITH_CLIENT=<client>`: `guest_corpus` resolves those videos, with one
  InnerTube client only if you name it.
- `ZENITH_CAST_HOST`, `ZENITH_CAST_ID`, `ZENITH_CAST_JS`: `cast_live` casts to a real receiver on your network
  (`ZENITH_CAST_JS` tries the JS clients first).
- `ZENITH_TEST_WEBM=<track>`, `ZENITH_WEBM=<.webm or .m4a>`: tests that read a downloaded track.
- `daily_` needs no variables: it's the check against YouTube that runs every day, see [YOUTUBE.md](YOUTUBE.md).

## Linux packages

```bash
sudo apt install build-essential cmake pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev \
  libfontconfig1-dev libxkbcommon-dev libwayland-dev libudev-dev libasound2-dev nasm
```

Add `rpm` if you want the rpm; CI builds the deb and rpm on Ubuntu 22.04. The AppImage is built in an Arch Linux
container and carries its own glibc (`Dockerfile.linux`; on Windows `pnpm dist:linux` runs it through Docker or an
Arch Linux WSL distro, on Arch itself `bash scripts/build-linux.sh`). On ARM64 the container starts from
`ghcr.io/pkgforge-dev/archlinux` (`docker build --build-arg BASE=ghcr.io/pkgforge-dev/archlinux:latest ...`),
because the official Arch image is x86_64 only.

## CI

### On every push and pull request

`.github/workflows/build.yml` runs the tests and lint on Linux, Windows and macOS on every push to `main` and every pull
request. It also builds the x64 setup and msi each time, installs them on the runner, starts Zenith and checks that
uninstalling leaves nothing behind (`scripts/installer-smoke.ps1`).

### On a tag

For a tag it also builds Windows x64, x86 and ARM64
(setup, msi and portable), Linux deb, rpm and AppImage for x86_64 and ARM64 (on GitHub's `-arm` runners), and
the mac dmg. The x86 and ARM64 setup and msi go through the same check, the ARM64 ones on an ARM machine, and the dmg
has to start on Apple silicon and under Rosetta (`scripts/macos-smoke.sh`). The last release then updates itself to that
build on a clean Windows and has to keep its library.

Start the workflow by hand on a branch before you push a tag. It does everything a tag does except publishing, so a
broken package or update shows up while it's still easy to fix.

### Every Monday

`dependencies.yml` runs `node scripts/dependencies.mjs audit` every Monday and whenever a lock file changes. It asks
[OSV](https://osv.dev) about every crate and npm package. A vulnerability in something that ships, or a license
that doesn't fit AGPL-3.0, fails the run; abandoned libraries and build tools only give a warning. It also
warns when there's a newer wry, Slint or QuickJS, because the first two are changed copies in `src-tauri/vendor` and
`app/vendor` and the third is hidden inside a crate, so `cargo update` won't mention them.

## Where things are

- `app/src`: the window in Rust, one folder per area: `views` for the pages, `player`, `lyrics`, `library`, `settings`,
  `integrations` and so on. `main.rs` starts everything, `settings/mod.rs` has the list of settings and
  `settings/plugins.tsv` the optional features from [PLUGINS.md](PLUGINS.md).
- `app/ui`: the same areas in Slint. `app.slint` puts the main window together, `appearance/theme.slint` has the colors
  and sizes. Most icons are from [Lucide](https://lucide.dev); a `-thick` one has a 2.25 stroke instead of 2.
- `app/src/locale/*.tsv`: country names, dates and "3 days ago" in every language, taken from Unicode CLDR by
  `node scripts/locale-tables.mjs`.
- `app/vendor`: changed copies of Slint's core, compiler, software renderer and winit backend, described in `PATCHES.md`.
- `src-tauri/src/native_audio`: the audio engine (decoding, crossfade, EQ, limiter, output). `headless` in it owns the
  queue, so the music doesn't depend on any window.
- `src-tauri/src/innertube`: YouTube Music pages and the Google session.
- `src-tauri/src/stream.rs`, `player.rs`, `sabr.rs`: finding and reading the audio, see [YOUTUBE.md](YOUTUBE.md).
- `src-tauri/src/media_server`: Plex, Jellyfin, OpenSubsonic, archive.org and lossless copies.
- `src-tauri/src/lyrics`: the lyrics sources and matching; `src-tauri/src/romanize`: romanization, furigana and
  translation.
- `locales`: the interface text in every language, read by `src-tauri/src/i18n.rs`.
- `src-tauri/src/relay.rs`: the phone remote over the internet and Play Anywhere. `src-tauri/src/renderer`: DLNA
  and AirPlay.
- `src-tauri/src/karaoke.rs` with `karaoke/`, `src-tauri/src/user_plugins.rs` and `src-tauri/src/local_api.rs`: karaoke, your own
  plugins and the local API.
- `src-tauri/src/js_sandbox`: the locked-down process that runs scripts we didn't write.

[All documents](README.md)
