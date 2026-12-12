{
  description = "GWA native packaging toolchains";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs =
    { nixpkgs, flake-utils, ... }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        defaultShell = pkgs.mkShell {
          packages = with pkgs; [
            deno
            just
            nodejs
            nushell
          ];
        };
        native = import ./nix.nix { inherit pkgs nixpkgs system defaultShell; };
      in
      {
        devShells = native.shells;
        inherit (native) apps;
      }
    );
}
