#!/usr/bin/env bash
# Install Linux build packages with bounded, retried apt calls (issue #159).
#
# usage: apt-install.sh STATE_DIR RESTORED PACKAGE...
#
# STATE_DIR holds apt's package lists and downloaded .debs so the setup action
# can cache them. RESTORED=true tries the restored snapshot offline,
# including on a newer image of the same Ubuntu release. Any missing package
# or version conflict falls through to the refreshed retry. Package
# downloads are bounded independently of dpkg. GitHub's cloud mirrors use
# Canonical's archive first, then mirrors.edge.kernel.org (hosted apart from
# both Canonical and GitHub's Azure mirror), and the original configuration as
# a fallback. An independent signed Ubuntu source is the final fallback when
# neither runner source works.
# PATINA_APT_INSTALL_OPTIONS adds apt-get options to the download and install
# (package-linux.sh passes --no-remove when it upgrades bundled libraries).
set -euo pipefail
if [ "$#" -lt 3 ]; then
  echo "usage: $0 STATE_DIR RESTORED PACKAGE..." >&2
  exit 2
fi
state=$1
restored=$2
shift 2
packages=("$@")
read -ra snapshot_packages <<< "${PATINA_APT_SNAPSHOT_PACKAGES:-}"
read -ra install_options <<< "${PATINA_APT_INSTALL_OPTIONS:-}"
snapshot=false
download_seconds=${PATINA_APT_DOWNLOAD_SECONDS:-240}
install_seconds=${PATINA_APT_INSTALL_SECONDS:-180}
refresh_seconds=${PATINA_APT_REFRESH_SECONDS:-90}
conf=${PATINA_APT_CONF:-/etc/apt/apt.conf.d/90patina-ci}
sources=${PATINA_APT_SOURCES:-/etc/apt}
initramfs_conf=${PATINA_INITRAMFS_CONF:-/etc/initramfs-tools/update-initramfs.conf}
man_db_trigger=${PATINA_MAN_DB_TRIGGER:-/var/lib/man-db/auto-update}

sudo=()
if [ "$(id -u)" != 0 ]; then sudo=(sudo); fi
as_root() { "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive LC_ALL=C "$@"; }
# timeout(1) runs as root so it can stop root's apt/dpkg on a stall.
bounded() {
  local seconds=$1
  shift
  as_root timeout --kill-after=15 "$seconds" "$@"
}

apt_source=()
source_files=("$sources/sources.list" "$sources/sources.list.d/"*.list "$sources/sources.list.d/"*.sources)
ubuntu_source="$sources/sources.list.d/ubuntu.sources"
if [[ -r "$ubuntu_source" ]]; then
  # Every caller installs Ubuntu packages only. Keep using the image's signed
  # deb822 entries through both mirror attempts and skip the runner image's
  # vendor feeds, whose outages would otherwise fail the refresh. Images
  # without this file (before Ubuntu 24.04) use all their configured sources.
  source_files=("$ubuntu_source")
  apt_source=(-o "Dir::Etc::sourcelist=$ubuntu_source" -o Dir::Etc::sourceparts=-)
fi

archive_sources=()
original_sources=()
# The image's own entries (the runner's mirror list) while a source points at
# the archive: a later call in the job falls back to them, and the source
# package refresh (enable-deb-src.sh) uses them.
configured="$sources/patina-configured"
# The first attempt's mirrors, in order: apt's mirror method moves to the next
# one whenever a host fails, so an outage of Canonical's archive alone does not
# fail the attempt either.
archive_list="$sources/patina-archive-mirrors.txt"
archive_mirrors=$'https://archive.ubuntu.com/ubuntu/\tpriority:1\nhttps://mirrors.edge.kernel.org/ubuntu/\tpriority:2'
switch_mirror() {
  local source saved
  # Keep the distro, pockets and Signed-By from the image's original entries.
  local mirror='https?://(azure|([a-z0-9-]+\.)?(ec2|gce))\.archive\.ubuntu\.com/ubuntu/?([[:space:]]|$)'
  local mirrorlist='mirror\+file:/{1,3}etc/apt/apt-mirrors\.txt([[:space:]]|$)'
  printf '%s\n' "$archive_mirrors" | as_root tee "$archive_list" > /dev/null
  for source in "${source_files[@]}"; do
    saved="$configured/$(basename "$source")"
    if [ -f "$source" ] && [ -f "$saved" ] && ! cmp -s "$saved" "$source"; then
      # An earlier call in this job (setup, then package-linux.sh) already
      # moved it to the archive. Track it, so a failed fetch falls back to the
      # runner's mirrors rather than to the archive again (run 46657234654).
      archive_sources+=("$source")
      original_sources+=("$(cat "$saved")")
      echo "Using archive.ubuntu.com and mirrors.edge.kernel.org for $source (already selected)"
      continue
    fi
    if [ -f "$source" ] && grep -Eq "$mirror|$mirrorlist" "$source"; then
      archive_sources+=("$source")
      original_sources+=("$(cat "$source")")
      as_root mkdir -p "$configured"
      as_root cp "$source" "$configured/$(basename "$source")"
      as_root sed -i -E \
        -e "s@${mirror}@mirror+file:${archive_list}\\4@g" \
        -e "s@${mirrorlist}@mirror+file:${archive_list}\\1@g" "$source"
      echo "Using archive.ubuntu.com and mirrors.edge.kernel.org for $source"
    fi
  done
}

restore_mirror() {
  local i
  for i in "${!archive_sources[@]}"; do
    printf '%s\n' "${original_sources[i]}" | as_root tee "${archive_sources[i]}" > /dev/null
    as_root rm -f "$configured/$(basename "${archive_sources[i]}")"
  done
  archive_sources=()
  original_sources=()
}

configured_apt_source=(${apt_source[@]+"${apt_source[@]}"})
fallback_source="$sources/patina-ubuntu.sources"
architecture=$(dpkg --print-architecture)
select_fallback() {
  local suite uri
  suite=$(
    # shellcheck disable=SC1090
    . "${PATINA_OS_RELEASE:-/etc/os-release}"
    [[ "${ID:-}" == ubuntu && "${VERSION_CODENAME:-}" =~ ^[a-z]+$ ]] || exit 1
    echo "$VERSION_CODENAME"
  ) || return 1
  case "$architecture" in
    amd64)
      printf '%s\n' "$archive_mirrors" | as_root tee "$archive_list" > /dev/null || return
      uri="mirror+file:$archive_list"
      ;;
    arm64) uri=https://ports.ubuntu.com/ubuntu-ports/ ;;
    *) return 1 ;;
  esac
  as_root tee "$fallback_source" > /dev/null <<EOF || return
Types: deb
URIs: $uri
Suites: $suite $suite-updates $suite-security
Components: main restricted universe multiverse
Architectures: $architecture
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
EOF
  apt_source=(-o "Dir::Etc::sourcelist=$fallback_source" -o Dir::Etc::sourceparts=-)
  echo "Using independent Ubuntu source $fallback_source ($uri, $suite, $architecture)"
}

check_candidates() {
  local policy
  policy=$(bounded "$refresh_seconds" apt-cache ${apt_source[@]+"${apt_source[@]}"} policy "${packages[@]}") || return
  # apt-cache omits unknown packages entirely and uses "(none)" for known
  # packages without a candidate. Its native-architecture headers omit the suffix.
  awk -v "requested=${packages[*]}" -v "arch=$architecture" '
    function native_name(package) {
      sub(":(" arch "|native)$", "", package)
      return package
    }
    /^[^[:space:]]+:$/ { package = native_name(substr($0, 1, length($0) - 1)) }
    $1 == "Candidate:" && $2 != "(none)" { candidates[package] = 1 }
    END {
      count = split(requested, packages, " ")
      for (i = 1; i <= count; i++) {
        if (!candidates[native_name(packages[i])]) {
          printf "::warning::APT has no candidate for %s after refresh\n", packages[i]
          failed = 1
        }
      }
      exit failed
    }
  ' <<< "$policy"
}

fetch_packages() {
  echo "Refreshing APT from ${apt_source[1]:-the configured system sources under $sources}"
  bounded "$refresh_seconds" apt-get ${apt_source[@]+"${apt_source[@]}"} update -q -o APT::Update::Error-Mode=any || return
  check_candidates || return
  if [ "${#snapshot_packages[@]}" -gt 0 ]; then
    if bounded "$download_seconds" apt-get ${apt_source[@]+"${apt_source[@]}"} install -q --download-only "${snapshot_packages[@]}"; then
      snapshot=true
      return
    fi
    echo '::warning::could not populate the shared snapshot; downloading only the requested packages'
    snapshot_packages=()
  fi
  bounded "$download_seconds" apt-get ${apt_source[@]+"${apt_source[@]}"} install -q --download-only ${install_options[@]+"${install_options[@]}"} "${packages[@]}"
}

install_packages() {
  bounded "$install_seconds" apt-get ${apt_source[@]+"${apt_source[@]}"} install -q --no-download ${install_options[@]+"${install_options[@]}"} "$@" "${packages[@]}"
}

repair_packages() {
  bounded "$refresh_seconds" dpkg --configure -a || true
}

as_root mkdir -p "$state/lists/partial" "$state/archives/partial"
# Every later apt call in the job (workflow steps included) shares these
# lists, retries and timeouts. The HTTP timeouts cover connecting and stalled
# transfers; a mirror that trickles data is caught by the attempt bound.
# The state lives under the runner's home, which apt's _apt sandbox user
# cannot reach, so downloads run as root on this disposable machine.
as_root tee "$conf" > /dev/null <<EOF
Acquire::Retries "2";
Acquire::http::Timeout "30";
Acquire::https::Timeout "30";
Acquire::GzipIndexes "true";
Acquire::CompressionTypes::Order:: "gz";
APT::Sandbox::User "root";
Dir::State::Lists "$state/lists";
Dir::Cache::Archives "$state/archives";
APT::Keep-Downloaded-Packages "true";
Binary::apt-get::APT::Keep-Downloaded-Packages "true";
APT::Get::Assume-Yes "true";
Dpkg::Use-Pty "0";
Dpkg::Options { "--force-confdef"; "--force-confold"; };
EOF
# Installing GTK upgrades udev/systemd on the image, whose triggers rebuild
# the initramfs and the man-db index. A runner never boots that initramfs or
# reads man pages, and #132 stalled in update-initramfs.
if [ -f "$initramfs_conf" ]; then
  as_root sed -i 's/^update_initramfs=.*/update_initramfs=no/' "$initramfs_conf"
fi
if command -v debconf-set-selections > /dev/null 2>&1; then
  echo 'man-db man-db/auto-update boolean false' | as_root debconf-set-selections
fi
as_root rm -f "$man_db_trigger"

refreshed=false
# Apt names the cached indexes after their source. Restore the source that a
# previous job used before asking apt to read those indexes offline.
if [ "$restored" = true ] && [ -f "$state/ubuntu-archive" ]; then
  switch_mirror
elif [ "$restored" = true ] && [ -f "$state/ubuntu-fallback" ]; then
  select_fallback || true
fi
if [ "$restored" != true ] || ! install_packages; then
  refreshed=true
  if [ "$restored" = true ]; then
    echo "::warning::cached apt install failed; refreshing the package lists and downloads"
    repair_packages
  fi
  apt_source=(${configured_apt_source[@]+"${configured_apt_source[@]}"})
  if [ "${GITHUB_ACTIONS:-}" = true ] && [ "${#archive_sources[@]}" = 0 ]; then
    switch_mirror
  fi
  status=0
  fetch_packages || status=$?
  if [ "$status" -ne 0 ]; then
    if [ "${#archive_sources[@]}" -gt 0 ]; then
      echo "::warning::apt fetch failed or timed out; trying the configured Ubuntu mirror"
      restore_mirror
      fetch_packages && status=0 || status=$?
    elif [ "${GITHUB_ACTIONS:-}" != true ]; then
      switch_mirror
      if [ "${#archive_sources[@]}" -gt 0 ]; then
        echo "::warning::apt fetch failed or timed out; trying the Ubuntu archive and kernel.org mirrors"
        fetch_packages && status=0 || status=$?
      fi
    fi
    if [ "$status" -ne 0 ] && select_fallback; then
      fetch_packages && status=0 || status=$?
    fi
  fi
  if [ "$status" -ne 0 ]; then
    echo "::error::apt downloads failed after refreshing available sources ($status)"
    exit "$status"
  fi
  if ! install_packages; then
    echo "::warning::offline apt install failed; repairing dpkg and retrying"
    repair_packages
    install_packages --fix-broken
  fi
  as_root rm -f "$state/ubuntu-archive" "$state/ubuntu-fallback"
  if [ "${apt_source[1]:-}" = "Dir::Etc::sourcelist=$fallback_source" ]; then
    as_root touch "$state/ubuntu-fallback"
  elif [ "${#archive_sources[@]}" -gt 0 ]; then
    as_root touch "$state/ubuntu-archive"
  fi
fi
# Leave no truncated downloads in the cache, and give its save step (run as
# the runner user) a tree it can read.
as_root find "$state/lists/partial" "$state/archives/partial" -mindepth 1 -delete
as_root chown -R "$(id -u):$(id -g)" "$state"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "refreshed=$refreshed" >> "$GITHUB_OUTPUT"
  echo "snapshot=$snapshot" >> "$GITHUB_OUTPUT"
fi
