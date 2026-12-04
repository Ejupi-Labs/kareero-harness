#!/usr/bin/env bash
# Install the qualified archive pair explicitly, including on a same-version image.
set -Eeuo pipefail

[[ $(dpkg --print-architecture) == amd64 ]]
version=2.52.6-0ubuntu0.26.04.2
archive=https://archive.ubuntu.com/ubuntu/pool
stage=$(mktemp -d /var/tmp/kw.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
chmod 0755 "$stage"

library="libwebkit2gtk-4.1-0_${version}_amd64v3.deb"
driver="webkitgtk-webdriver_${version}_amd64v3.deb"

download() {
  local section=$1 file=$2 digest=$3
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
    --connect-timeout 15 --max-time 120 --retry 2 --output "$stage/$file" "$archive/$section/w/webkit2gtk/$file"
  printf '%s  %s\n' "$digest" "$stage/$file" | sha256sum --status --check
  chmod 0644 "$stage/$file"
}

download main "$library" ac92437a8faf2a7d0fc44a10e6558bae43602ce7f22c8a08d18a8468f7092395
download universe "$driver" 5730fd464387b33b9593e2cf7e296bcdc6b3f2271f65db04ef7bba3740054345
sudo apt-get -y --no-install-recommends --no-remove --reinstall install "$stage/$library" "$stage/$driver"

for package in libwebkit2gtk-4.1-0 webkitgtk-webdriver; do
  [[ $(dpkg-query -W -f='${db:Status-Status}|${Version}|${Architecture}' "$package") == "installed|$version|amd64" ]]
done
sha256sum --status --check <<'HASHES'
1ea3a04e7ba00893d151465847e75dde764798f03ee73beeec063fdec58394fb  /usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0
8f7770ae306427eacb4b677199758ac6333ee73117630d6c1e72c29dfee7743a  /usr/bin/WebKitWebDriver
HASHES
