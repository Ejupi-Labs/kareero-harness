#!/usr/bin/env bash
# Usage: bash tools/install_packages.sh <package>...
# Installs system packages on a hosted Linux computer. A package mirror can hang for many minutes, so each download
# has a time limit and one more try, and a list which could not be read fails the
# download of the lists. The installation from the downloaded files is never cut short.
# Only Ubuntu's lists are read, where every package comes from: an outage of another list stops nothing.
set -euo pipefail
ubuntu=(-o Dir::Etc::SourceList=/etc/apt/sources.list.d/ubuntu.sources -o Dir::Etc::SourceParts=-)
download() {
  sudo timeout --kill-after=30s 5m apt-get "${ubuntu[@]}" -o Acquire::Retries=1 -o Acquire::http::Timeout=30 \
    -o Acquire::https::Timeout=30 -o APT::Update::Error-Mode=any "$@"
}
twice() {
  download "$@" && return
  echo "::warning::A package download failed or took too long. Trying once more."
  download "$@"
}
twice update
twice install -y --no-install-recommends --download-only "$@"
sudo apt-get "${ubuntu[@]}" install -y --no-install-recommends "$@"
