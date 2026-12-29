#!/usr/bin/env bash
set -euo pipefail

tag=$1
dist_dir=$2
version=${tag#v}
base_url="https://github.com/rmennes/lek/releases/download/${tag}/lek-${tag}"

checksum_for() {
  cut -d' ' -f1 "${dist_dir}/lek-${tag}-$1.tar.gz.sha256"
}

cat <<FORMULA
class Lek < Formula
  desc "Terminal dashboard for AI coding agents"
  homepage "https://github.com/rmennes/lek"
  version "${version}"
  license "MIT"

  on_macos do
    depends_on arch: :arm64

    on_arm do
      url "${base_url}-aarch64-apple-darwin.tar.gz"
      sha256 "$(checksum_for aarch64-apple-darwin)"
    end
  end

  on_linux do
    on_intel do
      url "${base_url}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "$(checksum_for x86_64-unknown-linux-gnu)"
    end
  end

  def install
    bin.install "lek"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/lek --version")
  end
end
FORMULA
