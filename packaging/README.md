# ![Packaging](../assets/docs/packages.webp)

Templates for Flathub, the AUR, a Homebrew tap, Nix and Chocolatey, the winget update, the `tar.xz` with `install.sh` and the
APT and RPM repository.

## After every release

Once the GitHub release is published (draft assets can't be downloaded without a login):

```
node scripts/update-packaging.mjs X.Y.Z
```

It downloads both `.deb` files (amd64 and arm64), the universal `.dmg` and the x64 and x86 `-setup.exe`, then writes
the version and hashes into the AUR, Homebrew, Flatpak, Nix and Chocolatey files. The hashes in git stay zeros until the
first run.

### From CI

`.github/workflows/packages.yml` does the same when a release is published (or by hand: Actions → packages →
Run workflow, with the tag, v4.10.0 or newer: older releases have no arm64 `.deb` and no NOTICE files). It uploads the filled `packaging/` folder as an artifact, and each store step runs
only when its secret is set in Settings → Secrets and variables → Actions:

| Secret               | What it does                                                                | What it needs                                                                                                                                                                                                                                                  |
| -------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `WINGET_TOKEN`       | `wingetcreate update ZenithPlayer.Zenith` with the three `-setup.exe` files | A classic PAT with `public_repo`, from the account that has the `winget-pkgs` fork. Until `ZenithPlayer.Zenith` is in winget-pkgs ([PR #493457](https://github.com/microsoft/winget-pkgs/pull/493457)) the step only warns; the first version goes in by hand. |
| `AUR_SSH_KEY`        | pushes `PKGBUILD` and `.SRCINFO` to `zenith-player-bin` on the AUR          | The private half of an SSH key whose public half is in your AUR account (My Account → SSH Public Key). The first push creates the package.                                                                                                                     |
| `HOMEBREW_TAP_TOKEN` | puts `zenith-player.rb` into `Casks/` of `<owner>/homebrew-tap`             | The `homebrew-tap` repo must exist. A fine-grained PAT for that repo only, with Contents: read and write.                                                                                                                                                      |
| `CHOCO_API_KEY`      | packs `chocolatey/` and pushes `zenith-player` to community.chocolatey.org  | An account there and the API key from its account page. The first push creates the package, and people review every version.                                                                                                                                   |

Commits in the AUR and the tap are made as the repo owner with the GitHub noreply address. Flathub and
nixpkgs stay manual: take the files from the artifact.

## Flatpak (Flathub)

Flathub only takes open source apps built from source, so the manifest builds `app/` from the git tag offline with
cargo instead of repackaging the `.deb`. In the Flathub repo, next to the manifest, keep `cargo-sources.json`,
regenerated from the tag for every release with
[flatpak-builder-tools](https://github.com/flatpak/flatpak-builder-tools):

```
python3 flatpak-cargo-generator.py app/Cargo.lock -o cargo-sources.json
```

Build and lint locally:

```
flatpak run org.flatpak.Builder --force-clean --user --install build io.github.tonieninja.zenith-player.json
flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest io.github.tonieninja.zenith-player.json
```

The app ID is `io.github.tonieninja.zenith-player`: Flathub verifies `io.github` IDs through the GitHub
account, while `com.zenithplayer.desktop` would need the zenithplayer.com domain. The build installs the
existing desktop file and metainfo from `src-tauri/linux` and rewrites the ID in both.

Still needed in `zenith.metainfo.xml` before a submission: a `<developer id="io.github.tonieninja">` tag
with a `<name>`, and at least one `<screenshot>` with a PNG linked to a tag, not a branch. Flathub treats
appstream warnings as errors.

Doesn't work in the sandbox: the DualSense over hidraw (needs `--device=all`) and its udev rule, `zenith://`
links (the app registers them outside the sandbox) and Discord presence (needs the Discord socket).

**Before submitting:** read Flathub's current submission requirements and answer the questions in the
submission form yourself before opening the PR. The manifest asks for `xdg-config/autostart` only for
Start with the system; drop it if a reviewer prefers the Background portal.

## AUR

`zenith-bin` is taken (the zenith system monitor), so the package is `zenith-player-bin`. It repackages
the x86_64 `.deb` or, on Arch Linux ARM, the arm64 one.

```
git clone ssh://aur@aur.archlinux.org/zenith-player-bin.git
cp packaging/aur/PKGBUILD packaging/aur/.SRCINFO zenith-player-bin/
cd zenith-player-bin && makepkg -si
```

If the PKGBUILD changes beyond version and hash, regenerate `.SRCINFO` with `makepkg --printsrcinfo > .SRCINFO`.

CI builds the same package from the fresh `.deb` files for every release (`scripts/arch-packages.sh` in an Arch
container) and attaches it: `sudo pacman -U zenith-player-bin-<version>-1-x86_64.pkg.tar.zst`.

## tar.xz

`scripts/linux-tarball.sh` unpacks a `.deb` next to `tarball/install.sh`. The script copies the files to `~/.local`,
or to `/usr/local` as root, and prints the libraries to install with apt, dnf or pacman. Only the root install brings
the udev rule for the DualSense. `--uninstall` takes the files out again.

## APT and RPM repository

With it `apt upgrade` and `dnf upgrade` update Zenith like everything else. The packages stay on GitHub Releases:
apt reads its index from there too, and the one for dnf is on the website (`/rpm/`), because a release can't have
folders. The step in `build.yml` runs only when the `LINUX_REPO_KEY` secret is set:

```
gpg --batch --passphrase '' --quick-generate-key 'Zenith packages' rsa4096 sign never
gpg --armor --export-secret-keys 'Zenith packages' | gh secret set LINUX_REPO_KEY
```

Keep a copy of the key outside GitHub: with a new one everybody has to add the repository again.

A manual run of `build` makes the repositories too, without publishing them. After every such run and every tag
`linux-packages-smoke` installs the packages from them in Ubuntu, Debian, Fedora and Arch containers
(`scripts/linux-packages-smoke.sh`), together with the `tar.xz`. A red one means: don't publish the draft.

The same commands are in the main [README](../README.md#download). Try both after a release that changes this step.

```
sudo curl -fsSLo /etc/apt/keyrings/zenith.asc https://github.com/tonieninja/zenith-player/releases/latest/download/zenith-repo.asc
echo 'deb [signed-by=/etc/apt/keyrings/zenith.asc] https://github.com/tonieninja/zenith-player/releases/latest/download/ /' | sudo tee /etc/apt/sources.list.d/zenith.list
sudo apt update && sudo apt install zenith
```

```
sudo curl -fsSLo /etc/yum.repos.d/zenith.repo https://zenithplayer.me/rpm/zenith.repo
sudo dnf install zenith
```

## Homebrew

homebrew/cask doesn't accept apps that fail Gatekeeper, and Zenith isn't signed or notarized, so the cask
goes into a tap: repo `tonieninja/homebrew-tap`, file `Casks/zenith-player.rb`. Install with
`brew install --cask tonieninja/tap/zenith-player`; the token isn't `zenith`, which homebrew-core uses for a system
monitor.
macOS is untested; the caveats explain how to open the app the first time.

## Nix

`nix/package.nix` repackages the release `.deb` for `x86_64-linux` and `aarch64-linux` (autoPatchelf, and
wrapGAppsHook3 for the sign-in window, which uses WebKitGTK). Build it from the repo root:

```
nix-build -E 'with import <nixpkgs> {}; callPackage ./packaging/nix/package.nix {}'
```

It hasn't been built on NixOS yet. For nixpkgs it would go to `pkgs/by-name/ze/zenith-player/package.nix`.

## Chocolatey

`chocolatey/` downloads the x64 or x86 `-setup.exe` from the release and runs it with `/S`; ARM64 gets the x64 one. The
installer is per user, so the player lands on the account that runs `choco`. The package has its own uninstall script,
because Chocolatey doesn't recognize the uninstaller and would stop to ask.

Try it before the first push, in Windows Sandbox with Chocolatey installed:

```
node scripts/update-packaging.mjs 5.1.0
choco pack packaging/chocolatey/zenith-player.nuspec
choco install zenith-player --source . -y
choco uninstall zenith-player -y
```

While a version waits for review, fixes go in under the same version number.

## In-app updater

The in-app updater stays out of these installs. It spots the Flatpak by `FLATPAK_ID`, the Arch package and the
`tar.xz` by `managed-by-pacman` or `installed-by-script` in `lib/Zenith` and Nix by a binary under `/nix/store`, and
shows a link to the release instead; updates come from `flatpak update`, the AUR helper, a new archive or Nix.
