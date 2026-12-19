{ pkgs }:
let
  rust = pkgs.rustPackages_1_100 or pkgs.rustPackages;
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
    rust.cargo
    rust.rustc
    rust.rustfmt
    pkg-config
  ];
  buildInputs = libraries;
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libraries;
  ARCGLYPH_FONT = "${pkgs.noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Regular.ttc";
  ARCGLYPH_FONT_BOLD = "${pkgs.noto-fonts-cjk-sans-static}/share/fonts/opentype/noto-cjk/NotoSansCJK-Bold.ttc";
  CARGO_PROFILE_DEV_INCREMENTAL = "true";
  CARGO_PROFILE_DEV_DEBUG = "0";
}
