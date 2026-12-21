{
  description = "Izel — A unique, multi-paradigm systems programming language";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "izel";
          version = "0.38.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.llvmPackages_17.llvm ];
          buildInputs = [ pkgs.llvmPackages_17.llvm pkgs.zlib pkgs.libxml2 ];
          LLVM_SYS_170_PREFIX = "${pkgs.llvmPackages_17.llvm.dev}";
          doCheck = false;
        };
      });
    };
}
