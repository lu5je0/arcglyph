{ pkgs }:
let
  libraries = with pkgs; [
    dbus
    freetype
    fontconfig
    libx11
    libxcb
    libxkbcommon
    vulkan-loader
    wayland
    udev
  ];
in
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [
    cargo
    rustc
    rustfmt
    pkg-config
  ];
  buildInputs = libraries;
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries;
  ARCGLYPH_FONT = "${pkgs.noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Regular.ttc";
  CARGO_PROFILE_DEV_INCREMENTAL = "true";
  CARGO_PROFILE_DEV_DEBUG = "0";
}
