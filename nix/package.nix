{
  lib,
  rustPlatform,
  rustPackages_1_100 ? null,
  stdenv,
  stdenvNoCC,
  fetchurl,
  autoPatchelfHook,
  # The prebuilt executable requires GLIBC_2.39.
  fromSource ?
    stdenv.hostPlatform.system != "x86_64-linux"
    || !stdenv.hostPlatform.isGnu
    || lib.versionOlder stdenv.cc.libc.version "2.39",
  pkg-config,
  makeWrapper,
  dbus,
  freetype,
  libx11,
  libxcb,
  fontconfig,
  wayland,
  libxkbcommon,
  vulkan-loader,
  noto-fonts-cjk-sans-static,
}:
let
  libraries = [
    dbus
    freetype
    libx11
    libxcb
    fontconfig
    wayland
    libxkbcommon
    vulkan-loader
  ];

  source = {
    version = (lib.importTOML ../Cargo.toml).package.version;

    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../src
        ../packaging/arcglyph.desktop
        ../packaging/60-arcglyph-uinput.rules
        ../packaging/libinput
        ../packaging/gnome-extension
      ];
    };

    cargoHash = "sha256-q0qFaaRmPbpDBFybKLytBPvVnc5Vzu6O8Y4QrLS2CaQ=";

    nativeBuildInputs = [
      makeWrapper
      pkg-config
    ];
    buildInputs = libraries;
  };
  binary = {
    version = "0.9.1";
    src = fetchurl {
      url = "https://github.com/lu5je0/arcglyph/releases/download/v${binary.version}/arcglyph";
      hash = "sha256-YjEIGG7POEHXACMtjbagl24uRCKUJS6JK5SX7itI6nQ=";
    };
    doInstallCheck = true;
    installCheckPhase = ''
      XDG_DATA_HOME="$TMPDIR/data" "$out/bin/arcglyph" --install-gnome-extension
      test -s "$TMPDIR/data/gnome-shell/extensions/arcglyph@lu5je0.github.io/extension.js"
      test -s "$out/lib/libinput/plugins/80-arcglyph.lua"
    '';
    dontUnpack = true;
    dontBuild = true;
    nativeBuildInputs = [
      makeWrapper
      autoPatchelfHook
    ];
    buildInputs = libraries ++ [ stdenv.cc.cc.lib ];
    installPhase = ''
      runHook preInstall
      install -Dm755 "$src" "$out/bin/arcglyph"
      runHook postInstall
    '';
  };
  # The release tag precedes the commit that pins its binary and checksum.
  useSource = fromSource || source.version != binary.version;
  platform = rustPackages_1_100.rustPlatform or rustPlatform;
  build = if useSource then platform.buildRustPackage else stdenvNoCC.mkDerivation;
in
build (
  (if useSource then source else binary)
  // {
    pname = "arcglyph";
    postInstall = ''
      install -Dm644 ${../packaging/arcglyph.desktop} \
        "$out/share/applications/arcglyph.desktop"
      substituteInPlace "$out/share/applications/arcglyph.desktop" \
        --replace-fail "Exec=/usr/bin/arcglyph" "Exec=$out/bin/arcglyph"
      install -Dm644 ${../packaging/60-arcglyph-uinput.rules} \
        "$out/lib/udev/rules.d/60-arcglyph-uinput.rules"
      install -Dm644 ${../packaging/libinput/80-arcglyph.lua} \
        "$out/lib/libinput/plugins/80-arcglyph.lua"
    '';

    postFixup = ''
      wrapProgram "$out/bin/arcglyph" \
        --prefix LD_LIBRARY_PATH : "${
          lib.makeLibraryPath [
            wayland
            libx11
            libxcb
            libxkbcommon
            vulkan-loader
          ]
        }" \
        --set-default ARCGLYPH_AUTOSTART_EXEC "$out/bin/arcglyph" \
        --set ARCGLYPH_FONT "${noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Regular.ttc" \
        --set ARCGLYPH_FONT_BOLD "${noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Bold.ttc"
    '';

    meta = {
      description = "Right-click mouse-gesture daemon for Wayland";
      homepage = "https://github.com/lu5je0/arcglyph";
      license = lib.licenses.mit;
      mainProgram = "arcglyph";
      platforms = lib.platforms.linux;
    };
  }
)
