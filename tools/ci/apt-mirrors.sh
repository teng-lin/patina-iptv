#!/bin/sh
# Give an Ubuntu container the runner's apt mirrors instead of the image's
# archive.ubuntu.com and security.ubuntu.com.
#
#   apt-mirrors.sh list [FILE]     on the runner: print the mirror URLs of FILE
#                                  (default /etc/apt/apt-mirrors.txt), if any
#   apt-mirrors.sh use [APT_DIR]   in the container: read that list on stdin and
#                                  point every entry of APT_DIR's ubuntu.sources
#                                  (default /etc/apt) at it
#
# GitHub's Ubuntu runners keep their mirrors in /etc/apt/apt-mirrors.txt, Azure's
# archive mirror first and Canonical's archive after it. apt's mirror method
# moves to the next mirror when one fails, so a container using the list keeps
# installing through an outage of either host (master run 46657729006 lost its
# AppImage smoke image to archive.ubuntu.com and security.ubuntu.com timing
# out). Packages are still checked against the image's own archive keys
# (Signed-By is kept). Without a list, the image's sources stay unchanged.
set -eu
mirror_lines() {
  # Only plain Ubuntu archive URLs, with apt's optional tab-separated metadata.
  grep -E '^https?://[A-Za-z0-9.-]+(:[0-9]+)?/ubuntu/?([[:space:]]|$)' || true
}
case "${1:-}" in
  list)
    file=${2:-/etc/apt/apt-mirrors.txt}
    if [ -r "$file" ]; then mirror_lines < "$file"; fi
    ;;
  use)
    dir=${2:-/etc/apt}
    mirrors=$(mirror_lines)
    if [ -z "$mirrors" ]; then
      echo "apt-mirrors: no mirror list; using the image's Ubuntu sources"
      exit 0
    fi
    printf '%s\n' "$mirrors" > "$dir/patina-mirrors.txt"
    sed -i -E "s@^URIs:.*@URIs: mirror+file:$dir/patina-mirrors.txt@" "$dir/sources.list.d/ubuntu.sources"
    echo "apt-mirrors: Ubuntu sources use $(printf '%s\n' "$mirrors" | cut -f1 | tr '\n' ' ')"
    ;;
  *)
    echo "usage: $0 list [FILE] | use [APT_DIR] < LIST" >&2
    exit 2
    ;;
esac
