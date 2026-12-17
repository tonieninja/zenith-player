# Building Zenith

Node 20.19+ or 22.12+ (what Vite 8 needs), pnpm 10, Rust (rustup picks the version from `rust-toolchain.toml`).

```bash
pnpm install
pnpm tauri dev
pnpm test && pnpm typecheck && pnpm lint
pnpm tauri build
```

`cargo test`, `cargo clippy` and `cargo fmt` run in `src-tauri`.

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
  libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf libudev-dev libunwind-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev gstreamer1.0-plugins-base \
  gstreamer1.0-plugins-good gstreamer1.0-libav libasound2-dev
```

Add `rpm` if you want the rpm; CI builds the deb and rpm on Ubuntu 22.04. The AppImage is built in an Arch Linux
container and carries its own glibc (`Dockerfile.linux`; on Windows `pnpm dist:linux` runs it through Docker or an
Arch Linux WSL distro, on Arch itself `bash scripts/build-linux.sh`). On ARM64 the container starts from
`ghcr.io/pkgforge-dev/archlinux` (`docker build --build-arg BASE=ghcr.io/pkgforge-dev/archlinux:latest ...`),
because the official Arch image is x86_64 only.

## CI

`.github/workflows/build.yml` runs the tests and lint on Linux and Windows, and drives the built app in WebView2, on
every push to `main` and every pull request. For a tag it also builds Windows x64, x86 and ARM64
(setup, msi and portable), Linux deb, rpm and AppImage for x86_64 and ARM64 (on GitHub's `-arm` runners), and
the mac dmg.

`dependencies.yml` runs `node scripts/dependencies.mjs audit` every Monday and whenever a lock file changes. It asks
[OSV](https://osv.dev) about every crate and npm package. A vulnerability in something that ships, or a license
that doesn't fit AGPL-3.0, fails the run; abandoned libraries and build tools only give a warning. It also
warns when there's a newer wry, tauri-plugin-http or QuickJS, because the first two are changed copies in
`src-tauri/vendor` and the third is hidden inside a crate, so `cargo update` won't mention them.

## Where things are

- `src-tauri/src/native_audio`: the audio engine (decoding, crossfade, EQ, limiter, output). It also runs the
  queue when the window is gone.
- `src-tauri/src/innertube`: YouTube Music pages and the Google session; `src/api/ytm` calls it from the UI,
  and everything else imports `src/api/youtube.ts`.
- `src/App.tsx` puts the window together from the hooks in `src/app`, the screens in `src/views` and the parts
  in `src/components`. `src/app/PlaybackEffects.ts` holds what reacts to play, pause and song length, so those
  don't redraw the whole window.
- `src/styles`: one stylesheet per area of the window, imported in order by `src/App.css`.
- `src-tauri/src/lyrics`: the lyrics sources and matching; `src-tauri/src/romanize`: romanization, furigana and
  translation; `src/lyrics` keeps the lyrics settings.
- `src-tauri/src/i18n.rs`: the interface text in every language, for the windows and for what the system draws.
- `src-tauri/src/relay.rs`: the phone remote over the internet and Play Anywhere. `src-tauri/src/renderer`: DLNA
  and AirPlay.
- `src-tauri/src/karaoke.rs` with `karaoke/`, `src-tauri/src/user_plugins.rs` and `src-tauri/src/local_api.rs`: karaoke, your own
  plugins and the local API.
- `src-tauri/src/js_box`: the locked-down process that runs scripts we didn't write.
- `src/plugins`: one file per optional feature, listed in [PLUGINS.md](PLUGINS.md).
- `src/App.tsx`: puts the main window together. The state and logic sit in the hooks in `src/app`, the pages in
  `src/views`.
