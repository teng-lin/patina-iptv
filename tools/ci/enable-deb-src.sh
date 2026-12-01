#!/usr/bin/env bash
# Add Ubuntu's source package indexes so `apt-get source` can fetch the exact
# sources of bundled libraries (tools/ci/native-sources.py). Run only on an
# ephemeral Ubuntu runner or container: it edits the system's apt sources.
#
# apt-install.sh points a hosted runner at archive.ubuntu.com first and keeps
# the image's own entries in patina-configured/. Those entries use the runner's
# mirror list (mirror+file:/etc/apt/apt-mirrors.txt: GitHub's Azure mirror,
# then archive.ubuntu.com, then security.ubuntu.com); apt-mirrors.sh adds
# mirrors.edge.kernel.org after them, and apt's mirror method moves to the next
# mirror whenever one fails. The source indexes and every `apt-get source`
# download go through that list, so neither depends on one host or provider
# (master run 46657729006, PR #539's run 46657234654).
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
sudo=()
[ "$(id -u)" -eq 0 ] || sudo=(sudo)
sources=${PATINA_APT_SOURCES:-/etc/apt}
ubuntu_source="$sources/sources.list.d/ubuntu.sources"
configured="$sources/patina-configured/ubuntu.sources"
apt=(apt-get)
if [ -f "$ubuntu_source" ]; then
  # Ubuntu 24.04 and later: one deb822 file. Refresh it alone, so an outage of
  # one of the runner image's vendor feeds cannot fail the collection.
  if [ -f "$configured" ]; then
    echo "Using the runner's configured Ubuntu mirrors for source packages"
    "${sudo[@]}" cp "$configured" "$ubuntu_source"
  fi
  # Without a runner list (a local container) the sources stay as they are.
  sh "$here/apt-mirrors.sh" list "$sources/apt-mirrors.txt" | "${sudo[@]}" sh "$here/apt-mirrors.sh" use "$sources"
  "${sudo[@]}" sed -i 's/^Types: deb$/Types: deb deb-src/' "$ubuntu_source"
  apt+=(-o "Dir::Etc::sourcelist=$ubuntu_source" -o Dir::Etc::sourceparts=-)
else
  "${sudo[@]}" sed -i -E 's/^# *(deb-src .*)$/\1/' "$sources/sources.list"
fi
# Every index must arrive: an unreachable index is an error, not an ignored
# one that leaves `apt-get source` without the packages.
"${sudo[@]}" timeout --kill-after=15 120 "${apt[@]}" update -o APT::Update::Error-Mode=any
# Fails when no source index is configured after all.
timeout 30 apt-get source --print-uris base-files > /dev/null
