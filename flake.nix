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
        # mkShell, not mkShellNoCC: the SQLite library that the fab builds in needs a C compiler.
        default = pkgs.mkShell {
          # Use the git hooks of the repository, for example the secret check before each commit.
          shellHook = "git config core.hooksPath .githooks";
          packages = [
            pkgs.bubblewrap
            pkgs.git
            pkgs.markdownlint-cli2
            pkgs.shellcheck
            pkgs.jq
            pkgs.gitleaks
            pkgs.cargo
            pkgs.rustc
            pkgs.clippy
            pkgs.rustfmt
          ];
        };
      });
    };
}
