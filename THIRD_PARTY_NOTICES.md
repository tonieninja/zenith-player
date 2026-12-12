# Third-party notices

src-tauri/src/ejs: yt-dlp EJS challenge solver 0.9.0 (Unlicense), bundles meriyah (ISC)
and astring (MIT), license texts kept in the files and in src-tauri/src/ejs/LICENSE.
QuickJS-ng through the rquickjs crate (MIT).
src-tauri/nsis/installer.nsi starts from the Tauri 2.11 NSIS template (MIT or Apache-2.0, Copyright The Tauri Programme within The Commons Conservancy).
Lyrics romanization: kuroshiro (MIT), kuromoji (Apache-2.0, its dictionary is built from mecab-ipadic
2.7.0-20070801 and is downloaded at runtime, not shipped), es-hangul (MIT) and pinyin-pro (MIT).
src/assets/fonts: Outfit (SIL Open Font License 1.1, Copyright 2021 The Outfit Project Authors), full text in
src/assets/fonts/OFL.txt.
MP3 copies: LAME, built from source by the mp3lame-sys crate (LGPL; the complete source of Zenith and LAME is
public, so the combined program can be rebuilt with a modified LAME). FLAC copies: flacenc (Apache-2.0).
Bit-perfect output on Windows: the wasapi crate (MIT, Copyright (c) 2020 Henrik Enquist).
Karaoke: the UVR-MDX-NET Karaoke 2 model by Anjok07 and aufr33 of Ultimate Vocal Remover
(https://github.com/Anjok07/ultimatevocalremovergui, MIT, used with credit to UVR and its developers as they ask),
run by ONNX Runtime 1.22.1 (MIT, Copyright (c) Microsoft Corporation) through the ort crate (MIT or Apache-2.0)
and realfft (MIT). The model and ONNX Runtime are downloaded at runtime, not shipped.
Headphone correction: profiles from the AutoEq project (https://github.com/jaakkopasanen/AutoEq), downloaded at
runtime when you search, not shipped.
Every library built into the app, with its license text, is listed in Settings, About, License text. The same list as
a CycloneDX file (`zenith-sbom.json`) is attached to each release.

Zenith's AGPL-3.0-only license does not cover YouTube or Google trademarks, music, artwork or lyrics.
