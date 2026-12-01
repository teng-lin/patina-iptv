#!/usr/bin/env bash
# Add Ubuntu's source package indexes so `apt-get source` can fetch the exact
# sources of bundled libraries (tools/ci/native-sources.py). Run only on an
# ephemeral Ubuntu runner or container: it edits the system's apt sources.
#
# apt-install.sh points a hosted runner at archive.ubuntu.com and keeps the
# image's own entries (its Azure mirror) in patina-configured/. When the
# archive does not answer this refresh, it is repeated once against those
# entries instead of failing the package job on one host's outage.
set -euo pipefail
sudo=()
[ "$(id -u)" -eq 0 ] || sudo=(sudo)
sources=${PATINA_APT_SOURCES:-/etc/apt}
ubuntu_source="$sources/sources.list.d/ubuntu.sources"
configured="$sources/patina-configured/ubuntu.sources"
apt=(apt-get)
add_source_types() {
  "${sudo[@]}" sed -i 's/^Types: deb$/Types: deb deb-src/' "$ubuntu_source"
}
# Every index must arrive: an unreachable host is an error to act on, not an
# ignored index that leaves `apt-get source` without the packages.
refresh() {
  "${sudo[@]}" timeout --kill-after=15 120 "${apt[@]}" update -o APT::Update::Error-Mode=any
}
if [ -f "$ubuntu_source" ]; then
  # Ubuntu 24.04 and later: one deb822 file. Refresh it alone, so an outage of
  # one of the runner image's vendor feeds cannot fail the collection.
  add_source_types
  apt+=(-o "Dir::Etc::sourcelist=$ubuntu_source" -o Dir::Etc::sourceparts=-)
  if ! refresh; then
    [ -f "$configured" ] || exit 1
    echo "::warning::the source index refresh failed; refreshing from the runner's configured Ubuntu mirror"
    "${sudo[@]}" cp "$configured" "$ubuntu_source"
    add_source_types
    refresh
  fi
else
  "${sudo[@]}" sed -i -E 's/^# *(deb-src .*)$/\1/' "$sources/sources.list"
  refresh
fi
# Fails when no source index is configured after all.
timeout 30 apt-get source --print-uris base-files > /dev/null
