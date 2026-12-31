# Third-party notices

src-tauri/src/ejs: yt-dlp EJS challenge solver 0.9.0 (Unlicense), bundles meriyah (ISC)
and astring (MIT), license texts kept in the files and in src-tauri/src/ejs/LICENSE.
QuickJS-ng through the rquickjs crate (MIT).
The window: Slint 1.19.1 (GPL-3.0-only, Copyright (c) SixtyFPS GmbH). app/vendor holds changed copies of four of its
crates, of winit 0.30.13 (Apache-2.0) and of softbuffer 0.4.8 (MIT or Apache-2.0), src-tauri/vendor a changed copy of wry 0.58.2 (Apache-2.0 or MIT, Copyright (c)
Tauri Programme within The Commons Conservancy). The changes are listed in PATCHES.md next to them.
src-tauri/nsis/installer.nsi starts from the Tauri 2.11 NSIS template (MIT or Apache-2.0, Copyright The Tauri Programme within The Commons Conservancy).
src-tauri/src/romanize: Rust ports of kuroshiro (MIT, Copyright (c) 2015-2021 Hexen Qi), es-hangul (MIT,
Copyright (c) 2024 Viva Republica, Inc), pinyin-pro with its readings (MIT, Copyright (c) 2022-present zh-lx) and
kuromoji.js (Apache-2.0, Copyright 2014 Takuya Asano, 2010-2014 Atilika Inc. and contributors), license texts in
src-tauri/src/romanize/LICENSE. The Japanese dictionary is built from mecab-ipadic 2.7.0-20070801 and is
downloaded at runtime, not shipped.
app/ui/fonts: Outfit (SIL Open Font License 1.1, Copyright 2021 The Outfit Project Authors) and Be Vietnam Pro SemiBold and Bold, cut down to Latin and Vietnamese letters (SIL Open
Font License 1.1, Copyright 2021 The Be Vietnam Pro Project Authors). Window styles add Michroma (Copyright 2011 The
Michroma Project Authors), Nunito (Copyright 2014 The Nunito Project Authors) and Zenith Stencil, which is Routed Gothic
with accented letters added (Copyright (c) 2017, Darren Embry), all under the SIL Open Font License 1.1, full text in
app/ui/fonts/OFL.txt.
MP3 copies: LAME, built from source by the mp3lame-sys crate (LGPL; the complete source of Zenith and LAME is
public, so the combined program can be rebuilt with a modified LAME). FLAC copies: flacenc (Apache-2.0).
AAC files with more than two channels and HE-AAC: FAAD2 2.11.4 (GPL-2.0-or-later, https://github.com/knik0/faad2),
unchanged sources in src-tauri/vendor/faad2. Code from FAAD2 is copyright (c) Nero AG, www.nero.com
Music videos on Linux and macOS: OpenH264 (BSD-2-Clause, Copyright (c) 2013 Cisco Systems), built from source by the
openh264-sys2 crate.
Bit-perfect output on Windows: the wasapi crate (MIT, Copyright (c) 2020 Henrik Enquist).
WavPack files: wavicle (MPL-2.0, https://github.com/merely-made/woodshed, unchanged). Monkey's Audio and DSD files:
ape-decoder and dsd2pcm (both MIT or Apache-2.0).
Karaoke: the UVR-MDX-NET Karaoke 2 and Voc FT models by Anjok07 and aufr33 of Ultimate Vocal Remover
(https://github.com/Anjok07/ultimatevocalremovergui, MIT, used with credit to UVR and its developers as they ask) and
Mel-Band RoFormer by Kimberley Jensen (https://huggingface.co/KimberleyJSN/melbandroformer, MIT) converted to ONNX by
audiojs (https://huggingface.co/audiojs/mel-roformer, MIT), run by ONNX Runtime 1.32.0, or 1.22.1 on macOS and
32-bit Windows, and its WebGPU plugin 0.6.0 with the DirectX Shader Compiler (MIT, Copyright (c) Microsoft
Corporation; the compiler builds on LLVM, University of Illinois/NCSA license) through the ort crate (MIT or
Apache-2.0) and realfft (MIT). The models and these libraries are downloaded at runtime, not shipped.
Practice mode: the vocals, drums and bass models of KUIELab-MDX-Net (https://github.com/kuielab/mdx-net, MIT) in the
ONNX files from https://github.com/TRvlvr/model_repo, also downloaded at runtime.
VST3 effects on Windows: the vst3 crate (MIT or Apache-2.0). VST is a registered trademark of Steinberg Media
Technologies GmbH. Effects are the ones already on the computer; none are shipped.
Music in a Discord voice channel: songbird (ISC, Copyright (c) 2020 Songbird Contributors) with davey (MIT) and
OpenMLS (MIT) for its encryption.
Song recognition: written from the description of the Shazam fingerprint format by SongRec
(https://github.com/marin-m/SongRec); no code or data of it or of Shazam is included.
Playing straight from Spotify: librespot (MIT, Copyright (c) 2015 Paul Lietar, https://github.com/librespot-org/librespot)
for the connection; Spotify neither supports nor endorses it. No code of Spotify is included.
Headphone correction: profiles from the AutoEq project (https://github.com/jaakkopasanen/AutoEq), downloaded at
runtime when you search, not shipped.
Every library built into the app, with its license text, is listed in Settings, About, License text. The same list as
a CycloneDX file (`zenith-sbom.json`) is attached to each release.

Zenith's AGPL-3.0-only license does not cover YouTube or Google trademarks, music, artwork or lyrics.
