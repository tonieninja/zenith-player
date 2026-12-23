# Update check

`update.spec.ts` runs only on CI, for a release tag: it installs the last release, gives it some history and
favorites, lets it update itself to the new installer from a local copy of GitHub, and looks for the same data in
the database and `favorites.json` once the new version has started. While the last release is a 4.x, Playwright
drives its WebView window through the debugging port (`QA_PORT`, 9223 by default); 5.0 and later need no window.

It installs a real Zenith, so it refuses to run outside CI.
