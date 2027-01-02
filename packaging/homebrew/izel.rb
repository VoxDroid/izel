class Izel < Formula
  desc "Izel — A unique, multi-paradigm systems programming language"
  homepage "https://github.com/VoxDroid/izel"
  version "1.0.0"
  license "MIT"

  # Checksums (sha256) are populated by CI from SHA256SUMS.txt on each release tag.
  on_macos do
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v1.0.0/izel-macos-aarch64.tar.gz"
      # sha256 populated by CI from SHA256SUMS.txt on release tag
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/VoxDroid/izel/releases/download/v1.0.0/izel-linux-x86_64.tar.gz"
      # sha256 populated by CI from SHA256SUMS.txt on release tag
    end
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v1.0.0/izel-linux-aarch64.tar.gz"
      # sha256 populated by CI from SHA256SUMS.txt on release tag
    end
  end

  def install
    bin.install "bin/izelc", "bin/izel"
    bin.install "bin/ld.lld" if File.exist?("bin/ld.lld")
    bin.install "bin/ld64.lld" if File.exist?("bin/ld64.lld")
    lib.install "lib/libizel_rt.a" if File.exist?("lib/libizel_rt.a")
    (prefix/"std").install Dir["std/*"] if Dir.exist?("std")
  end

  test do
    assert_match "izel", shell_output("#{bin}/izel --version")
  end
end
