# gotowy .deb z wydania, bo build ze źródeł wymagałby offline'owych źródeł pnpm i cargo jak we Flatpaku
{
  lib,
  stdenv,
  fetchurl,
  dpkg,
  autoPatchelfHook,
  wrapGAppsHook3,
  webkitgtk_4_1,
  gtk3,
  libsoup_3,
  glib-networking,
  libayatana-appindicator,
  libx11,
  alsa-lib,
  udev,
  gst_all_1,
}:

let
  version = "4.7.0";
  srcs = {
    x86_64-linux = fetchurl {
      url = "https://github.com/tonieninja/zenith-player/releases/download/v${version}/Zenith_${version}_amd64.deb";
      hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    };
    aarch64-linux = fetchurl {
      url = "https://github.com/tonieninja/zenith-player/releases/download/v${version}/Zenith_${version}_arm64.deb";
      hash = "sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
    };
  };
in
stdenv.mkDerivation {
  pname = "zenith-player";
  inherit version;

  src =
    srcs.${stdenv.hostPlatform.system}
      or (throw "zenith-player: unsupported system ${stdenv.hostPlatform.system}");

  unpackCmd = "dpkg-deb -x $curSrc .";
  sourceRoot = ".";

  nativeBuildInputs = [
    dpkg
    autoPatchelfHook
    wrapGAppsHook3
  ];

  buildInputs = [
    webkitgtk_4_1
    gtk3
    libsoup_3
    glib-networking
    alsa-lib
    udev
  ]
  ++ (with gst_all_1; [
    gstreamer
    gst-plugins-base
    gst-plugins-good
    gst-libav
  ]);

  # ikona w zasobniku i wykrywanie zasobnika XEmbed ładują je przez dlopen, więc autoPatchelf ich nie widzi
  runtimeDependencies = [
    libayatana-appindicator
    libx11
  ];

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -r usr/* $out/
    runHook postInstall
  '';

  meta = {
    description = "Desktop music player for YouTube Music with synced lyrics (not affiliated with Google or YouTube)";
    homepage = "https://github.com/tonieninja/zenith-player";
    license = lib.licenses.agpl3Only;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
    mainProgram = "zenith-player";
  };
}
