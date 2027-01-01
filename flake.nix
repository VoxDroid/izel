{
  description = "Izel — A unique, multi-paradigm systems programming language";

  inputs = {
    # Pinned to nixos-25.05 (last NixOS branch shipping llvmPackages_17)
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-25.05";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "izel";
          version = "0.116.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.pkg-config pkgs.llvmPackages_17.llvm ];
          nativeCheckInputs = [ pkgs.git ];
          buildInputs = [ pkgs.llvmPackages_17.llvm pkgs.llvmPackages_17.clang pkgs.llvmPackages_17.lld pkgs.zlib pkgs.libxml2 ];
          LLVM_SYS_170_PREFIX = "${pkgs.llvmPackages_17.llvm.dev}";
          doCheck = true;
          postInstall = ''
            mkdir -p $out/std
            cp -r std/* $out/std/
          '';
          meta = with pkgs.lib; {
            description = "Izel multi-paradigm systems programming language";
            homepage = "https://github.com/VoxDroid/izel";
            license = licenses.mit;
          };
        };
      });
      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          buildInputs = [ pkgs.rustc pkgs.cargo pkgs.pkg-config pkgs.llvmPackages_17.llvm pkgs.llvmPackages_17.clang pkgs.llvmPackages_17.lld pkgs.zlib pkgs.libxml2 ];
          LLVM_SYS_170_PREFIX = "${pkgs.llvmPackages_17.llvm.dev}";
        };
      });
    };
}
