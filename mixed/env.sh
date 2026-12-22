# shellcheck shell=bash
# Shared setup after changing to the repository root.
# Used by the scripts that source this file.
# shellcheck disable=SC2034
cli="${NSH_CLI:-../nsh-patina/target/release/nsh}"
if [ "$(uname)" = Linux ]; then
    lib="${PATINA_MPV_LIB:-$PWD/target/mpv-runtime-linux/lib}"
    test -f "$lib/libmpv.so.2"
    export LD_LIBRARY_PATH="$lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
elif [ "$(uname)" = Darwin ] && [ -n "${PATINA_MPV_LIB:-}" ] && [ -z "${IPTV_RS_MPV_LIB_DIR:-}" ]; then
    test -f "$PATINA_MPV_LIB/libmpv.2.dylib"
    export IPTV_RS_MPV_LIB_DIR="$PATINA_MPV_LIB"
fi
app_binary() {
    python3 -c 'import json,sys;print(next(x["executable"] for x in map(json.loads,sys.stdin) if x.get("executable") and x["target"]["name"]=="app" and "test" in x["target"]["kind"]))' <"${1:?expected a Cargo build log}"
}

# Each isolated case spawns current_exe(). Run a private copy so a concurrent
# Cargo relink cannot unlink that path between cases.
snapshot_app_binary() {
    local executable copy
    executable=$(app_binary "$1") || return 1
    copy=$(mktemp "$(dirname "$1")/app-test.XXXXXXXX") || return 1
    if cp "$executable" "$copy" && chmod 700 "$copy"; then
        printf '%s\n' "$copy"
    else
        unlink "$copy"
        return 1
    fi
}

check_workflows() {
    local suite=$1 workflow
    shift
    local listing
    listing=$("$suite" --list)
    for workflow in "$@"; do
        if ! grep -Fxq "$workflow: test" <<< "$listing"; then
            echo "Missing Settings workflow $workflow" >&2
            return 1
        fi
    done
}
