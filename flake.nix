{
  description = "ArcGlyph mouse gestures for Wayland";

  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.zst";

  outputs =
    { nixpkgs, ... }:
    let
      eachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      devShells = eachSystem (system: {
        default = import ./nix/shell.nix { pkgs = nixpkgs.legacyPackages.${system}; };
      });
      packages = eachSystem (
        system:
        let
          arcglyph = nixpkgs.legacyPackages.${system}.callPackage ./nix/package.nix { };
        in
        {
          inherit arcglyph;
          default = arcglyph;
          source = arcglyph;
          arcglyph-crates = arcglyph.crates;
          arcglyph-deps = arcglyph.dependencies;
        }
        // nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          prebuilt = arcglyph.override { fromSource = false; };
        }
      );

      nixosModules.default = import ./nix/module.nix;
    };
}
