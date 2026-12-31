class Izel < Formula
  desc "Izel — A unique, multi-paradigm systems programming language"
  homepage "https://github.com/VoxDroid/izel"
  version "0.109.0"
  license "MIT"

  # Checksums are published in SHA256SUMS.txt on each GitHub Release.
  on_macos do
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v0.109.0/izel-macos-aarch64.tar.gz"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/VoxDroid/izel/releases/download/v0.109.0/izel-linux-x86_64.tar.gz"
    end
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v0.109.0/izel-linux-aarch64.tar.gz"
    end
  end

  def install
    bin.install "bin/izelc", "bin/izel"
    (prefix/"std").install Dir["std/*"] if Dir.exist?("std")
  end

  test do
    assert_match "izel", shell_output("#{bin}/izel --version")
  end
end
