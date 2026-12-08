{
  description = "Development tools for fab";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShellNoCC {
          # Use the git hooks of the repository, for example the secret check before each commit.
          shellHook = "git config core.hooksPath .githooks";
          packages = [
            pkgs.bubblewrap
            pkgs.git
            pkgs.markdownlint-cli2
            pkgs.shellcheck
            pkgs.jq
            pkgs.gitleaks
          ];
        };
      });
    };
}
