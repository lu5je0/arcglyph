{
  lib,
  rustPlatform,
  stdenv,
  stdenvNoCC,
  fetchurl,
  autoPatchelfHook,
  # The v0.8.0 release uses GLIBC_2.43 from the Ubuntu build runner.
  fromSource ?
    stdenv.hostPlatform.system != "x86_64-linux"
    || !stdenv.hostPlatform.isGnu
    || lib.versionOlder stdenv.cc.libc.version "2.43",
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
        ../packaging/gnome-extension
      ];
    };

    cargoHash = "sha256-mHBbebpz0GM/yGMpaHCnVm9sy4RgBeIkPSaw8swH+2w=";

    nativeBuildInputs = [
      makeWrapper
      pkg-config
    ];
    buildInputs = libraries;
  };
  binary = {
    version = "0.8.0";
    src = fetchurl {
      url = "https://github.com/lu5je0/arcglyph/releases/download/v${binary.version}/arcglyph";
      hash = "sha256-qqRSYDn4m/B+stFrNO5YHPuizbipZWPbS1d4HV1LIok=";
    };
    doInstallCheck = true;
    installCheckPhase = ''
      XDG_DATA_HOME="$TMPDIR/data" "$out/bin/arcglyph" --install-gnome-extension
      test -s "$TMPDIR/data/gnome-shell/extensions/arcglyph@lu5je0.github.io/extension.js"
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
  build = if fromSource then rustPlatform.buildRustPackage else stdenvNoCC.mkDerivation;
in
build (
  (if fromSource then source else binary)
  // {
    pname = "arcglyph";
    postInstall = ''
      install -Dm644 ${../packaging/arcglyph.desktop} \
        "$out/share/applications/arcglyph.desktop"
      substituteInPlace "$out/share/applications/arcglyph.desktop" \
        --replace-fail "Exec=/usr/bin/arcglyph" "Exec=$out/bin/arcglyph"
      install -Dm644 ${../packaging/60-arcglyph-uinput.rules} \
        "$out/lib/udev/rules.d/60-arcglyph-uinput.rules"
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
        --set ARCGLYPH_FONT "${noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Regular.ttc"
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
