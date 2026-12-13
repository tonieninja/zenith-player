# Releasing

Every release goes to the beta channel first, as a release candidate, and stays there for a few days. People who turned
on "Beta versions" in Settings get it right away, everyone else waits for the finished version.

## Release candidate

1. Do step 1 below with the version `X.Y.Z-rc.1`. The CHANGELOG and metainfo entries are the ones of X.Y.Z, dated with
   the day you plan to release; the update window takes the notes of a candidate from there.
2. `gh release create vX.Y.Z-rc.1 --draft --prerelease --title "X.Y.Z RC 1" --notes-file notes.md`, then tag
   `vX.Y.Z-rc.1` and push. CI uploads everything into that draft.
3. Check the files, then `gh release edit vX.Y.Z-rc.1 --draft=false --prerelease`. Never mark a candidate as latest:
   that would send it to everyone.
4. `gh workflow run site.yml --ref main` puts it in https://zenithplayer.me/beta/latest.json, which is what the beta channel reads.
   The `packages` workflow skips candidates.
5. Fixes go into `rc.2` and so on. After a few quiet days release X.Y.Z as below, with the real date in both entries.
   Run the `site` workflow after it too: until then beta users still get it from the usual address.

To pull a candidate: `gh release delete-asset vX.Y.Z-rc.1 latest.json`, then run the `site` workflow again. The channel
goes back to the previous candidate or the latest release.

## Release

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` (and `Cargo.lock`), `src-tauri/tauri.conf.json`
   and `src-tauri/linux/zenith.metainfo.xml`, add a CHANGELOG entry headed `## X.Y.Z (YYYY-MM-DD)` with the same date
   as the metainfo release, which gets a one-line description and the release link like the ones below it. Run everything CI runs first: `pnpm test`,
   `pnpm typecheck`, `pnpm lint`, `pnpm format:check`, and `cargo fmt --check`, `cargo clippy --all-targets -- -D
warnings` and `cargo test` in `src-tauri`. On Windows also `pnpm qa:build` and `pnpm qa`, which check the built
   app ([scripts/qa](../scripts/qa/README.md)).
2. Create the draft yourself first, so the release shows up under your name and not the bot's:
   `gh release create vX.Y.Z --draft --title X.Y.Z --notes-file notes.md`. Start the notes with the Discord
   invite from the README, end them with thanks by name to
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
   Raise `Version` in the `manifest.json` under `streamdeck/` the same way when that plugin changed.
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
