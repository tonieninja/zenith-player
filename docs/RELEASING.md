# ![Releasing](../assets/docs/releasing.webp)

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
   as the metainfo release, which gets a one-line description and the release link like the ones below it.
   Run everything CI runs first:

   ```sh
   pnpm test
   pnpm typecheck
   pnpm lint
   pnpm format:check
   # in src-tauri and in app
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

2. Create the draft first, CI uploads the files into it:
   `gh release create vX.Y.Z --draft --title X.Y.Z --notes-file notes.md`. Start the notes with the Discord
   invite from the README, end them with thanks by name to
   everyone whose bug report made it in and the line that Zenith isn't affiliated with Google or YouTube.
3. Tag and push.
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
   `open-in-zenith-<version>.zip` from the release to Firefox Add-ons.
   Raise `Version` in the `manifest.json` under `streamdeck/` the same way when that plugin changed.
8. Update the Known issues post in Discussions: remove what this release fixed, add what's still open, with a
   workaround. Create it the first time.

The plugin store and the YouTube fixes live in two prereleases, `plugin-store` and `youtube-rules`. Their workflows
only replace files, so each one has to be created by hand once, with `--prerelease`: otherwise it could become the
latest release and stop updates.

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

## The update signing key

One minisign key signs every update and the YouTube rules. The public half is built into Zenith in two places, `PUBKEY`
in `src-tauri/src/updater.rs` and `pubkey` in `src-tauri/tauri.conf.json`. The private half is the
`TAURI_SIGNING_PRIVATE_KEY` secret, and two copies are kept offline. A copy of Zenith trusts only the key it was built
with, so losing the key means nobody can update by themselves any more.

To move to a new key:

1. `pnpm tauri signer generate -w zenith-updater-new.key`, then make two offline copies before anything else.
2. Put the new public half in both places and release that version signed with the **old** key.
3. Leave it as the latest release for a few weeks. Zenith only looks at the latest release, so whoever skips this one
   has to download the next version by hand. Say so in the notes of both.
4. Change both `TAURI_SIGNING_PRIVATE_KEY` secrets and sign everything from the next release on with the new key.

If the key leaks, whoever has it still can't publish a release here, so change the GitHub password and tokens first and
check the files of the latest release against their build provenance (`gh attestation verify`). Then do the steps above
without the few weeks of waiting, and publish a security advisory that says which versions trust the old key.

Updates come from GitHub. When it gives no `latest.json`, Zenith reads the one the site keeps for the beta channel, and
takes the YouTube fixes and the plugin store from https://zenithplayer.me/feed/. That's for the day the account is gone:
point the domain at another server and put signed files with new addresses there. The `site` workflow refreshes the
copies, so run it after you pull a release too.

[All documents](README.md)
