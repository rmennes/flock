#!/usr/bin/env bash
set -euo pipefail

tag=$1
dist_dir=$2
version=${tag#v}
base_url="https://github.com/rmennes/flock/releases/download/${tag}/flock-${tag}"

checksum_for() {
  cut -d' ' -f1 "${dist_dir}/flock-${tag}-$1.tar.gz.sha256"
}

cat <<FORMULA
class Flock < Formula
  desc "Terminal dashboard for AI coding agents"
  homepage "https://github.com/rmennes/flock"
  version "${version}"
  license "MIT"

  on_macos do
    on_arm do
      url "${base_url}-aarch64-apple-darwin.tar.gz"
      sha256 "$(checksum_for aarch64-apple-darwin)"
    end
    on_intel do
      url "${base_url}-x86_64-apple-darwin.tar.gz"
      sha256 "$(checksum_for x86_64-apple-darwin)"
    end
  end

  on_linux do
    on_intel do
      url "${base_url}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "$(checksum_for x86_64-unknown-linux-gnu)"
    end
  end

  def install
    bin.install "flock"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/flock --version")
  end
end
FORMULA
