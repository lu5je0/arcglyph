{
  description = "ArcGlyph mouse gestures for Wayland";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/release-26.11";

  outputs =
    { nixpkgs, ... }:
    {
      packages = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (
        system:
        let
          arcglyph = nixpkgs.legacyPackages.${system}.callPackage ./nix/package.nix { };
        in
        {
          inherit arcglyph;
          default = arcglyph;
        }
      );

      nixosModules.default = import ./nix/module.nix;
    };
}
