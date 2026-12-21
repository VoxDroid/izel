class Izel < Formula
  desc "Izel — A unique, multi-paradigm systems programming language"
  homepage "https://github.com/VoxDroid/izel"
  version "0.38.0"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v0.38.0/izel-v0.38.0-macos-aarch64.tar.gz"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/VoxDroid/izel/releases/download/v0.38.0/izel-v0.38.0-linux-x86_64.tar.gz"
    end
    on_arm do
      url "https://github.com/VoxDroid/izel/releases/download/v0.38.0/izel-v0.38.0-linux-aarch64.tar.gz"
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
