# Releasing

1. Bump the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and
   `src-tauri/linux/zenith.metainfo.xml`, add a CHANGELOG entry.
2. Create the draft yourself first, so the release shows up under your name and not the bot's:
   `gh release create vX.Y.Z --draft --title X.Y.Z --notes-file notes.md`
3. Tag and push. CI uploads everything into that draft.
4. Check the files and publish with `gh release edit vX.Y.Z --draft=false --latest`.
5. Publishing starts the `packages` workflow: with the `WINGET_TOKEN`, `AUR_SSH_KEY` and
   `HOMEBREW_TAP_TOKEN` secrets it updates winget, the AUR and the Homebrew tap, and it leaves the filled
   Flathub and Nix files as an artifact. Without the secrets run `node scripts/update-packaging.mjs X.Y.Z` and
   copy the results by hand ([packaging/README.md](../packaging/README.md)).
