#!/usr/bin/env bash
# Use only the Ubuntu archives for this qualification, without changing runner APT sources.
set -Eeuo pipefail

[[ $# == 1 && $(dpkg --print-architecture) == amd64 ]]
case "$1" in
  install) acquire=() ;;
  download) acquire=(--download-only) ;;
  *) exit 2 ;;
esac
grep -qx 'ID=ubuntu' /etc/os-release
grep -qx 'VERSION_ID="26.04"' /etc/os-release
keyring=/usr/share/keyrings/ubuntu-archive-keyring.gpg
[[ -r "$keyring" ]]

work=$(mktemp -d /var/tmp/ka.XXXXXXXX)
[[ "$work" =~ ^/var/tmp/ka\.[A-Za-z0-9]{8}$ ]]
cleanup() {
  local result=$?
  trap - EXIT
  # APT owns directories beneath its private list path.
  if [[ ! -d "$work" || -L "$work" || ! -O "$work" ]] ||
    ! sudo -n rm -rf -- "$work" || [[ -e "$work" || -L "$work" ]]; then
    result=1
  fi
  exit "$result"
}
trap cleanup EXIT
chmod 0755 "$work"
mkdir "$work/lists"
cat > "$work/ubuntu.sources" <<'SOURCES'
Types: deb
URIs: https://archive.ubuntu.com/ubuntu
Suites: resolute resolute-updates
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg

Types: deb
URIs: https://security.ubuntu.com/ubuntu
Suites: resolute-security
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
SOURCES
chmod 0644 "$work/ubuntu.sources"

apt=(sudo -n env DEBIAN_FRONTEND=noninteractive apt-get
  -o "Dir::Etc::sourcelist=$work/ubuntu.sources" -o Dir::Etc::sourceparts=-
  -o "Dir::State::lists=$work/lists" -o Acquire::Languages=none -o Acquire::Retries=1
  -o Acquire::https::Timeout=15 -o Acquire::https::AllowRedirect=false
  -o APT::Update::Error-Mode=any)

"${apt[@]}" update
"${apt[@]}" -y --no-install-recommends "${acquire[@]}" install build-essential curl pkg-config \
  libwebkit2gtk-4.1-dev=2.52.6-0ubuntu0.26.04.2 webkitgtk-webdriver=2.52.6-0ubuntu0.26.04.2 \
  libayatana-appindicator3-dev libxdo-dev libssl-dev librsvg2-dev patchelf \
  libgl1-mesa-dri xvfb xauth xdotool x11-utils dbus-x11 bubblewrap xdg-dbus-proxy \
  openbox iproute2 tini libglib2.0-bin gsettings-desktop-schemas at-spi2-core python3-gi gir1.2-atspi-2.0
