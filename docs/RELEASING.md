# Releasing

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` (and `Cargo.lock`), `src-tauri/tauri.conf.json`
   and `src-tauri/linux/zenith.metainfo.xml`, add a CHANGELOG entry headed `## X.Y.Z (YYYY-MM-DD)` with the same date
   as the metainfo release, which gets a one-line description and the release link like the ones below it. Run everything CI runs first: `pnpm test`,
   `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, and `cargo fmt --check`, `cargo clippy --all-targets -- -D
warnings` and `cargo test` in `src-tauri`. On Windows also `pnpm qa:build` and `pnpm qa`, which check the built
   app ([scripts/qa](../scripts/qa/README.md)).
2. Create the draft yourself first, so the release shows up under your name and not the bot's:
   `gh release create vX.Y.Z --draft --title X.Y.Z --notes-file notes.md`. End the notes with thanks by name to
   everyone whose PR, translation or bug report made it in; `git log vPREV..HEAD --format='%aN' | sort -u` lists
   the authors.
3. Tag and push. CI uploads everything into that draft.
4. Check that the `dependencies` workflow is green, check the files, give `latest.json` the current date and publish. Zenith installs a release by itself only a day
   after that date, so a bad one can be pulled before it spreads; "Check for updates" offers it right away.

   ```
   gh release download vX.Y.Z -p latest.json
   node scripts/make-latest-json.mjs --stamp latest.json
   gh release upload vX.Y.Z latest.json --clobber
   gh release edit vX.Y.Z --draft=false --latest
   ```

5. Publishing starts the `packages` workflow: with the `WINGET_TOKEN`, `AUR_SSH_KEY` and
   `HOMEBREW_TAP_TOKEN` secrets it updates winget, the AUR and the Homebrew tap, and it leaves the filled
   Flathub and Nix files as an artifact. Without the secrets run `node scripts/update-packaging.mjs X.Y.Z` and
   copy the results by hand ([packaging/README.md](../packaging/README.md)).
6. The website takes its download links and sizes from the latest release. If the `site` workflow didn't deploy
   after publishing, run it from `main`: `gh workflow run site.yml --ref main`.
7. If `extension/` changed, raise `version` in `extension/manifest.json` before tagging, then upload
   `open-in-zenith-<version>.zip` from the release to the Chrome Web Store and Firefox Add-ons.
8. Refresh the two pinned posts in Discussions: Roadmap (drop what shipped, move the next items up to P1)
   and Known issues (remove what this release fixed, add what's still open, with a workaround).

## Pulling a bad release

1. Stop the updater first. Marking the previous release as latest is enough, because Zenith reads
   `releases/latest/download/latest.json`: `gh release edit vPREV --latest`. Then take the file out of the bad one
   too, `gh release delete-asset vX.Y.Z latest.json`, so nobody gets it if that release becomes latest again.
   Copies of Zenith that have already downloaded the update drop it at their next check.
2. Put a line at the top of the bad release's notes saying what's wrong and to wait for X.Y.Z+1. Keep its files:
   package managers point at them.
3. Undo the packages that went out on publishing: close the winget PR if it's still open, revert the last commit in
   the AUR repos and the Homebrew tap.
4. Fix it and release X.Y.Z+1 the usual way. People who already have X.Y.Z can't be moved back, since the updater only
   goes up, so don't reuse the number.
5. Run the `site` workflow from `main`, so the download links go back to the good version until then.

There's one update address on purpose. The installers are on GitHub as well, so a copy of `latest.json` elsewhere
wouldn't help when GitHub is down, and it would have to be pulled separately.
