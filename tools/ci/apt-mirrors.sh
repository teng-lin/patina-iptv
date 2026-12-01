#!/bin/sh
# Give Ubuntu apt sources the runner's mirrors, plus one host independent of
# them, instead of the image's archive.ubuntu.com and security.ubuntu.com.
#
#   apt-mirrors.sh list [FILE]     on the runner: print the mirror URLs of FILE
#                                  (default /etc/apt/apt-mirrors.txt), if any,
#                                  then mirrors.edge.kernel.org after them
#   apt-mirrors.sh use [APT_DIR]   read that list on stdin and point every entry
#                                  of APT_DIR's ubuntu.sources (default /etc/apt)
#                                  at it: in a container, or on the runner for
#                                  the source package refresh (enable-deb-src.sh)
#
# GitHub's Ubuntu runners keep their mirrors in /etc/apt/apt-mirrors.txt, Azure's
# archive mirror first and Canonical's archive after it. apt's mirror method
# moves to the next mirror when one fails, so sources using the list keep
# installing through an outage of either host (master run 46657729006 lost its
# AppImage smoke image to archive.ubuntu.com and security.ubuntu.com timing
# out). mirrors.edge.kernel.org comes last: it is hosted apart from both, so an
# outage of Azure and Canonical together still leaves one. Packages are still
# checked against the image's own archive keys (Signed-By is kept). Without a
# runner list, the image's sources stay unchanged.
set -eu
independent=https://mirrors.edge.kernel.org/ubuntu/
mirror_lines() {
  # Only plain Ubuntu archive URLs, with apt's optional tab-separated metadata.
  grep -E '^https?://[A-Za-z0-9.-]+(:[0-9]+)?/ubuntu/?([[:space:]]|$)' || true
}
case "${1:-}" in
  list)
    file=${2:-/etc/apt/apt-mirrors.txt}
    if [ -r "$file" ]; then
      mirrors=$(mirror_lines < "$file")
      if [ -n "$mirrors" ]; then
        printf '%s\n' "$mirrors"
        if ! printf '%s\n' "$mirrors" | cut -f1 | grep -qxF -e "$independent" -e "${independent%/}"; then
          # The list orders itself by priority: the added host takes the next one.
          last=$(printf '%s\n' "$mirrors" | sed -n -E 's/.*[[:space:]]priority:([0-9]+).*/\1/p' | sort -n | tail -n 1)
          if [ -n "$last" ]; then
            printf '%s\tpriority:%s\n' "$independent" "$((last + 1))"
          else
            printf '%s\n' "$independent"
          fi
        fi
      fi
    fi
    ;;
  use)
    dir=${2:-/etc/apt}
    mirrors=$(mirror_lines)
    if [ -z "$mirrors" ]; then
      echo "apt-mirrors: no mirror list; using the image's Ubuntu sources"
      exit 0
    fi
    if [ ! -s "${PATINA_CA_CERTIFICATES:-/etc/ssl/certs/ca-certificates.crt}" ]; then
      # A bare ubuntu image has no CA certificates yet, so apt cannot use an
      # https mirror there. Plain http is what the image itself uses: apt checks
      # every index against the image's archive keys either way.
      mirrors=$(printf '%s\n' "$mirrors" | sed 's@^https://@http://@')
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
