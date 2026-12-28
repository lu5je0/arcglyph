{
  lib,
  rustPlatform,
  rustPackages_1_100 ? null,
  runCommand,
  writeText,
  stdenv,
  stdenvNoCC,
  fetchurl,
  autoPatchelfHook,
  fromSource ? true,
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

  inherit (lib.importTOML ../Cargo.toml) package;
  # Only the local package's release number is irrelevant to its dependencies.
  normalize =
    builtins.replaceStrings
      [ "name = \"${package.name}\"\nversion = \"${package.version}\"" ]
      [ "name = \"${package.name}\"\nversion = \"0.0.0\"" ];
  manifest = writeText "Cargo.toml" (normalize (builtins.readFile ../Cargo.toml));
  crates = platform.importCargoLock {
    lockFileContents = normalize (builtins.readFile ../Cargo.lock);
  };
  appCrates = platform.importCargoLock { lockFile = ../Cargo.lock; };
  common = {
    nativeBuildInputs = [
      makeWrapper
      pkg-config
    ];
    buildInputs = libraries;
    cargoBuildFlags = [ "--locked" ];
  };
  dependencies = platform.buildRustPackage (
    common
    // {
      name = "arcglyph-dependencies";
      cargoDeps = crates;
      src = runCommand "arcglyph-dependency-source" { } ''
        mkdir -p "$out/src/bin"
        cp ${manifest} "$out/Cargo.toml"
        cp ${crates}/Cargo.lock "$out/Cargo.lock"
        touch "$out/src/lib.rs"
        echo 'fn main() {}' > "$out/src/bin/arcglyph.rs"
      '';
      doCheck = false;
      installPhase = ''
        cargo clean --offline --release --target ${stdenv.hostPlatform.rust.rustcTarget} --package arcglyph
        test ! -e target/${stdenv.hostPlatform.rust.rustcTarget}/release/arcglyph
        mv target "$out"
      '';
      dontFixup = true;
    }
  );

  source = common // {
    inherit (package) version;
    cargoDeps = appCrates;
    passthru = { inherit crates dependencies; };
    disallowedReferences = [
      appCrates
      crates
      dependencies
    ];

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

    preBuild = ''
      cp -a --reflink=auto "${dependencies}/." target
      # The Cargo hook copies vendor sources with fresh timestamps.
      touch target
      find target -exec touch -h -r target {} +
      chmod -R u+w target
    '';
  };
  binary = {
    version = "0.9.2";
    src = fetchurl {
      url = "https://github.com/lu5je0/arcglyph/releases/download/v${binary.version}/arcglyph";
      hash = "sha256-0pJYNWMDDSf55EA2AFQWXROjLvxAlC00+jswfY6DgE4=";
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
  platform = rustPackages_1_100.rustPlatform or rustPlatform;
  build = if fromSource then platform.buildRustPackage else stdenvNoCC.mkDerivation;
in
assert lib.assertMsg (
  fromSource
  || (
    stdenv.hostPlatform.system == "x86_64-linux"
    && stdenv.hostPlatform.isGnu
    && lib.versionAtLeast stdenv.cc.libc.version "2.39"
  )
) "The ArcGlyph prebuilt binary requires x86_64 Linux and glibc 2.39 or newer.";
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
